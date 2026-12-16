//! Trusted attachment transactions at the existing mounted service owner.
use super::*;
use alloc::{string::String, sync::Weak, vec::Vec};
use sunlight_fs::{
    vfs::{AttachmentCapacity, AttachmentRow, ObjectMetadata},
    Credential,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    Filesystem(FsError),
    #[cfg(not(target_os = "none"))]
    Lease(crate::device_lease::Error),
    Stale,
    WrongOwner,
}

impl From<FsError> for Error {
    fn from(error: FsError) -> Self {
        Self::Filesystem(error)
    }
}

/// Private backend and optimistic reservation. Dropping it cancels staging.
pub struct StagedAttachment<D: BlockDevice = NullDevice> {
    reservation: Reservation<D>,
    backend: Tmpfs,
}

struct Reservation<D: BlockDevice> {
    owner: Weak<Mutex<Vfs<D>>>,
    base: u64,
    target: String,
    protected_boot: bool,
    target_identity: ObjectMetadata,
}

/// Owned by the trusted caller binding. Replacement or retirement drops it.
/// Existing open descriptions do not depend on this view's topology revision.
pub struct CallerView<D: BlockDevice = NullDevice> {
    pair: DirectoryPair<D>,
    revision: u64,
    caller: Credential,
}

pub struct Snapshot<'view, D: BlockDevice = NullDevice> {
    view: &'view CallerView<D>,
    rows: Vec<AttachmentRow>,
}

impl<D: BlockDevice> DirectoryNamespace<D> {
    fn attachment_owner(&self) -> Result<&Arc<Mutex<Vfs<D>>>, Error> {
        match &self.filesystem {
            Backend::Mounted(owner) => Ok(owner),
            Backend::Isolated(_) => Err(FsError::Unsupported.into()),
        }
    }

    pub fn stage_attachment(
        &self,
        target: &str,
        mut backend: Tmpfs,
    ) -> Result<StagedAttachment<D>, Error> {
        backend.validate_attachment_backend()?;
        Ok(StagedAttachment {
            reservation: self.reserve_attachment(target)?,
            backend,
        })
    }

    fn reserve_attachment(&self, target: &str) -> Result<Reservation<D>, Error> {
        self.reserve_device_attachment(target, false)
    }

    fn reserve_device_attachment(&self, target: &str, protected_boot: bool) -> Result<Reservation<D>, Error> {
        let owner = self.attachment_owner()?;
        let (base, target_identity) = {
            let mut fs = owner.lock();
            let identity = fs.validate_device_attachment(target, protected_boot)?;
            (fs.topology_revision(), identity)
        };
        let mut path = String::new();
        path.try_reserve_exact(target.len())
            .map_err(|_| FsError::NoMemory)?;
        path.push_str(target);
        Ok(Reservation {
            owner: Arc::downgrade(owner),
            base,
            target: path,
            protected_boot,
            target_identity,
        })
    }

    pub fn publish_attachment(&self, staged: StagedAttachment<D>) -> Result<u64, Error> {
        let mut fs = staged.reservation.lock(self)?;
        Ok(fs.attach_tmpfs(&staged.reservation.target, staged.backend)?)
    }

    pub fn withdraw_attachment(&self, id: u64) -> Result<(), Error> {
        Ok(self.attachment_owner()?.lock().unmount(id)?)
    }

    /// Capture trusted policy paths and credentials. The revision sandwich
    /// rejects intervening topology changes and releases both provisional pins.
    pub fn caller_view(
        &self,
        root: &str,
        directory: &str,
        caller: Credential,
    ) -> Result<CallerView<D>, Error> {
        let owner = self.attachment_owner()?;
        let revision = owner.lock().topology_revision();
        let pair = self.pin(root, directory)?;
        check_revision(&owner.lock(), revision)?;
        Ok(CallerView {
            pair,
            revision,
            caller,
        })
    }
}

