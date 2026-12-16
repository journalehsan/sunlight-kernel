use super::*;
use crate::{check_permission, Credential, PermCheck, Tmpfs};
use alloc::{sync::Arc, vec::Vec};

pub(super) enum DeviceState {
    Active,
    Closing,
    Settling(Arc<()>),
}

impl DeviceState {
    pub(super) fn closed(&self) -> bool {
        !matches!(self, Self::Active)
    }
}

#[derive(Debug, PartialEq, Eq)]
pub struct AttachmentRow {
    pub slot: u64,
    pub incarnation: u64,
    pub id: u64,
    pub parent_id: u64,
    pub source: u64,
    pub protected: bool,
    pub fat: bool,
    pub mountpoint: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AttachmentCapacity {
    /// Full mount ID, including its incarnation, as in AttachmentRow::id.
    pub id: u64,
    pub unit: u32,
    pub blocks: u32,
    pub free: u32,
    pub fat: bool,
}

/// Unique work item for one closing mount incarnation.
pub struct DeviceWithdrawal<D: BlockDevice> {
    id: u64,
    transaction: Arc<()>,
    backend: FatFs<D>,
    synchronized: bool,
    disconnected: bool,
}

impl<D: BlockDevice> DeviceWithdrawal<D> {
    pub fn device(&self) -> &D {
        self.backend.fat.device()
    }

    /// The coordinator checks the original committed connection, never a path.
    pub fn observe_disconnect(&mut self, removed: impl FnOnce(&D) -> bool) {
        self.disconnected |= removed(self.device());
    }

    pub fn is_unclean(&self) -> bool {
        (self.disconnected || self.backend.fat.media_uncertain()) && !self.device().is_read_only()
    }

    pub fn synchronize(&mut self) -> Result<(), FsError> {
        self.synchronized = false;
        if self.is_unclean() { return Err(FsError::Io); }
        if !self.device().is_read_only() {
            self.backend.sync_dir("/")?;
        }
        self.synchronized = true;
        Ok(())
    }
}

fn copy_path(path: &str) -> Result<String, FsError> {
    let mut owned = String::new();
    owned
        .try_reserve_exact(path.len())
        .map_err(|_| FsError::NoMemory)?;
    owned.push_str(path);
    Ok(owned)
}

impl<D: BlockDevice> Vfs<D> {
    /// Resolve and sample capacity under the same exclusive namespace borrow.
    /// Capacity needs a live mount incarnation, so the lookup only needs
    /// existence and search permissions for objects inside that mount.
    pub fn attachment_capacity_beneath(
        &mut self,
        root: FileHandle,
        cwd: FileHandle,
        path: &str,
        caller: Credential,
    ) -> Result<AttachmentCapacity, FsError> {
        let resolved = self.walk_beneath(root, cwd, path, caller, |fs, parent, _| fs.stat(parent))?;
        let stat = self.stat(resolved.as_str())?;
        if path.ends_with('/') && stat.file_type != FileType::Directory {
            return Err(FsError::NotDir);
        }
        let (slot, _) = self.resolve_mount(resolved.as_str())?;
        let mount = self.mounts[slot].as_ref().ok_or(FsError::NotFound)?;
        let id = u64::from(mount.tag) + 1;
        let (fat, (unit, blocks, free)) = match &mount.fs {
            FsNode::Ram(fs) => (false, fs.block_capacity()),
            FsNode::Fat(_) if matches!(mount.device_attachment, Some(DeviceState::Active)) => {
                (true, self.fat_capacity(id)?)
            }
            FsNode::Fat(_) => return Err(FsError::Unsupported),
        };
        Ok(AttachmentCapacity {
            id,
            unit,
            blocks,
            free,
            fat,
        })
    }

    pub fn topology_revision(&self) -> u64 {
        self.topology_revision
    }

    pub(super) fn next_topology_revision(&self) -> Result<u64, FsError> {
        self.topology_revision
            .checked_add(1)
            .ok_or(FsError::NoSpace)
    }

    pub(super) fn advance_topology(&mut self) -> Result<(), FsError> {
        self.topology_revision = self.next_topology_revision()?;
        Ok(())
    }