impl<D: BlockDevice> Reservation<D> {
    fn lock<'a>(
        &self,
        namespace: &'a DirectoryNamespace<D>,
    ) -> Result<spin::MutexGuard<'a, Vfs<D>>, Error> {
        let owner = namespace.attachment_owner()?;
        if !self.owner.ptr_eq(&Arc::downgrade(owner)) {
            return Err(Error::WrongOwner);
        }
        let mut fs = owner.lock();
        check_revision(&fs, self.base)?;
        if fs.validate_device_attachment(&self.target, self.protected_boot)? != self.target_identity {
            return Err(Error::Stale);
        }
        Ok(fs)
    }
}

fn check_revision<D: BlockDevice>(fs: &Vfs<D>, revision: u64) -> Result<(), Error> {
    if fs.topology_revision() == revision {
        Ok(())
    } else {
        Err(Error::Stale)
    }
}

impl<D: BlockDevice> CallerView<D> {
    fn owner(&self) -> &Mutex<Vfs<D>> {
        match &self.pair.filesystem {
            Backend::Mounted(owner) => owner,
            Backend::Isolated(_) => unreachable!("caller views require a mounted VFS"),
        }
    }

    pub fn revision(&self) -> u64 {
        self.revision
    }

    pub fn stat(&self, path: &str) -> Result<ObjectMetadata, Error> {
        let mut fs = self.owner().lock();
        check_revision(&fs, self.revision)?;
        Ok(fs.stat_beneath(self.pair.root, self.pair.directory, path, self.caller)?)
    }

    pub fn access_status(
        &self, epoch: u64, path: &str, removable: impl FnOnce(&D) -> bool,
    ) -> Result<sunlight_ipc::vfs_rpc::access::Status, Error> {
        use sunlight_ipc::vfs_rpc::access::{State, Status};
        let mut fs = self.owner().lock();
        check_revision(&fs, self.revision)?;
        let result = fs.observe_attachment(self.pair.root, path, self.caller,
            |id, device, protected, closed, uncertain| {
                let state = if closed {
                    State::Stale
                } else if protected {
                    return Status { mode: 0, ..Status::observation(epoch, id, State::Restricted) };
                } else if !removable(device) {
                    return Status::observation(epoch, 0, State::Unknown);
                } else if uncertain && !device.is_read_only() {
                    State::Uncertain
                } else if !device.available() {
                    State::Stale
                } else if device.is_read_only() {
                    State::ReadOnly
                } else {
                    State::Restricted
                };
                Status::observation(epoch, id, state)
            })?;
        Ok(result.unwrap_or_else(|| Status::observation(epoch, 0, State::Absent)))
    }

    pub fn capacity(&self, path: &str) -> Result<AttachmentCapacity, Error> {
        let mut fs = self.owner().lock();
        check_revision(&fs, self.revision)?;
        Ok(fs.attachment_capacity_beneath(self.pair.root, self.pair.directory, path, self.caller)?)
    }

    pub fn snapshot(&self) -> Result<Snapshot<'_, D>, Error> {
        let mut fs = self.owner().lock();
        check_revision(&fs, self.revision)?;
        let rows = fs.attachment_rows(self.pair.root, self.caller)?;
        Ok(Snapshot { view: self, rows })
    }
}

impl<D: BlockDevice> DirectoryPair<D> {
    pub(crate) fn mount_observation(
        &self,
        caller: Credential,
        epoch: u64,
        path: Option<&str>,
    ) -> Result<(u64, u64, Vec<u8>), Error> {
        let Backend::Mounted(owner) = &self.filesystem else {
            return Err(FsError::Unsupported.into());
        };
        let mut fs = owner.lock();
        let revision = fs.topology_revision();
        let id = |local| sunlight_ipc::storage::service_mount_id(epoch, local);
        if let Some(path) = path {
            let capacity = fs.attachment_capacity_beneath(self.root, self.directory, path, caller)?;
            let mount = id(capacity.id).ok_or(FsError::Unsupported)?;
            let mut payload = Vec::new();
            payload.try_reserve_exact(16).map_err(|_| FsError::NoMemory)?;
            let fs_type = if capacity.fat {
                sunlight_ipc::vfs_rpc::file_transport::STATFS_VFAT
            } else {
                sunlight_ipc::vfs_rpc::file_transport::STATFS_TMPFS
            };
            for word in [capacity.unit, capacity.blocks, capacity.free, fs_type] {
                payload.extend_from_slice(&word.to_le_bytes());
            }
            Ok((revision, mount, payload))
        } else {
            let rows = fs.attachment_rows(self.root, caller)?;
            let text = Vfs::<D>::attachment_mountinfo(
                &rows, id, sunlight_ipc::vfs_rpc::file_transport::IO_BYTES,
            )?;
            Ok((revision, 0, text.into_bytes()))
        }
    }
}