    pub(super) fn check_attachment_ancestor(&self, path: &str) -> Result<(), FsError> {
        if self.mounts.iter().flatten().any(|mount| {
            !mount.protected
                && (matches!(mount.fs, FsNode::Ram(_)) || mount.device_attachment.is_some())
                && path::strip_mount(&mount.path, path).is_some()
        }) {
            return Err(FsError::Busy);
        }
        Ok(())
    }

    pub fn validate_tmpfs_attachment(&mut self, target: &str) -> Result<ObjectMetadata, FsError> {
        self.validate_device_attachment(target, false)
    }

    pub fn validate_device_attachment(&mut self, target: &str, protected_boot: bool) -> Result<ObjectMetadata, FsError> {
        self.next_topology_revision()?;
        self.validate_attachment_target(target, None, protected_boot)?;
        let parent = parent_path(target)?;
        let name = target.rsplit('/').next().ok_or(FsError::InvalidPath)?;
        let mut listed = false;
        self.read_dir(parent, &mut |entry| {
            listed =
                entry.name_bytes() == name.as_bytes() && entry.file_type == FileType::Directory;
            !listed
        })?;
        if !listed {
            return Err(FsError::NotFound);
        }
        if !self
            .mounts
            .iter()
            .enumerate()
            .any(|(slot, mount)| mount.is_none() && self.next_tags[slot] <= u16::from(u8::MAX))
        {
            return Err(FsError::TooManyOpenFiles);
        }
        self.lookup_metadata(target)
    }

    pub fn attach_tmpfs(&mut self, target: &str, mut fs: Tmpfs) -> Result<u64, FsError> {
        self.validate_tmpfs_attachment(target)?;
        fs.validate_attachment_backend()?;
        let slot = self
            .mounts
            .iter()
            .enumerate()
            .position(|(slot, mount)| mount.is_none() && self.next_tags[slot] <= u16::from(u8::MAX))
            .ok_or(FsError::TooManyOpenFiles)?;
        let id = u64::from(self.next_tags[slot]) + 1;
        self.mount_with_metadata(target, FsNode::Ram(fs), 0, false)?;
        Ok(id)
    }

    /// Caller holds the namespace reservation and the device admission pin.
    /// Target validation must already have completed; this step performs no I/O.
    pub fn publish_prepared_device(&mut self, target: &str, fs: FatFs<D>) -> Result<u64, FsError> {
        self.publish_prepared_device_with_metadata(target, fs, 0, false)
    }

    pub fn publish_prepared_device_with_metadata(
        &mut self,
        target: &str,
        fs: FatFs<D>,
        source: u64,
        protected: bool,
    ) -> Result<u64, FsError> {
        self.publish_retained_device(target, source, protected, || fs)
    }

    /// Takes the retained backend only after all fallible namespace checks.
    /// The caller must hold the reservation and device admission pin.
    pub fn publish_retained_device(
        &mut self,
        target: &str,
        source: u64,
        protected: bool,
        take_backend: impl FnOnce() -> FatFs<D>,
    ) -> Result<u64, FsError> {
        self.publish_retained_device_with_owner(target, source, protected, None, take_backend)
    }

    pub fn publish_retained_device_with_owner(
        &mut self,
        target: &str,
        source: u64,
        protected: bool,
        private_owner: Option<u32>,
        take_backend: impl FnOnce() -> FatFs<D>,
    ) -> Result<u64, FsError> {
        if private_owner.is_some() && (protected || source == 0 || !target.starts_with("/mnt/")) {
            return Err(FsError::PermissionDenied);
        }
        self.check_fat_admission()?;
        let slot = self.install_mount(target, source, protected, || {
            let mut backend = take_backend();
            backend.user_storage = protected && target == "/state";
            backend.private_owner = private_owner;
            backend.stable_objects = true;
            FsNode::Fat(backend)
        })?;
        let mount = self.mounts[slot].as_mut().unwrap();
        mount.device_attachment = Some(DeviceState::Active);
        Ok(u64::from(mount.tag) + 1)
    }

    fn device_attachment_index(&self, id: u64) -> Result<usize, FsError> {
        self.mounts
            .iter()
            .position(|mount| {
                mount.as_ref().is_some_and(|mount| {
                    u64::from(mount.tag) + 1 == id && mount.device_attachment.is_some()
                })
            })
            .ok_or(FsError::NotFound)
    }

    /// Attachment whose writable FAT backend has entered containment. The
    /// mount remains installed for verification; its lease cannot be released
    /// or reacquired through the clean withdrawal path.
    pub fn quarantined_attachment(&self) -> Option<u64> {
        self.mounts.iter().flatten().find_map(|mount| {
            let FsNode::Fat(backend) = &mount.fs else { return None };
            (backend.fat.media_uncertain() && !backend.fat.device().is_read_only())
                .then(|| u64::from(mount.tag) + 1)
        })
    }

    /// True while any retained writable FAT mount is uncertain. New FAT
    /// publication in this namespace is refused under this state.
    pub fn fat_quarantine_active(&self) -> bool {
        self.quarantined_attachment().is_some()
    }

    pub fn prepare_device_withdrawal(&mut self, id: u64) -> Result<DeviceWithdrawal<D>, FsError> {
        self.prepare_device_retirement(id, false, false)
    }

    pub fn prepare_shutdown_withdrawal(&mut self, id: u64) -> Result<DeviceWithdrawal<D>, FsError> {
        self.prepare_device_retirement(id, true, false)
    }

    /// Allows the trusted shutdown coordinator to obtain quarantined work.
    /// The coordinator must authenticate provider retirement before commit.
    pub fn prepare_shutdown_with_unclean_withdrawal(&mut self, id: u64) -> Result<DeviceWithdrawal<D>, FsError> {
        self.prepare_device_retirement(id, true, true)
    }

    pub fn next_shutdown_attachment(&self) -> Option<u64> {
        self.mounts.iter().flatten().find_map(|mount| {
            mount.device_attachment.as_ref().map(|_| u64::from(mount.tag) + 1)
        })
    }

    pub fn disconnected_attachment(&self, removed: impl Fn(&D) -> bool) -> Option<(u64, usize, bool)> {
        self.mounts.iter().flatten().find_map(|mount| {
            let state = mount.device_attachment.as_ref()?;
            let FsNode::Fat(backend) = &mount.fs else { return None };
            (!mount.protected && (backend.fat.device().is_read_only() || !backend.fat.media_uncertain()) && removed(backend.fat.device()))
                .then_some((u64::from(mount.tag) + 1, mount.open_handles as usize, !state.closed()))
        })
    }

    pub fn retry_device_withdrawal(&mut self, work: DeviceWithdrawal<D>) -> Result<(), FsError> {
        let index = self.device_attachment_index(work.id)?;
        let mount = self.mounts[index].as_mut().unwrap();
        if !matches!(&mount.device_attachment, Some(DeviceState::Settling(transaction))
            if Arc::ptr_eq(transaction, &work.transaction)) {
            return Err(FsError::BadHandle);
        }
        mount.fs = FsNode::Fat(work.backend);
        mount.device_attachment = Some(DeviceState::Closing);
        Ok(())
    }

    fn prepare_device_retirement(
        &mut self,
        id: u64,
        shutdown: bool,
        allow_unclean: bool,
    ) -> Result<DeviceWithdrawal<D>, FsError> {
        let index = self.device_attachment_index(id)?;
        if self.mounts[index].as_ref().unwrap().protected && !shutdown {
            return Err(FsError::PermissionDenied);
        }
        if matches!(
            self.mounts[index].as_ref().unwrap().device_attachment,
            Some(DeviceState::Active)
        ) {
            self.topology_revision
                .checked_add(2)
                .ok_or(FsError::NoSpace)?;
            self.advance_topology()?;
            self.mounts[index].as_mut().unwrap().device_attachment = Some(DeviceState::Closing);
        }
        self.next_topology_revision()?;
        let mount = self.mounts[index].as_mut().unwrap();
        if mount.open_handles != 0 {
            return Err(FsError::Busy);
        }
        if !allow_unclean && matches!(&mount.fs, FsNode::Fat(fs) if fs.fat.media_uncertain() && !fs.fat.device().is_read_only()) {
            return Err(FsError::Io);
        }
        if !matches!(mount.device_attachment, Some(DeviceState::Closing)) {
            return Err(FsError::Busy);
        }
        let transaction = Arc::try_new(()).map_err(|_| FsError::NoMemory)?;
        let FsNode::Fat(backend) =
            core::mem::replace(&mut mount.fs, FsNode::Ram(RamFs::new(&[])))
        else {
            unreachable!()
        };
        mount.device_attachment = Some(DeviceState::Settling(transaction.clone()));
        Ok(DeviceWithdrawal {
            id,
            transaction,
            backend,
            synchronized: false,
            disconnected: false,
        })
    }