impl<D: BlockDevice> Snapshot<'_, D> {
    pub fn revision(&self) -> u64 {
        self.view.revision
    }

    pub fn rows(&self) -> &[AttachmentRow] {
        &self.rows
    }

    /// The consumer must publish inside this bounded, synchronous callback,
    /// while it still owns the caller binding borrowed by the snapshot. The
    /// callback must not reenter the VFS, drop VFS pins, park, or perform IPC.
    pub fn install<T>(self, publish: impl FnOnce(Vec<AttachmentRow>) -> T) -> Result<T, Error> {
        let mut fs = self.view.owner().lock();
        check_revision(&fs, self.view.revision)?;
        if fs.attachment_rows(self.view.pair.root, self.view.caller)? != self.rows {
            return Err(Error::Stale);
        }
        let installed = publish(self.rows);
        drop(fs);
        Ok(installed)
    }
}

#[cfg(test)]
mod tests;

#[cfg(not(target_os = "none"))]
mod device;
#[cfg(not(target_os = "none"))]
pub use device::*;

#[cfg(all(target_os = "none", feature = "vfs-n1o-fat-test"))]
mod native;
#[cfg(all(target_os = "none", feature = "vfs-n1o-fat-test"))]
pub use native::qualify_native_fat;
#[cfg(all(target_os = "none", feature = "vfs-c1e1-test"))]
pub use native::storage_caller;
#[cfg(all(target_os = "none", feature = "vfs-c2j1a-native-test"))]
pub use native::multi_virtio_caller;
#[cfg(all(target_os = "none", feature = "vfs-c1e12-test"))]
pub use native::{fat_mapping_byte, FAT_MAPPING_BYTES};
#[cfg(all(target_os = "none", feature = "vfs-c1e1-test", not(feature = "vfs-c1e2-test")))]
pub use native::qualify_storage;
#[cfg(all(target_os = "none", feature = "vfs-c1e2-test"))]
pub use native::{Device as StorageDevice, RetainedStorage};

/// An unclean receipt can release a logical lease while leaving a hardware
/// obligation. No subsequent lease or shutdown retry can clear that latch.
#[cfg(any(test, all(target_os = "none", feature = "vfs-c1e2-test")))]
#[derive(Default)]
struct ShutdownDma(Option<u64>);

#[cfg(any(test, all(target_os = "none", feature = "vfs-c1e2-test")))]
impl ShutdownDma {
    fn record(&mut self, lease: u64, pending: bool) {
        if pending {
            self.0.get_or_insert(lease);
        }
    }

    fn require_settled(&self, log: impl FnOnce(u64)) -> Result<(), u64> {
        if let Some(lease) = self.0 {
            log(lease);
            return Err(16);
        }
        Ok(())
    }
}

#[test]
fn shutdown_retries_preserve_first_unsettled_controller_obligation() {
    let mut dma = ShutdownDma::default();
    dma.record(1, false);
    assert_eq!(dma.require_settled(|_| unreachable!()), Ok(()));
    dma.record(2, true);
    for _ in 0..2 {
        assert_eq!(dma.require_settled(|lease| assert_eq!(lease, 2)), Err(16));
        dma.record(3, false);
        dma.record(4, true);
    }
}