    /// Trusted coordinator commits under a covering device release pin.
    pub fn finish_device_withdrawal(&mut self, work: &DeviceWithdrawal<D>) -> Result<(), FsError> {
        self.finish_device_retirement(work, work.synchronized)
    }

    /// Commit a quarantined attachment after authenticated provider retirement
    /// and acquisition of the covering device release pin.
    pub fn finish_unclean_device_withdrawal(&mut self, work: &DeviceWithdrawal<D>) -> Result<(), FsError> {
        self.finish_device_retirement(work, work.is_unclean())
    }

    fn finish_device_retirement(&mut self, work: &DeviceWithdrawal<D>, ready: bool) -> Result<(), FsError> {
        let index = self.device_attachment_index(work.id)?;
        let revision = self.next_topology_revision()?;
        let mount = self.mounts[index].as_ref().unwrap();
        if !matches!(&mount.device_attachment, Some(DeviceState::Settling(transaction))
            if Arc::ptr_eq(transaction, &work.transaction))
        {
            return Err(FsError::BadHandle);
        }
        if !ready || mount.open_handles != 0 {
            return Err(FsError::Busy);
        }
        self.mounts[index] = None;
        self.count -= 1;
        self.topology_revision = revision;
        Ok(())
    }

    pub fn observe_attachment<T>(
        &mut self,
        root: FileHandle,
        path: &str,
        caller: Credential,
        observe: impl FnOnce(u64, &D, bool, bool, bool) -> T,
    ) -> Result<Option<T>, FsError> {
        let resolved = self.walk_beneath(root, root, path, caller, |fs, parent, _| {
            fs.lookup_metadata(parent).map(|metadata| metadata.stat)
        })?;
        let (index, local) = self.resolve_mount(resolved.as_str())?;
        if local != "/" {
            let metadata = self.lookup_metadata(resolved.as_str())?;
            if path.ends_with('/') && metadata.stat.file_type != FileType::Directory {
                return Err(FsError::NotDir);
            }
        }
        let mount = self.mounts[index].as_ref().ok_or(FsError::NotFound)?;
        let Some(state) = &mount.device_attachment else { return Ok(None) };
        let FsNode::Fat(backend) = &mount.fs else { return Ok(None) };
        Ok(Some(observe(
            u64::from(mount.tag) + 1, backend.fat.device(), mount.protected,
            state.closed(), backend.fat.media_uncertain(),
        )))
    }

    pub fn attachment_rows(
        &mut self,
        root: FileHandle,
        caller: Credential,
    ) -> Result<Vec<AttachmentRow>, FsError> {
        let (root_slot, _) = self.unpack_handle(root)?;
        let root_path = self.lookup_anchor(root)?;
        let root_path = root_path.as_str();
        let metadata = self.stat_beneath(root, root, "/", caller)?;
        if !check_permission(&metadata.stat, &caller, PermCheck::Execute) {
            return Err(FsError::PermissionDenied);
        }
        let mut rows = Vec::new();
        rows.try_reserve_exact(self.count)
            .map_err(|_| FsError::NoMemory)?;
        // Parents precede descendants even after slot reuse.
        let mut order = [0; MAX_MOUNTS];
        let mut count = 0;
        for (slot, mount) in self.mounts.iter().enumerate() {
            if mount.is_some() {
                order[count] = slot;
                count += 1;
            }
        }
        order[..count].sort_unstable_by_key(|&slot| self.mounts[slot].as_ref().unwrap().path.len());
        for &slot in &order[..count] {
            let mount = self.mounts[slot].as_ref().unwrap();
            if mount.device_attachment.as_ref().is_some_and(DeviceState::closed) {
                continue;
            }
            let mountpoint = if slot == root_slot {
                copy_path("/")?
            } else {
                let Some(relative) = path::strip_mount(&mount.path, root_path) else {
                    continue;
                };
                if relative == "/" {
                    return Err(FsError::BadHandle);
                }
                copy_path(relative)?
            };
            let id = u64::from(mount.tag) + 1;
            let incarnation = u64::from(mount.tag) / MAX_MOUNTS as u64 + 1;
            let source = mount.source;
            let protected = mount.protected;
            let fat = matches!(mount.fs, FsNode::Fat(_));
            let supported = matches!(mount.fs, FsNode::Ram(_)) || mount.device_attachment.is_some();
            let stat = match self.stat_beneath(root, root, &mountpoint, caller) {
                Ok(stat) => stat,
                Err(FsError::PermissionDenied) => continue,
                Err(error) => return Err(error),
            };
            if !check_permission(&stat.stat, &caller, PermCheck::Execute) {
                continue;
            }
            if !supported
                || stat.mount_id != slot as u64 + 1
                || stat.mount_generation != incarnation
            {
                return Err(FsError::Unsupported);
            }
            let parent_id = if slot == root_slot {
                id
            } else {
                rows.iter()
                    .rev()
                    .find(|row: &&AttachmentRow| {
                        path::strip_mount(&mountpoint, &row.mountpoint).is_some()
                    })
                    .ok_or(FsError::BadHandle)?
                    .id
            };
            rows.push(AttachmentRow {
                slot: slot as u64 + 1,
                incarnation,
                id,
                parent_id,
                source,
                protected,
                fat,
                mountpoint,
            });
        }
        Ok(rows)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn attachment_revision_exhaustion_preserves_mounts_and_slot_credit() {
        let mut fs = Vfs::<NullDevice>::new();
        fs.mount_tmpfs("/", Tmpfs::new(&[])).unwrap();
        fs.mkdir("/mnt", 0, 0, 0o755).unwrap();
        fs.mkdir("/mnt/a", 0, 0, 0o755).unwrap();
        fs.mkdir("/mnt/b", 0, 0, 0o755).unwrap();
        fs.topology_revision = u64::MAX - 1;
        let id = fs.attach_tmpfs("/mnt/a", Tmpfs::new(&[])).unwrap();
        let tags = fs.next_tags;
        assert_eq!(fs.topology_revision(), u64::MAX);
        assert_eq!(
            fs.attach_tmpfs("/mnt/b", Tmpfs::new(&[])),
            Err(FsError::NoSpace)
        );
        assert_eq!(fs.unmount(id), Err(FsError::NoSpace));
        assert_eq!(fs.next_tags, tags);
        assert_eq!(fs.mount_info(1).unwrap().id, id);
        assert!(fs.mount_info(2).is_none());
        assert_eq!(fs.topology_revision(), u64::MAX);
    }

    #[test]
    fn attachment_backend_pages_return_on_failed_publish_and_withdrawal() {
        let mut fs = Vfs::<NullDevice>::new();
        fs.mount_tmpfs("/", Tmpfs::new(&[])).unwrap();
        fs.mkdir("/mnt", 0, 0, 0o755).unwrap();
        let baseline = sunlight_mm::testutil::live_frames();
        let make = || {
            let mut backend = Tmpfs::new(&[]);
            let handle = backend.create_file("/data", 0, 0, 0o600).unwrap();
            backend.write(handle, 0, b"owned").unwrap();
            backend.close(handle).unwrap();
            assert_eq!(sunlight_mm::testutil::live_frames(), baseline + 2);
            backend
        };
        assert_eq!(
            fs.attach_tmpfs("/mnt/missing", make()),
            Err(FsError::NotFound)
        );
        assert_eq!(sunlight_mm::testutil::live_frames(), baseline);
        let id = fs.attach_tmpfs("/mnt", make()).unwrap();
        let pin = fs.open("/mnt/data").unwrap();
        assert_eq!(fs.unmount(id), Err(FsError::Busy));
        assert_eq!(sunlight_mm::testutil::live_frames(), baseline + 2);
        fs.close(pin).unwrap();
        fs.unmount(id).unwrap();
        assert_eq!(sunlight_mm::testutil::live_frames(), baseline);
    }
}
