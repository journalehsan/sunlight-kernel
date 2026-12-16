//! Copied regular-file operation channel. Scheduler -> broker -> runtime
//! serialization covers admission, publication, parking and completion. Every
//! request carries the full authenticated caller identity; the service must
//! still check it against each descriptor it touches.
use super::*;
use crate::process::ProcessState;
use sunlight_ipc::vfs_rpc::file_transport as api;

/// Queue budget. Once NEXT hands a mutation to the service, only an
/// authenticated completion, failed copyout or owner loss can settle it.
pub(super) const TIMEOUT_TICKS: u64 = 5 * crate::timekeeping::TICK_HZ;

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Error {
    Identity,
    Busy,
    Capacity,
    Protocol,
    NotReady,
}

pub(super) struct Publication {
    id: u64,
    pub(super) identity: AdmissionIdentity,
    pub(super) op: u64,
    pub(super) replied: bool,
    failed: bool,
    woken: bool,
    started_tick: u64,
    pub(super) token: u64,
    compensation: bool,
    writev_fd: Option<i32>,
    executable: bool,
    private: bool,
    buffer: alloc::vec::Vec<u8>,
    observation: Option<(Receipt, alloc::vec::Vec<u8>, [u64; 2])>,
    dispatched: bool,
    cleanup: Option<Cleanup>,
    frames: Option<super::physical::Frames>,
    detached: bool,
    /// Index of the task blocked on this publication. The exact issuer is
    /// recorded; a later resume from a sibling of the same address space is
    /// admitted by `descriptor_owner_relation` and may replace the waiter.
    waiter: Option<usize>,
    /// An acknowledged OPEN is being installed by `finish_open`. A second
    /// entry for the same OPEN returns after that install instead of running
    /// it again, so one token is never duplicated or released twice.
    install_in_flight: bool,
    /// The original exact issuer exited while the operation had not parked.
    /// A related live participant may adopt and complete it unchanged.
    orphaned: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Cleanup {
    Reserved,
    Dispatched,
    Acquired,
    Mapped,
    ReleasePending,
    AwaitingAcknowledgement,
}

impl Publication {
    // These operations can change the medium before REPLY. In contrast,
    // PUBLISH_PRIVATE and runtime publication require ACK to commit.
    fn mutation(&self) -> bool {
        api::namespace_mutation(self.op)
            || matches!(self.op, api::WRITE | api::TRUNCATE | api::SYNC | api::OPEN | api::UNMOUNT_STORAGE)
    }

    pub(super) fn mutation_pending(&self) -> bool {
        self.dispatched && !self.replied && self.mutation()
    }

    fn single_delivery(&self) -> bool {
        self.mutation()
            || (self.op == api::CLOSE && self.woken && !self.compensation)
            || matches!(self.op, api::PUBLISH_STORAGE | api::PUBLISH_PRIVATE)
    }

    fn mapping_settled(&self) -> bool {
        if self.cleanup == Some(Cleanup::Mapped) {
            return !self.frames.as_ref().expect("mapped backing missing frames").live(self.id);
        }
        false
    }
    pub(super) fn owns_backing(&self, registration: Registration) -> bool {
        self.identity.registration == registration && self.cleanup.is_some()
    }

    fn fail_backing(&mut self) {
        self.failed = true;
        self.replied = true;
        self.woken = false;
        if self.cleanup == Some(Cleanup::Reserved) {
            self.cleanup = None;
        }
    }

    fn release_backing(&mut self) {
        if let Some(frames) = self.frames.take() {
            frames.release(self.id);
        }
        let bytes = self.backing_release_frame();
        self.buffer.copy_from_slice(&bytes);
        self.cleanup = Some(Cleanup::ReleasePending);
        self.dispatched = false;
    }

    fn backing_release_frame(&self) -> [u8; api::FRAME_BYTES] {
        api::Request {
            registration: self.identity.registration,
            caller: self.identity.caller,
            request_id: self.id,
            op: api::RELEASE_BACKING,
            token: 0,
            arg0: 0,
            arg1: 0,
            length: 0,
            namespace_id: 0,
            namespace_generation: 0,
            receipt_id: 0,
            receipt_generation: 0,
            directory_generation: 0,
            uid: 0,
            gid: 0,
            payload: &[],
        }
        .encode()
        .expect("reserved backing identity encodes its release")
    }
}

impl Publication {
    fn holds_private_close(&self) -> bool {
        self.private && self.op == api::CLOSE && self.compensation && self.replied
    }
}

/// One caller-owned file request. Borrowed paths and payloads stay valid only
/// for the duration of the syscall that admits them.
pub(crate) enum FileOperation<'a> {
    #[allow(dead_code)]
    AcquireBacking { token: u64, offset: u64, length: u64 },
    ObserveMount { path: Option<&'a str> },
    #[cfg(any(feature = "vfs_c1e2_test", feature = "vfs_c2d_candidate", feature = "vfs_c2e_candidate"))]
    MutateNamespace { op: u64, flags: u64, anchor: u64, paths: &'a str, storage_admin: bool },
    #[cfg(feature = "vfs_c1e1_test")]
    PrepareStorage { source: u64, path: &'a str, protected_boot: bool, user_data_uid: Option<u32> },
    #[cfg(feature = "vfs_c1e2_test")]
    AbortStorage { token: u64 },
    #[cfg(feature = "vfs_c1e2_test")]
    PublishStorage { token: u64 },
    #[cfg(feature = "vfs_c1e2_test")]
    InventoryStorage { index: u64 },
    #[cfg(feature = "vfs_c1e2_test")]
    AccessStatus { id: u64, selector: u64, path: &'a [u8] },
    #[cfg(any(test, feature = "vfs_c1e2_test"))]
    UnmountStorage { token: u64 },
    #[cfg(feature = "vfs_c2j3a_candidate")]
    SettleShutdown,
    Open {
        anchor: u64,
        path: &'a str,
        access: u64,
        mode: u64,
    },
    PublishPrivate { token: u64, paths: &'a str, replace: bool },
    #[cfg(feature = "vfs_c2j3a_candidate")]
    PublishRuntime { token: u64, artifact: u64 },
    #[cfg(feature = "vfs_c2j3a_candidate")]
    RetireRuntime { token: u64, generation: u64 },
    Read {
        token: u64,
        length: usize,
    },
    #[cfg(any(test, feature = "vfs_c2e_candidate", all(debug_assertions, any(feature = "vfs_d1b_test", feature = "vfs_service_private_mmap"))))]
    Pread { token: u64, offset: u64, length: usize },
    Write {
        token: u64,
        append: bool,
        payload: &'a [u8],
    },
    Writev { fd: i32, token: u64, append: bool, payload: &'a [u8] },
    Seek {
        token: u64,
        whence: u64,
        offset: i64,
    },
    #[cfg(feature = "vfs_c2e_candidate")]
    ReadDirectory { path: &'a str, offset: usize, count: usize },
    #[cfg(feature = "vfs_c2e_candidate")]
    ResolvePath { path: &'a str, directory: bool, access_mode: u8 },
    #[cfg(feature = "vfs_c2e_candidate")]
    ReadDirectoryFd { token: u64, length: usize },
    #[cfg(feature = "vfs_c2e_candidate")]
    StatAt { token: u64, path: &'a str },
    Stat {
        token: u64,
    },
    Truncate {
        token: u64,
    },
    Sync {
        token: u64,
    },
    Close {
        token: u64,
    },
    Dup {
        token: u64,
    },
}

impl FileOperation<'_> {
    fn private(&self) -> bool {
        match *self {
            Self::Open { access, .. } => access & api::OPEN_PRIVATE != 0,
            Self::PublishPrivate { .. } => true,
            _ => false,
        }
    }

    fn token(&self) -> u64 {
        match *self {
            #[cfg(feature = "vfs_c2j3a_candidate")]
            Self::SettleShutdown => 0,
            Self::ObserveMount { .. } => 0,
            #[cfg(any(feature = "vfs_c1e2_test", feature = "vfs_c2d_candidate", feature = "vfs_c2e_candidate"))]
            Self::MutateNamespace { anchor, .. } => anchor,
            #[cfg(feature = "vfs_c1e1_test")]
            Self::PrepareStorage { source, .. } => source,
            #[cfg(feature = "vfs_c1e2_test")]
            Self::AbortStorage { token } | Self::PublishStorage { token } => token,
            #[cfg(any(test, feature = "vfs_c1e2_test"))]
            Self::UnmountStorage { token } => token,
            #[cfg(feature = "vfs_c1e2_test")]
            Self::InventoryStorage { index } => index,
            #[cfg(feature = "vfs_c1e2_test")]
            Self::AccessStatus { id, .. } => id,
            Self::Open { anchor, .. } => anchor,
            Self::PublishPrivate { token, .. } => token,
            #[cfg(feature = "vfs_c2j3a_candidate")]
            Self::PublishRuntime { token, .. } | Self::RetireRuntime { token, .. } => token,
            #[cfg(any(test, feature = "vfs_c2e_candidate", all(debug_assertions, any(feature = "vfs_d1b_test", feature = "vfs_service_private_mmap"))))]
            Self::Pread { token, .. } => token,
            #[cfg(feature = "vfs_c2e_candidate")]
            Self::StatAt { token, .. } => token,
            #[cfg(feature = "vfs_c2e_candidate")]
            Self::ReadDirectoryFd { token, .. } => token,
            #[cfg(feature = "vfs_c2e_candidate")]
            Self::ReadDirectory { .. } | Self::ResolvePath { .. } => 0,
            Self::Read { token, .. }
            | Self::AcquireBacking { token, .. }
            | Self::Write { token, .. }
            | Self::Writev { token, .. }
            | Self::Seek { token, .. }
            | Self::Stat { token }
            | Self::Truncate { token }
            | Self::Sync { token }
            | Self::Close { token }
            | Self::Dup { token } => token,
        }
    }

    fn op(&self) -> u64 {
        match self {
            #[cfg(feature = "vfs_c2j3a_candidate")]
            Self::SettleShutdown => api::SETTLE_SHUTDOWN,
            Self::ObserveMount { path: None } => api::MOUNTINFO,
            Self::ObserveMount { path: Some(_) } => api::STATFS,
            #[cfg(any(feature = "vfs_c1e2_test", feature = "vfs_c2d_candidate", feature = "vfs_c2e_candidate"))]
            Self::MutateNamespace { op, .. } => *op,
            #[cfg(feature = "vfs_c1e1_test")]
            Self::PrepareStorage { .. } => api::PREPARE_STORAGE,
            #[cfg(feature = "vfs_c1e2_test")]
            Self::AbortStorage { .. } => api::ABORT_STORAGE,
            #[cfg(feature = "vfs_c1e2_test")]
            Self::PublishStorage { .. } => api::PUBLISH_STORAGE,
            #[cfg(feature = "vfs_c1e2_test")]
            Self::InventoryStorage { .. } => api::INVENTORY_STORAGE,
            #[cfg(feature = "vfs_c1e2_test")]
            Self::AccessStatus { .. } => api::ACCESS_STATUS,
            #[cfg(any(test, feature = "vfs_c1e2_test"))]
            Self::UnmountStorage { .. } => api::UNMOUNT_STORAGE,
            Self::Open { .. } => api::OPEN,
            Self::PublishPrivate { .. } => api::PUBLISH_PRIVATE,
            #[cfg(feature = "vfs_c2j3a_candidate")]
            Self::PublishRuntime { .. } => api::PUBLISH_RUNTIME,
            #[cfg(feature = "vfs_c2j3a_candidate")]
            Self::RetireRuntime { .. } => api::RETIRE_RUNTIME,
            Self::Read { .. } => api::READ,
            Self::AcquireBacking { .. } => api::ACQUIRE_BACKING,
            #[cfg(any(test, feature = "vfs_c2e_candidate", all(debug_assertions, any(feature = "vfs_d1b_test", feature = "vfs_service_private_mmap"))))]
            Self::Pread { .. } => api::PREAD,
            Self::Write { .. } | Self::Writev { .. } => api::WRITE,
            Self::Seek { .. } => api::SEEK,
            Self::Stat { .. } => api::STAT,
            #[cfg(feature = "vfs_c2e_candidate")]
            Self::StatAt { .. } => api::STAT_AT,
            #[cfg(feature = "vfs_c2e_candidate")]
            Self::ReadDirectory { .. } => api::READ_DIRECTORY,
            #[cfg(feature = "vfs_c2e_candidate")]
            Self::ResolvePath { .. } => api::RESOLVE_PATH,
            #[cfg(feature = "vfs_c2e_candidate")]
            Self::ReadDirectoryFd { .. } => api::READ_DIRECTORY_FD,
            Self::Truncate { .. } => api::TRUNCATE,
            Self::Sync { .. } => api::SYNC,
            Self::Close { .. } => api::CLOSE,
            Self::Dup { .. } => api::DUP,
        }
    }
}

/// Caller-owned terminal result. Payload is valid until dropped.
pub(crate) struct FileCompletion {
    pub(crate) op: u64,
    pub(crate) errno: u64,
    pub(crate) result0: u64,
    pub(crate) result1: u64,
    pub(crate) registration_epoch: u64,
    pub(crate) payload: alloc::vec::Vec<u8>,
}

pub(crate) enum FileCall {
    Pending,
    Complete(FileCompletion),
}

impl Runtime {
    pub(super) fn group_retained_file_busy(&self, owner: usize, sched: &Scheduler) -> bool {
        self.file_publications.iter().flatten().any(|publication| {
            !publication.compensation
                && (publication.op == api::OPEN || api::retained_path(publication.op))
                && sched.processes.iter().enumerate().any(|(idx, process)| {
                    process_identity(process) == publication.identity.caller
                        && sched.shared_process_index(idx) == owner
                })
        })
    }
    #[cfg(all(not(test), debug_assertions, feature = "vfs_d2b_test"))]
    pub(crate) fn fixture_mapping_read(
        &self,
        caller: Caller,
        service: Caller,
        id: u64,
    ) -> Option<(u64, u64)> {
        let registration = self.registry.active()?;
        if !owner_matches(registration.owner, service) {
            return None;
        }
        self.file_publications.iter().flatten().find_map(|p| {
            (p.id == id
                && p.identity.caller == caller
                && p.identity.registration == registration
                && p.op == api::PREAD
                && !p.replied)
                .then_some((registration.epoch, p.token))
        })
    }

    fn check_descriptor(
        &self,
        identity: AdmissionIdentity,
        descriptor: Option<(Caller, u64)>,
    ) -> Result<(), Error> {
        if self.registry.active() == Some(identity.registration)
            && descriptor == Some((identity.caller, identity.registration.epoch))
        {
            Ok(())
        } else {
            Err(Error::NotReady)
        }
    }

    /// Hold the file-owner barrier until the kernel has published every
    /// surviving descriptor transfer for this caller. Set before retirement so
    /// the service cannot observe an empty transfer set in the publication gap.
    pub(super) fn expect_file_transfer(&mut self, caller: Caller) {
        for remote in self.remote.iter_mut().flatten() {
            for delivery in remote.callers.iter_mut().flatten() {
                if delivery.caller == caller {
                    delivery.file_transfer_pending = true;
                }
            }
        }
    }

    /// Publication is complete (successfully or fail-closed). Pending transfer
    /// publications, if any, still keep the barrier closed until they reply.
    pub(super) fn finish_file_transfer(&mut self, caller: Caller) {
        for remote in self.remote.iter_mut().flatten() {
            for delivery in remote.callers.iter_mut().flatten() {
                if delivery.caller == caller {
                    delivery.file_transfer_pending = false;
                }
            }
        }
    }

    pub(super) fn expire_files(&mut self, now_tick: u64) {
        for slot in &mut self.file_publications {
            let Some(publication) = slot.as_mut().filter(|p| p.cleanup.is_some()) else {
                continue;
            };
            if publication.mapping_settled() {
                publication.release_backing();
            }
            if now_tick.wrapping_sub(publication.started_tick) < TIMEOUT_TICKS {
                continue;
            }
            match publication.cleanup {
                Some(Cleanup::AwaitingAcknowledgement) => {
                    publication.cleanup = Some(Cleanup::ReleasePending);
                }
                Some(Cleanup::Dispatched | Cleanup::Reserved) if !publication.replied => {
                    publication.fail_backing();
                }
                _ => {}
            }
        }
        let busy = self.file_publications.iter().flatten()
            .find(|p| p.mutation_pending()).map(|p| p.identity.registration);
        for publication in self.file_publications.iter_mut().flatten() {
            // A close/transfer queued behind a slow mutation still owes the
            // service its token. Charge its wait only while it can be pulled.
            if busy == Some(publication.identity.registration) && matches!(publication.op, api::CLOSE | api::TRANSFER) {
                publication.started_tick = now_tick;
            }
            if publication.cleanup.is_none()
                && !publication.mutation_pending()
                && !publication.compensation
                && !publication.replied
                && now_tick.wrapping_sub(publication.started_tick) >= TIMEOUT_TICKS
            {
                #[cfg(feature = "vfs_c2j3a_candidate")]
                if publication.op == api::SETTLE_SHUTDOWN {
                    crate::serial_println!("[VFS-SHUTDOWN] timed out waiting for quiescence or settlement");
                }
                #[cfg(feature = "vfs_c1e1_test")]
                publication.cancel_storage();
                publication.failed = true;
                publication.replied = true;
                publication.buffer.clear();
            }
        }
        // Kernel-origin transfers and fire-and-forget closes have no caller to
        // take their terminal result. Once terminal (success, refusal or
        // timeout) the slot is free; the barrier may then proceed and close
        // anything left untransferred.
        for slot in &mut self.file_publications {
            if slot.as_ref().is_some_and(|publication| {
                matches!(publication.op, api::TRANSFER | api::CLOSE) && publication.replied
                    && !publication.executable && !publication.holds_private_close()
            }) {
                *slot = None;
            }
        }
    }

    pub(super) fn caller_publication(&self, caller: Caller) -> Option<usize> {
        self.file_publications
            .iter()
            // A fire-and-forget close names the live caller but does not own
            // it: the fd is already consumed and the caller may proceed with a
            // new operation while the service finishes the teardown.
            .position(|p| {
                p.as_ref()
                    .is_some_and(|p| p.identity.caller == caller && p.op != api::CLOSE && !p.detached)
            })
    }

    /// A WRITE or SYNC accepted from an exact issuer of this task's table and
    /// still awaiting its result. Used by `close` only to address the accepted
    /// owner so an operation and its teardown meet in one service row.
    pub(super) fn parked_owner(&self, issuer: Caller, token: u64) -> Option<Caller> {
        let mut candidates = self.file_publications.iter().flatten().filter(|p| {
            matches!(p.op, api::WRITE | api::SYNC)
                && p.token == token
                && p.dispatched
                && !p.replied
                && !p.detached
                && (p.identity.caller == issuer
                    || descriptor_owner_relation(p.identity.caller, issuer))
        });
        let owner = candidates.next()?.identity.caller;
        candidates.next().is_none().then_some(owner)
    }

    /// The publication this authenticated issuer may resume. Its own exact
    /// continuation wins. Otherwise a sibling sharing its address space may
    /// resume an operation orphaned by the exact issuer's exit; every
    /// candidate is authenticated by token, op, fd and registration, and an
    /// ambiguous set is refused.
    pub(super) fn continuation_slot(&self, caller: Caller, op: u64, writev_fd: Option<i32>) -> Option<usize> {
        let matches = |p: &Publication| {
            p.op == op && p.writev_fd == writev_fd && !p.detached
                && self.registry.active() == Some(p.identity.registration)
        };
        if let Some(slot) = self.caller_publication(caller) {
            let publication = self.file_publications[slot].as_ref().unwrap();
            return matches(publication).then_some(slot);
        }
        let mut related = self.file_publications.iter().enumerate().filter(|(_, p)| {
            p.as_ref().is_some_and(|p| {
                matches(p) && (p.orphaned || p.waiter.is_none())
                    && descriptor_owner_relation(p.identity.caller, caller)
            })
        });
        match (related.next(), related.next()) {
            (Some((slot, _)), None) => Some(slot),
            _ => None,
        }
    }

    /// A late PREAD has no cursor side effect and its reply no longer names
    /// a publication. Keep this narrower than whole-image retirement.
    #[cfg(any(test, feature = "vfs_c2e_candidate", all(debug_assertions, feature = "vfs_service_private_mmap")))]
    fn cancel_mapping_read(&mut self, caller: Caller, epoch: u64, token: u64) {
        if let Some(slot) = self.caller_publication(caller) {
            let publication = self.file_publications[slot].as_ref().unwrap();
            if publication.op == api::PREAD
                && publication.token == token
                && publication.identity.registration.epoch == epoch
            {
                self.file_publications[slot] = None;
            }
        }
    }

    #[cfg(feature = "vfs_c2e_candidate")]
    pub(super) fn settle_executable(&mut self, caller: Caller) {
        if let Some(slot) = self.caller_publication(caller) {
            let pending = self.file_publications[slot].as_ref().unwrap();
            if pending.op == api::OPEN && pending.executable {
                if pending.replied && !pending.failed {
                    let _ = self.finish_open(slot, |_, _| Err(125));
                } else {
                    self.file_publications[slot] = None;
                }
            }
        }
        if let Some(close) = self.file_publications.iter_mut().flatten().find(|p| {
            p.identity.caller == caller && p.op == api::CLOSE && p.executable
        }) {
            let (epoch, token) = (close.identity.registration.epoch, close.token);
            close.executable = false;
            close.replied = false;
            self.cancel_mapping_read(caller, epoch, token);
        }
    }

    /// Lexicographically latest retained metadata lease for this caller. The
    /// service still proves the receipt names a live binding before publishing.
    pub(super) fn caller_receipt(&self, identity: AdmissionIdentity) -> Option<Receipt> {
        self.remote
            .iter()
            .flatten()
            .find(|r| r.registration == identity.registration)
            .into_iter()
            .flat_map(|r| r.local.iter().flatten())
            .filter_map(|lease| match lease {
                LocalLease::Bound { receipt, binding }
                    if receipt.scope().caller == identity.caller
                        && binding.validate(identity).is_ok() => Some(*receipt),
                _ => None,
            })
            .max_by_key(|receipt| receipt.request_id())
    }

    pub(super) fn publish_file(
        &mut self,
        identity: AdmissionIdentity,
        operation: FileOperation<'_>,
        receipt: Option<Receipt>,
        sched: &mut Scheduler,
    ) -> Result<(), Error> {
        if self.registry.active() != Some(identity.registration) {
            return Err(Error::NotReady);
        }
        #[cfg(feature = "vfs_c2j3a_candidate")]
        if crate::vfs_n1j_test::shutdown_started() {
            if option_env!("SUNLIGHT_QT19_TRACE") == Some("1") && operation.op() == api::SETTLE_SHUTDOWN {
                for pending in self.file_publications.iter().flatten() {
                    crate::serial_println!(
                        "[QT19-SHUTDOWN] pending id={} op={} owner={:?} epoch={} token={} dispatched={} replied={} failed={} compensation={} started={}",
                        pending.id, pending.op, pending.identity.caller,
                        pending.identity.registration.epoch, pending.token, pending.dispatched,
                        pending.replied, pending.failed, pending.compensation, pending.started_tick,
                    );
                }
            }
            match operation.op() {
                api::SETTLE_SHUTDOWN if !self.file_publications.iter().flatten()
                    .any(|pending| pending.op == api::SETTLE_SHUTDOWN) => {}
                api::ABORT_STORAGE | api::CLOSE => {}
                _ => return Err(Error::Busy),
            }
        }
        let idx = sched
            .processes
            .iter()
            .position(|p| process_identity(p) == identity.caller && !p.is_exiting())
            .ok_or(Error::Identity)?;
        if !super::can_park_caller(sched, idx)
            || sched.processes[idx].pending_call.is_some()
            || file_reply_conflict(&sched.processes[idx], operation.op())
            || self.caller_publication(identity.caller).is_some()
        {
            return Err(Error::Busy);
        }
        let slot = self
            .file_publications
            .iter()
            .position(Option::is_none)
            .ok_or(Error::Capacity)?;
        if operation.op() == api::ACQUIRE_BACKING
            && self.file_publications.iter().flatten().filter(|p| p.cleanup.is_some()).count()
                >= api::BACKING_CAPACITY
        {
            return Err(Error::Capacity);
        }
        // Leave request capacity for I/O and publication while protected
        // descriptions reserve their exact CLOSE frames.
        if operation.op() == api::OPEN && operation.private()
            && self.file_publications.iter().flatten().filter(|p| {
                p.private && matches!(p.op, api::OPEN | api::CLOSE)
            }).count() >= self.file_publications.len() / 2
        {
            return Err(Error::Capacity);
        }
        let request_id = self.file_ids.allocate().ok_or(Error::Capacity)?;
        let (op, token, arg0, arg1, payload, receipt_words) = match &operation {
            FileOperation::ObserveMount { path } => {
                let receipt = receipt.ok_or(Error::NotReady)?;
                (operation.op(), 0, 0, 0, path.unwrap_or("").as_bytes(),
                    Some((receipt.scope().namespace_id, receipt.scope().namespace_generation,
                        receipt.request_id(), receipt.generation())))
            }
            #[cfg(any(feature = "vfs_c1e2_test", feature = "vfs_c2d_candidate", feature = "vfs_c2e_candidate"))]
            FileOperation::MutateNamespace { op, flags, anchor, paths, storage_admin } => {
                let receipt = receipt.ok_or(Error::NotReady)?;
                if !api::namespace_mutation(*op) {
                    return Err(Error::Protocol);
                }
                let distinct = *op == api::RENAME && *anchor != 0 && *flags != 0;
                let options = u64::from(*storage_admin) | if distinct { api::RENAME_DISTINCT_DIRS } else { 0 };
                (*op, *anchor, *flags, options, paths.as_bytes(),
                    Some((receipt.scope().namespace_id, receipt.scope().namespace_generation,
                        receipt.request_id(), receipt.generation())))
            }
            #[cfg(feature = "vfs_c1e1_test")]
            FileOperation::PrepareStorage { source, path, protected_boot, user_data_uid } => {
                let policy = if user_data_uid.is_some() {
                    sunlight_ipc::storage::PRIVATE_USER_DATA_ATTACHMENT
                } else {
                    u64::from(*protected_boot)
                };
                (api::PREPARE_STORAGE, *source, u64::from(user_data_uid.unwrap_or(0)),
                    policy, path.as_bytes(), None)
            }
            #[cfg(feature = "vfs_c1e2_test")]
            FileOperation::AbortStorage { token } => (api::ABORT_STORAGE, *token, 0, 0, &[][..], None),
            #[cfg(feature = "vfs_c1e2_test")]
            FileOperation::PublishStorage { token } => {
                (api::PUBLISH_STORAGE, *token, 0, 0, &[][..], None)
            }
            #[cfg(feature = "vfs_c1e2_test")]
            FileOperation::InventoryStorage { index } => {
                (api::INVENTORY_STORAGE, *index, 0, 0, &[][..], None)
            }
            #[cfg(feature = "vfs_c1e2_test")]
            FileOperation::AccessStatus { id, selector, path } => {
                (api::ACCESS_STATUS, *id, *selector, ::sunlight_ipc::vfs_rpc::access::VERSION, *path, None)
            }
            #[cfg(any(test, feature = "vfs_c1e2_test"))]
            FileOperation::UnmountStorage { token } => {
                (api::UNMOUNT_STORAGE, *token, 0, 0, &[][..], None)
            }
            #[cfg(feature = "vfs_c2j3a_candidate")]
            FileOperation::SettleShutdown => (api::SETTLE_SHUTDOWN, 0, 0, 0, &[][..], None),
            FileOperation::Open { anchor, path, access, mode } => {
                let receipt = receipt.ok_or(Error::NotReady)?;
                if access & api::OPEN_SHARED_TABLE != 0 {
                    return Err(Error::Identity);
                }
                let shared = cfg!(feature = "vfs_c2e_candidate")
                    && sched.shared_process_index(idx) != idx
                    && access & (api::OPEN_PRIVATE | api::OPEN_EXECUTABLE | api::OPEN_TRUSTED_KV) == 0;
                (
                    api::OPEN,
                    *anchor,
                    *access | if shared { api::OPEN_SHARED_TABLE } else { 0 },
                    *mode,
                    path.as_bytes(),
                    Some((
                        receipt.scope().namespace_id,
                        receipt.scope().namespace_generation,
                        receipt.request_id(),
                        receipt.generation(),
                    )),
                )
            }
            FileOperation::PublishPrivate { token, paths, replace } => {
                (api::PUBLISH_PRIVATE, *token, u64::from(*replace), 0, paths.as_bytes(), None)
            }
            #[cfg(feature = "vfs_c2j3a_candidate")]
            FileOperation::RetireRuntime { token, generation } => {
                (api::RETIRE_RUNTIME, *token, *generation, 0, &[][..], None)
            }
            #[cfg(feature = "vfs_c2j3a_candidate")]
            FileOperation::PublishRuntime { token, artifact } => {
                (api::PUBLISH_RUNTIME, *token, *artifact, 0, &[][..], None)
            }
            FileOperation::Read { token, length } => {
                (api::READ, *token, 0, *length as u64, &[][..], None)
            }
            FileOperation::AcquireBacking { token, offset, length } => {
                (api::ACQUIRE_BACKING, *token, *offset, *length, &[][..], None)
            }
            #[cfg(feature = "vfs_c2e_candidate")]
            FileOperation::ReadDirectoryFd { token, length } => {
                (api::READ_DIRECTORY_FD, *token, 0, *length as u64, &[][..], None)
            }
            #[cfg(any(test, feature = "vfs_c2e_candidate", all(debug_assertions, any(feature = "vfs_d1b_test", feature = "vfs_service_private_mmap"))))]
            FileOperation::Pread { token, offset, length } => {
                (api::PREAD, *token, *offset, *length as u64, &[][..], None)
            }
            FileOperation::Write { token, append, payload }
            | FileOperation::Writev { token, append, payload, .. } => (
                api::WRITE, *token, if *append { api::WRITE_APPEND } else { 0 }, 0, *payload, None
            ),
            FileOperation::Seek {
                token,
                whence,
                offset,
            } => (api::SEEK, *token, *whence, *offset as u64, &[][..], None),
            #[cfg(feature = "vfs_c2e_candidate")]
            FileOperation::ResolvePath { path, directory, access_mode } => {
                let receipt = receipt.ok_or(Error::NotReady)?;
                (api::RESOLVE_PATH, 0, u64::from(*directory), u64::from(*access_mode), path.as_bytes(),
                    Some((receipt.scope().namespace_id, receipt.scope().namespace_generation,
                        receipt.request_id(), receipt.generation())))
            }
            #[cfg(feature = "vfs_c2e_candidate")]
            FileOperation::ReadDirectory { path, offset, count } => {
                let receipt = receipt.ok_or(Error::NotReady)?;
                (api::READ_DIRECTORY, 0, *offset as u64, *count as u64, path.as_bytes(),
                    Some((receipt.scope().namespace_id, receipt.scope().namespace_generation,
                        receipt.request_id(), receipt.generation())))
            }
            #[cfg(feature = "vfs_c2e_candidate")]
            FileOperation::StatAt { token, path } => {
                let receipt = receipt.ok_or(Error::NotReady)?;
                (api::STAT_AT, *token, 0, 0, path.as_bytes(),
                    Some((receipt.scope().namespace_id, receipt.scope().namespace_generation,
                        receipt.request_id(), receipt.generation())))
            }
            FileOperation::Stat { token } => (api::STAT, *token, 0, 0, &[][..], None),
            FileOperation::Truncate { token } => (api::TRUNCATE, *token, 0, 0, &[][..], None),
            FileOperation::Sync { token } => (api::SYNC, *token, 0, 0, &[][..], None),
            FileOperation::Close { token } => (api::CLOSE, *token, 0, 0, &[][..], None),
            FileOperation::Dup { token } => (api::DUP, *token, 0, 0, &[][..], None),
        };
        let (namespace_id, namespace_generation, receipt_id, receipt_generation) =
            receipt_words.unwrap_or((0, 0, 0, 0));
        // Credentials are carried only by OPEN: it admits the description and
        // must prove the caller. Every later op is authorized by the exact
        // authenticated caller against an already-open token, and the codec
        // rejects credential words on those operations.
        let (uid, gid) = match &operation {
            FileOperation::ObserveMount { .. } => (identity.uid, identity.gid),
            #[cfg(any(feature = "vfs_c1e2_test", feature = "vfs_c2d_candidate", feature = "vfs_c2e_candidate"))]
            FileOperation::MutateNamespace { .. } => (identity.uid, identity.gid),
            FileOperation::Open { .. } => (identity.uid, identity.gid),
            FileOperation::PublishPrivate { .. } => (identity.uid, identity.gid),
            #[cfg(feature = "vfs_c2e_candidate")]
            FileOperation::StatAt { .. } | FileOperation::ReadDirectory { .. } | FileOperation::ResolvePath { .. } => (identity.uid, identity.gid),
            #[cfg(feature = "vfs_c1e2_test")]
            FileOperation::InventoryStorage { .. } | FileOperation::AccessStatus { .. } => (identity.uid, identity.gid),
            _ => (0, 0),
        };
        let directory_generation = if op == api::OPEN || api::retained_path(op) {
            self.namespaces.lookup(identity)
                .map_or(0, |binding| binding.shared_directory_generation())
        } else {
            0
        };
        let request = api::Request {
            registration: identity.registration,
            caller: identity.caller,
            request_id,
            op,
            token,
            arg0,
            arg1,
            length: payload.len(),
            namespace_id,
            namespace_generation,
            receipt_id,
            receipt_generation,
            directory_generation,
            uid,
            gid,
            payload,
        };
        let bytes = request.encode().map_err(|_| Error::Protocol)?;
        let mut buffer = alloc::vec::Vec::new();
        buffer
            .try_reserve_exact(api::FRAME_BYTES)
            .map_err(|_| Error::Capacity)?;
        buffer.extend_from_slice(&bytes);
        let observation = if api::retained_path(op) {
            let mut path = alloc::vec::Vec::new();
            path.try_reserve_exact(payload.len()).map_err(|_| Error::Capacity)?;
            path.extend_from_slice(payload);
            let second = if matches!(op, api::READ_DIRECTORY | api::RESOLVE_PATH) { arg1 } else { 0 };
            Some((receipt.ok_or(Error::NotReady)?, path, [arg0, second]))
        } else {
            None
        };
        self.file_publications[slot] = Some(Publication {
            id: request_id,
            identity,
            op,
            replied: false,
            failed: false,
            woken: false,
            started_tick: sched.global_tick,
            token: operation.token(),
            writev_fd: match operation { FileOperation::Writev { fd, .. } => Some(fd), _ => None },
            compensation: false,
            executable: op == api::OPEN && arg0 & api::OPEN_EXECUTABLE != 0,
            private: operation.private(),
            buffer,
            observation,
            dispatched: false,
            cleanup: (op == api::ACQUIRE_BACKING).then_some(Cleanup::Reserved),
            frames: None,
            detached: false,
            waiter: Some(idx),
            install_in_flight: false,
            orphaned: false,
        });
        // Completion and teardown cannot observe a published request with an
        // unparked caller: publication and the parking transition are atomic
        // under the scheduler lock, exactly as the stat and chdir channels.
        sched.processes[idx].state = ProcessState::BlockedOnIpc;
        Ok(())
    }

    /// Publish a fire-and-forget close for a descriptor whose final kernel
    /// reference was just dropped. The caller has already consumed the fd and
    /// must not park: re-executing `close(2)` would find the fd gone. The
    /// service still owns the exact token and performs the teardown; no caller
    /// takes the terminal result, so the slot is released on reply or timeout.
    pub(super) fn publish_file_close(
        &mut self,
        registration: Registration,
        caller: Caller,
        token: u64,
        now_tick: u64,
    ) -> Result<(), Error> {
        if self.registry.active() != Some(registration) {
            return Err(Error::NotReady);
        }
        if let Some(reserved) = self.file_publications.iter_mut().flatten().find(|p| {
            p.holds_private_close() && p.identity.registration == registration
                && p.token == token
        }) {
            // The final local reference can be in a shared fd table. Use
            // the exact original service owner already encoded in the frame.
            reserved.replied = false;
            reserved.private = false;
            return Ok(());
        }
        let slot = self
            .file_publications
            .iter()
            .position(Option::is_none)
            .ok_or(Error::Capacity)?;
        let request_id = self.file_ids.allocate().ok_or(Error::Capacity)?;
        let bytes = Self::file_close_frame(registration, caller, token, request_id)?;
        let mut buffer = alloc::vec::Vec::new();
        buffer
            .try_reserve_exact(api::FRAME_BYTES)
            .map_err(|_| Error::Capacity)?;
        buffer.extend_from_slice(&bytes);
        self.file_publications[slot] = Some(Publication {
            id: request_id,
            identity: AdmissionIdentity {
                caller,
                uid: 0,
                gid: 0,
                groups: [],
                registration,
            },
            op: api::CLOSE,
            writev_fd: None,
            observation: None,
            dispatched: false,
            cleanup: None,
            frames: None,
            detached: false,
            waiter: None,
            install_in_flight: false,
            orphaned: false,
            replied: false,
            failed: false,
            woken: true,
            started_tick: now_tick,
            token,
            compensation: false,
            executable: false,
            private: false,
            buffer,
        });
        Ok(())
    }

    fn file_close_frame(
        registration: Registration,
        caller: Caller,
        token: u64,
        request_id: u64,
    ) -> Result<[u8; api::FRAME_BYTES], Error> {
        api::Request {
            registration,
            caller,
            request_id,
            op: api::CLOSE,
            token,
            arg0: 0,
            arg1: 0,
            length: 0,
            namespace_id: 0,
            namespace_generation: 0,
            receipt_id: 0,
            receipt_generation: 0,
            directory_generation: 0,
            uid: 0,
            gid: 0,
            payload: &[],
        }
        .encode()
        .map_err(|_| Error::Protocol)
    }

    /// Wake readiness and NEXT must select the same work. In-flight
    /// mutations cannot be pulled again until explicitly made retryable.
    pub(super) fn pullable_file(&self, registration: Registration) -> Option<usize> {
        // Match the single synchronous service dispatcher. Even a nested
        // pull cannot overtake the current operation or replay its frame.
        if self.file_publications.iter().flatten().any(|p| {
            p.identity.registration == registration && p.mutation_pending()
        }) {
            return None;
        }
        self.file_publications
            .iter()
            .enumerate()
            .filter_map(|(slot, publication)| Some((slot, publication.as_ref()?)))
            .filter(|(_, publication)| {
                if publication.identity.registration != registration {
                    return false;
                }
                if let Some(cleanup) = publication.cleanup {
                    return publication.mapping_settled() || cleanup == Cleanup::ReleasePending
                        || cleanup == Cleanup::Reserved && !publication.replied
                            && self.registry.active() == Some(registration);
                }
                if publication.replied || publication.dispatched {
                    return false;
                }
                #[cfg(feature = "vfs_c2j3a_candidate")]
                if publication.op == api::SETTLE_SHUTDOWN {
                    return self
                        .file_publications
                        .iter()
                        .flatten()
                        .all(|pending| pending.id == publication.id)
                        && crate::process::fd_table::FdTable::service_description_counts() == (0, 0);
                }
                true
            })
            .min_by_key(|(_, publication)| publication.id)
            .map(|(slot, _)| slot)
    }

    #[cfg(test)]
    pub(super) fn next_file(
        &mut self,
        registration: Registration,
        output: &mut [u8; api::FRAME_BYTES],
    ) -> Result<Option<u64>, Error> {
        self.next_file_at(registration, output, 0)
    }

    pub(super) fn next_file_at(
        &mut self,
        registration: Registration,
        output: &mut [u8; api::FRAME_BYTES],
        now_tick: u64,
    ) -> Result<Option<u64>, Error> {
        if !self
            .remote
            .iter()
            .flatten()
            .any(|remote| remote.registration == registration)
        {
            return Err(Error::Identity);
        }
        let Some(slot) = self.pullable_file(registration) else {
            return Ok(None);
        };
        let publication = self.file_publications[slot].as_mut().unwrap();
        if publication.mapping_settled() {
            publication.release_backing();
        }
        if publication.buffer.len() != api::FRAME_BYTES {
            return Err(Error::Protocol);
        }
        output.copy_from_slice(&publication.buffer);
        match publication.cleanup {
            Some(Cleanup::Reserved) => publication.cleanup = Some(Cleanup::Dispatched),
            Some(Cleanup::ReleasePending) => {
                publication.cleanup = Some(Cleanup::AwaitingAcknowledgement);
                publication.started_tick = now_tick;
                publication.dispatched = true;
            }
            _ => {}
        }
        if publication.cleanup.is_none() {
            publication.dispatched = publication.single_delivery();
        }
        let id = publication.id;
        #[cfg(feature = "vfs_c1e10_test")]
        if publication.op == api::PUBLISH_STORAGE {
            crate::serial_println!("[VFS-C1E10] pulled publication {}", id);
        }
        #[cfg(feature = "vfs_c1e2_test")]
        if api::mount_mutation(publication.op) || publication.op == api::SETTLE_SHUTDOWN {
            for pending in self.file_publications.iter_mut().flatten() {
                if pending.identity.registration == registration
                    && pending.replied && api::mount_observation(pending.op)
                {
                    pending.failed = true;
                }
            }
        }
        Ok(Some(id))
    }

    fn detach_backing(slot: &mut Option<Publication>) {
        let publication = slot.as_mut().unwrap();
        publication.detached = true;
        match publication.cleanup {
            None | Some(Cleanup::Reserved) => *slot = None,
            Some(Cleanup::Acquired) => publication.release_backing(),
            _ => {}
        }
    }

    // OPEN validates its provisional handle without pulling another request.
    pub(super) fn validate_open(
        &self,
        registration: Registration,
        bytes: &[u8; api::FRAME_BYTES],
        sched: &Scheduler,
    ) -> bool {
        self.registry.active() == Some(registration)
            && self.file_publications.iter().flatten().any(|p| {
                p.identity.registration == registration && p.op == api::OPEN
                    && p.mutation_pending() && !p.detached && p.buffer == bytes
                    && (!p.private || private_caller_live(p.identity, sched))
            })
    }
    pub(super) fn backing_copy_failed(&mut self, bytes: &[u8; api::FRAME_BYTES]) {
        let Ok(request) = api::Request::decode(bytes) else { return };
        let Some(slot) = self.file_publications.iter_mut().find(|slot| {
            slot.as_ref().is_some_and(|publication| {
                publication.id == request.request_id
                    && publication.identity.registration == request.registration
                    && publication.identity.caller == request.caller
            })
        }) else { return };
        let publication = slot.as_mut().unwrap();
        match (request.op, publication.cleanup) {
            (_, None) if publication.mutation_pending() && publication.buffer == bytes => {
                // NEXT failed before the service could execute. Do not retry.
                if publication.detached {
                    *slot = None;
                } else {
                    publication.failed = true;
                    publication.replied = true;
                }
            }
            (api::ACQUIRE_BACKING, Some(Cleanup::Dispatched)) => {
                if publication.detached {
                    *slot = None;
                } else if publication.failed {
                    publication.cleanup = None;
                } else {
                    publication.cleanup = Some(Cleanup::Reserved);
                }
            }
            (api::RELEASE_BACKING, Some(Cleanup::AwaitingAcknowledgement)) => {
                publication.cleanup = Some(Cleanup::ReleasePending);
            }
            _ => {}
        }
        self.collect_remote();
    }

    pub(super) fn cancel_backing(
        &mut self,
        registration: Registration,
        caller: Caller,
        request_id: u64,
    ) -> Result<(), Error> {
        let slot = self.file_publications.iter_mut().find(|slot| {
            slot.as_ref().is_some_and(|publication| {
                publication.id == request_id
                    && publication.identity.registration == registration
                    && publication.identity.caller == caller
                    && publication.op == api::ACQUIRE_BACKING
            })
        }).ok_or(Error::Identity)?;
        Self::detach_backing(slot);
        Ok(())
    }

    fn take_backing(&mut self, slot: usize) -> Option<FileCompletion> {
        let publication = self.file_publications[slot].as_mut()?;
        let (errno, result0) = if publication.failed {
            (5, 0)
        } else {
            let reply = api::Reply::decode(&publication.buffer).ok()?;
            (reply.errno, reply.result0)
        };
        let completion = FileCompletion {
            op: api::ACQUIRE_BACKING,
            errno,
            result0,
            result1: 0,
            registration_epoch: publication.identity.registration.epoch,
            payload: alloc::vec::Vec::new(),
        };
        publication.detached = true;
        match publication.cleanup {
            None => self.file_publications[slot] = None,
            _ => {}
        }
        Some(completion)
    }

    fn reply_backing(
        &mut self,
        reply: api::Reply<'_>,
        bytes: &[u8; api::FRAME_BYTES],
        sched: &mut Scheduler,
    ) -> Result<(), Error> {
        let slot = self.file_publications.iter_mut().find(|slot| {
            slot.as_ref().is_some_and(|publication| {
                publication.id == reply.request_id
                    && publication.identity.registration == reply.registration
                    && publication.identity.caller == reply.caller
                    && publication.op == api::ACQUIRE_BACKING
            })
        }).ok_or(Error::Identity)?;
        let publication = slot.as_mut().unwrap();
        match publication.cleanup {
            Some(Cleanup::Dispatched) if reply.op == api::ACQUIRE_BACKING => {
                if !publication.detached
                    && sched.global_tick.wrapping_sub(publication.started_tick) >= TIMEOUT_TICKS
                {
                    publication.fail_backing();
                }
                publication.cleanup = (reply.errno == 0).then_some(Cleanup::Acquired);
                if reply.errno == 0 && !publication.detached && !publication.failed {
                    publication.frames = api::Request::decode(&publication.buffer).ok()
                        .filter(|_| self.registry.active() == Some(reply.registration))
                        .and_then(|request| super::physical::Frames::acquire(sched, &request, &reply));
                    if publication.frames.is_none() {
                        publication.fail_backing();
                    }
                }
                if reply.errno == 0 && (publication.detached || publication.failed) {
                    publication.release_backing();
                } else if publication.detached {
                    *slot = None;
                } else if !publication.failed {
                    publication.buffer.copy_from_slice(bytes);
                    publication.replied = true;
                }
            }
            Some(Cleanup::AwaitingAcknowledgement | Cleanup::ReleasePending)
                if reply.op == api::RELEASE_BACKING && publication.dispatched =>
            {
                if reply.errno != 0 {
                    publication.cleanup = Some(Cleanup::ReleasePending);
                    return Err(Error::Protocol);
                }
                if publication.detached {
                    *slot = None;
                } else {
                    publication.cleanup = None;
                }
            }
            _ => return Err(Error::Identity),
        }
        self.collect_remote();
        self.wake_file_callers(sched);
        Ok(())
    }

    #[cfg(not(test))]
    pub(super) fn map_backing(&mut self, identity: AdmissionIdentity, sched: &mut Scheduler, id: u64, qualify_rollback: bool) -> Option<u64> {
        self.transfer_to_vm(identity, id, |frames|
            frames.install(&mut sched.current_shared_process_mut().address_space, id, qualify_rollback))
    }

    fn transfer_to_vm(&mut self, identity: AdmissionIdentity, id: u64,
        install: impl FnOnce(&mut super::physical::Frames) -> Option<u64>) -> Option<u64> {
        let publication = self.file_publications.iter_mut().flatten().find(|publication|
            publication.id == id && publication.identity.caller == identity.caller
                && publication.identity.registration == identity.registration && publication.detached
                && !publication.failed && publication.cleanup == Some(Cleanup::Acquired))?;
        let base = install(publication.frames.as_mut()?)?;
        publication.cleanup = Some(Cleanup::Mapped);
        Some(base)
    }

    pub(super) fn release_backing(
        &mut self,
        registration: Registration,
        caller: Caller,
        request_id: u64,
    ) -> Result<(), Error> {
        let publication = self.file_publications.iter_mut().flatten().find(|publication| {
            publication.id == request_id
                && publication.identity.registration == registration
                && publication.identity.caller == caller
                && publication.detached
                && publication.cleanup == Some(Cleanup::Acquired)
        }).ok_or(Error::Identity)?;
        publication.release_backing();
        Ok(())
    }

    #[cfg(any(feature = "vfs_c1e2_test", feature = "vfs_c2d_candidate", feature = "vfs_c2e_candidate"))]
    pub(super) fn revalidate_storage_files(&mut self, sched: &mut Scheduler) {
        for slot in 0..self.file_publications.len() {
            let invalid = self.file_publications[slot].as_ref().is_some_and(|publication| {
                !publication.replied && !publication.mutation_pending() && (
                    ((api::namespace_mutation(publication.op) || matches!(publication.op, api::STAT_AT | api::READ_DIRECTORY | api::RESOLVE_PATH))
                        && !self.namespace_mutation_live(publication, sched))
                    || (publication.private && publication.op != api::CLOSE
                        && !private_caller_live(publication.identity, sched))
                )
            });
            if invalid {
                let publication = self.file_publications[slot].as_mut().unwrap();
                publication.replied = true;
                publication.failed = true;
            }
        }
        #[cfg(feature = "vfs_c1e2_test")]
        for publication in self.file_publications.iter_mut().flatten() {
            if !publication.replied
                && !publication.mutation_pending()
                && (matches!(publication.op, api::INVENTORY_STORAGE | api::ACCESS_STATUS) || api::mount_mutation(publication.op))
                && !storage_view_live(sched, publication.identity, publication.op)
            {
                publication.replied = true;
                publication.failed = true;
            }
        }
        self.wake_file_callers(sched);
    }

    #[cfg(any(feature = "vfs_c1e2_test", feature = "vfs_c2d_candidate", feature = "vfs_c2e_candidate"))]
    fn namespace_mutation_live(&self, publication: &Publication, sched: &Scheduler) -> bool {
        let identity = publication.identity;
        self.registry.active() == Some(identity.registration)
            && publication.observation.as_ref().is_some_and(|(receipt, _, _)| {
                self.caller_receipt(identity) == Some(*receipt)
            })
            && sched.processes.iter().any(|process| {
                !process.is_exiting() && process_identity(process) == identity.caller
                    && process.uid == identity.uid && process.gid == identity.gid
            })
    }

    pub(super) fn reply_file(
        &mut self,
        registration: Registration,
        bytes: &[u8; api::FRAME_BYTES],
        sched: &mut Scheduler,
    ) -> Result<(), Error> {
        let reply = api::Reply::decode(bytes).map_err(|_| Error::Protocol)?;
        #[cfg(feature = "vfs_c1e10_test")]
        if reply.op == api::PUBLISH_STORAGE {
            crate::serial_println!("[VFS-C1E10] publication reply {} errno={}", reply.request_id, reply.errno);
        }
        if reply.registration != registration {
            return Err(Error::Identity);
        }
        if matches!(reply.op, api::ACQUIRE_BACKING | api::RELEASE_BACKING) {
            return self.reply_backing(reply, bytes, sched);
        }
        let slot = self
            .file_publications
            .iter()
            .position(|p| {
                p.as_ref().is_some_and(|p| {
                    p.identity.registration == registration
                        && p.identity.caller == reply.caller
                        && p.id == reply.request_id
                        && p.op == reply.op
                        && !p.replied
                        && (!p.single_delivery() || p.dispatched)
                })
            })
            .ok_or(Error::Identity)?;
        #[cfg(feature = "vfs_c2j3a_native_io_test")]
        if reply.op == api::SYNC {
            crate::serial_println!(
                "[VFS-C2K2B1] authenticated service sync reply request={} epoch={} errno={}",
                reply.request_id, registration.epoch, reply.errno
            );
        }
        #[cfg(any(feature = "vfs_c1e2_test", feature = "vfs_c2d_candidate", feature = "vfs_c2e_candidate"))]
        if (api::namespace_mutation(reply.op) || matches!(reply.op, api::STAT_AT | api::READ_DIRECTORY | api::RESOLVE_PATH))
            && !self.file_publications[slot].as_ref().unwrap().detached
            && !self.namespace_mutation_live(self.file_publications[slot].as_ref().unwrap(), sched)
        {
            // The service has finished. Revoked authority cannot receive
            // this result, but the operation must no longer block teardown.
            let publication = self.file_publications[slot].as_mut().unwrap();
            publication.failed = true;
            publication.replied = true;
            self.wake_file_callers(sched);
            return Err(Error::Identity);
        }
        let publication = self.file_publications[slot].as_ref().unwrap();
        #[cfg(feature = "vfs_c2j3a_candidate")]
        let bootstrap_expired = matches!(publication.op, api::PUBLISH_RUNTIME | api::RETIRE_RUNTIME)
            && (!sched.processes.iter().any(|process| !process.is_exiting()
                && process.uid == 0 && process_identity(process) == publication.identity.caller
                && sched.supervision.is_bootstrap(Scheduler::supervision_identity(process)))
                || self.registry.active() != Some(registration)
                || sched.global_tick.wrapping_sub(publication.started_tick) >= TIMEOUT_TICKS);
        #[cfg(not(feature = "vfs_c2j3a_candidate"))]
        let bootstrap_expired = matches!(publication.op, api::PUBLISH_RUNTIME | api::RETIRE_RUNTIME);
        if bootstrap_expired || publication.private && !publication.detached && publication.op != api::CLOSE
            && (self.registry.active() != Some(registration)
                || !private_caller_live(publication.identity, sched)
                || !publication.mutation_pending()
                    && sched.global_tick.wrapping_sub(publication.started_tick) >= TIMEOUT_TICKS)
        {
            let publication = self.file_publications[slot].as_mut().unwrap();
            publication.failed = true;
            publication.replied = true;
            self.wake_file_callers(sched);
            return Err(Error::Identity);
        }
        #[cfg(feature = "vfs_c1e2_test")]
        if !publication.detached
            && (matches!(reply.op, api::INVENTORY_STORAGE | api::ACCESS_STATUS) || api::mount_mutation(reply.op))
            && !storage_view_live(
                sched, self.file_publications[slot].as_ref().unwrap().identity, reply.op,
            )
        {
            // The service has finished. Revoked authority cannot receive
            // this result, but the operation must no longer block teardown.
            let publication = self.file_publications[slot].as_mut().unwrap();
            publication.failed = true;
            publication.replied = true;
            self.wake_file_callers(sched);
            return Err(Error::Identity);
        }
        #[cfg(feature = "vfs_c1e1_test")]
        if reply.op == api::PREPARE_STORAGE {
            let publication = self.file_publications[slot].as_ref().unwrap();
            if !storage_caller_live(sched, reply.caller, reply.op)
                || self.registry.active() != Some(registration)
                || !crate::vfs_n1j_test::storage_reply(
                    registration, reply.caller, reply.request_id, publication.token,
                    reply.result0, reply.errno, false,
                )
            {
                return Err(Error::Identity);
            }
        }
        #[cfg(feature = "vfs_c1e2_test")]
        if reply.op == api::PUBLISH_STORAGE {
            let publication = self.file_publications[slot].as_ref().unwrap();
            if !storage_caller_live(sched, reply.caller, reply.op)
                || self.registry.active() != Some(registration)
                || (matches!(reply.errno, 0 | 95) && !crate::vfs_n1j_test::validate_storage_publication(
                    registration, reply.caller, publication.token,
                    (reply.errno == 0).then_some(reply.result1),
                ))
            {
                return Err(Error::Identity);
            }
        }
        #[cfg(all(not(test), debug_assertions, feature = "vfs_d1b_test"))]
        {
            let publication = self.file_publications[slot].as_ref().unwrap();
            if publication.compensation {
                use core::sync::atomic::{AtomicU64, Ordering};
                static REJECTED_ID: AtomicU64 = AtomicU64::new(0);
                if REJECTED_ID.swap(reply.request_id, Ordering::Relaxed) != reply.request_id {
                    crate::serial_println!(
                        "[VFS-D1B] compensation acknowledgement withheld id={} token={} epoch={} charge=1",
                        reply.request_id, publication.token, registration.epoch,
                    );
                    return Err(Error::Protocol);
                }
                crate::serial_println!(
                    "[VFS-D1B] compensation retry id={} token={} epoch={} errno={}",
                    reply.request_id, publication.token, registration.epoch, reply.errno,
                );
            }
        }
        if self.file_publications[slot].as_ref().unwrap().compensation
            && !matches!(reply.errno, 0 | 9)
        {
            return Err(Error::Protocol);
        }
        {
            let publication = self.file_publications[slot].as_mut().unwrap();
            publication.buffer.copy_from_slice(bytes);
            publication.replied = true;
        }
        let caller = self.file_publications[slot]
            .as_ref()
            .unwrap()
            .identity
            .caller;
        let kernel_origin = self.file_publications[slot]
            .as_ref()
            .is_some_and(|publication| matches!(publication.op, api::TRANSFER | api::CLOSE));
        #[cfg(feature = "vfs_c2j3a_native_io_test")]
        if reply.op == api::CLOSE {
            if reply.errno == 0 && sched.processes.iter().any(|process| {
                process_identity(process) == reply.caller
                    && matches!(process.name_str(), "cat" | "helios-boot-io")
            }) {
                crate::vfs_n1j_test::record_boot_io_close_ack();
            }
            crate::serial_println!("[BOOT-IO] service close acknowledged pid={} epoch={} errno={}",
                reply.caller.pid, registration.epoch, reply.errno);
        }
        #[cfg(feature = "cpu_accounting_diag")]
        crate::telemetry::vfs_activity::completed(reply.caller.pid, reply.op);
        if self.file_publications[slot].as_ref().unwrap().detached {
            // Exit dropped the continuation, not the operation. Successful
            // OPEN still owes a CLOSE even if exit raced with validation.
            if reply.op == api::OPEN && reply.errno == 0 {
                self.finish_open(slot, |_, _| Err(125))?;
            } else {
                self.file_publications[slot] = None;
            }
        } else if kernel_origin {
            // No caller owns this terminal result; the reply itself discharges
            // the transfer/close obligation and releases the publication slot.
            // A fire-and-forget close names a live caller only to authorize the
            // teardown, so it must not wake anyone: that caller may already be
            // parked on a later operation, and waking it here would resume the
            // wrong continuation before its own reply arrives.
            self.file_publications[slot] = None;
        } else if let Some(idx) = sched
            .processes
            .iter()
            .position(|p| process_identity(p) == caller && !p.is_exiting())
        {
            if sched.processes[idx].pending_call.is_none()
                && !file_reply_conflict(&sched.processes[idx], reply.op)
                && sched.processes[idx].state == ProcessState::BlockedOnIpc
            {
                super::super::wake_terminal(sched, idx);
            }
        }
        Ok(())
    }

    /// Publish one kernel-origin ownership transfer. The old caller is already
    /// retired, so this intentionally does not require a live caller process and
    /// never parks one. The service rekeys the exact token before the
    /// `FileOwnerRetired` barrier is allowed to run.
    pub(super) fn publish_file_transfer(
        &mut self,
        registration: Registration,
        old: Caller,
        new: Caller,
        token: u64,
        now_tick: u64,
    ) -> Result<(), Error> {
        if self.registry.active() != Some(registration) {
            return Err(Error::NotReady);
        }
        if !descriptor_owner_relation(old, new) {
            return Err(Error::Identity);
        }
        let slot = self
            .file_publications
            .iter()
            .position(Option::is_none)
            .ok_or(Error::Capacity)?;
        let request_id = self.file_ids.allocate().ok_or(Error::Capacity)?;
        let payload = api::encode_caller(new);
        let request = api::Request {
            registration,
            caller: old,
            request_id,
            op: api::TRANSFER,
            token,
            arg0: 0,
            arg1: 0,
            length: payload.len(),
            namespace_id: 0,
            namespace_generation: 0,
            receipt_id: 0,
            receipt_generation: 0,
            directory_generation: 0,
            uid: 0,
            gid: 0,
            payload: &payload,
        };
        let bytes = request.encode().map_err(|_| Error::Protocol)?;
        let mut buffer = alloc::vec::Vec::new();
        buffer
            .try_reserve_exact(api::FRAME_BYTES)
            .map_err(|_| Error::Capacity)?;
        buffer.extend_from_slice(&bytes);
        self.file_publications[slot] = Some(Publication {
            id: request_id,
            identity: AdmissionIdentity {
                caller: old,
                uid: 0,
                gid: 0,
                groups: [],
                registration,
            },
            op: api::TRANSFER,
            observation: None,
            writev_fd: None,
            dispatched: false,
            cleanup: None,
            frames: None,
            detached: false,
            waiter: None,
            install_in_flight: false,
            orphaned: false,
            replied: false,
            failed: false,
            woken: false,
            started_tick: now_tick,
            token,
            compensation: false,
            executable: false,
            private: false,
            buffer,
        });
        Ok(())
    }

    pub(super) fn take_file(&mut self, caller: Caller, op: u64) -> Option<FileCompletion> {
        let slot = self.file_publications.iter().position(|p| {
            p.as_ref()
                .is_some_and(|p| p.identity.caller == caller && p.op == op && p.replied && !p.detached)
        })?;
        self.take_file_at(slot, op)
    }

    /// Take the terminal result of one authenticated continuation slot. The
    /// slot was resolved by the caller's own exact publication or by the
    /// address-space relation, and the completion still names the operation's
    /// original accepted identity and token.
    pub(super) fn take_file_at(&mut self, slot: usize, op: u64) -> Option<FileCompletion> {
        let ready = self.file_publications[slot]
            .as_ref()
            .is_some_and(|p| p.op == op && p.replied && !p.detached);
        if !ready {
            return None;
        }
        if op == api::ACQUIRE_BACKING {
            return self.take_backing(slot);
        }
        let publication = self.file_publications[slot].take().unwrap();
        if publication.failed {
            return Some(FileCompletion {
                op,
                errno: 5,
                result0: 0,
                result1: 0,
                registration_epoch: publication.identity.registration.epoch,
                payload: alloc::vec::Vec::new(),
            });
        }
        let reply = api::Reply::decode(&publication.buffer).ok()?;
        Some(FileCompletion {
            op,
            errno: reply.errno,
            result0: reply.result0,
            result1: reply.result1,
            registration_epoch: publication.identity.registration.epoch,
            payload: reply.payload.to_vec(),
        })
    }

    pub(super) fn finish_open(
        &mut self,
        slot: usize,
        install: impl FnOnce(u64, u64) -> Result<u64, u64>,
    ) -> Result<FileCompletion, Error> {
        let publication = self.file_publications[slot].as_mut().unwrap();
        let caller = publication.identity.caller;
        if publication.failed {
            return self.take_file(caller, api::OPEN).ok_or(Error::Protocol);
        }
        let reply = api::Reply::decode(&publication.buffer).map_err(|_| Error::Protocol)?;
        if reply.errno != 0 {
            return self.take_file(caller, api::OPEN).ok_or(Error::Protocol);
        }
        let token = reply.result0;
        let size = reply.result1;
        let registration = publication.identity.registration;
        let result = if !publication.executable && size != 0 {
            Err(5)
        } else {
            install(token, registration.epoch)
        };
        let (errno, result0) = match result {
            Ok(value) if !publication.executable && !publication.private => {
                self.file_publications[slot] = None;
                (0, value)
            }
            result => {
                #[cfg(all(not(test), debug_assertions, feature = "vfs_d1b_test"))]
                if let Err(errno) = result {
                    crate::serial_println!(
                        "[VFS-D1B] failed install pid={} incarnation={} image={} epoch={} id={} token={} errno={}",
                        caller.pid, caller.incarnation, caller.address_space_generation,
                        registration.epoch, publication.id, token, errno,
                    );
                }
                // Reuse the authenticated OPEN slot and frame allocation for
                // CLOSE, including when the rest of the channel is full.
                let bytes = Self::file_close_frame(registration, caller, token, publication.id)
                    .expect("validated OPEN reply supplies a valid close identity");
                publication.buffer.copy_from_slice(&bytes);
                publication.op = api::CLOSE;
                publication.dispatched = false;
                publication.detached = false;
                publication.token = token;
                publication.compensation = true;
                publication.executable &= result.is_ok();
                publication.private &= result.is_ok();
                // A successful install holds the frame until the executable
                // reader settles or the protected fd's last reference closes.
                publication.replied = result.is_ok();
                publication.woken = true;
                match result {
                    Ok(value) => (0, value),
                    Err(errno) => (errno, 0),
                }
            }
        };
        Ok(FileCompletion {
            op: api::OPEN,
            errno,
            result0,
            result1: if errno == 0 { size } else { 0 },
            registration_epoch: registration.epoch,
            payload: alloc::vec::Vec::new(),
        })
    }

    pub(super) fn retire_file_publications(&mut self, expected: Caller) {
        for slot in 0..self.file_publications.len() {
            if let Some(p) = self.file_publications[slot].as_mut() {
                if p.identity.caller == expected && p.waiter.is_none() && !p.replied {
                    p.orphaned = true;
                }
            }
            let Some(publication) = self.file_publications[slot]
                .as_ref()
                .filter(|publication| publication.identity.caller == expected)
            else {
                continue;
            };
            // The exact issuer left. A parked operation keeps running and its
            // original token; a sibling of the same address space may adopt
            // it. Nothing is transferred, rekeyed or republished here.
            if publication.op == api::ACQUIRE_BACKING || publication.cleanup.is_some() {
                Self::detach_backing(&mut self.file_publications[slot]);
                continue;
            }
            if publication.mutation_pending() {
                self.file_publications[slot].as_mut().unwrap().detached = true;
                continue;
            }
            if publication.op == api::CLOSE && !publication.private && !publication.compensation
                && publication.woken && !publication.replied && publication.waiter.is_none()
            {
                // The final kernel reference is already gone, so this queued
                // release is the only path that frees the service row. It
                // names the exact issuer, which the service relates to the
                // row by shared address space, so it must outlive a worker
                // thread that exits right after close(2). Delivery stays
                // single-shot; whole-process exit is still settled by the
                // file-owner retirement barrier and registration retirement.
                continue;
            }
            if publication.holds_private_close() {
                // The authenticated file-owner retirement barrier settles
                // descriptors that the caller did not close explicitly.
                self.file_publications[slot] = None;
                continue;
            }
            if publication.compensation {
                if publication.executable {
                    let publication = self.file_publications[slot].as_mut().unwrap();
                    publication.executable = false;
                    publication.replied = false;
                }
                continue;
            }
            #[cfg(feature = "vfs_c1e1_test")]
            publication.cancel_storage();
            if publication.op == api::OPEN && publication.replied && !publication.failed {
                let _ = self.finish_open(slot, |_, _| Err(125));
            } else {
                self.file_publications[slot] = None;
            }
        }
    }

    pub(super) fn retire_file_registration(&mut self, expected: Registration) {
        for slot in &mut self.file_publications {
            if let Some(publication) = slot
                .as_mut()
                .filter(|p| p.identity.registration == expected)
            {
                if publication.op == api::ACQUIRE_BACKING {
                    if !publication.detached {
                        publication.fail_backing();
                    }
                    if publication.cleanup == Some(Cleanup::Acquired) {
                        publication.release_backing();
                    }
                } else if matches!(publication.op, api::CLOSE | api::TRANSFER) || publication.detached {
                    *slot = None;
                } else if publication.replied && publication.mutation() && publication.op != api::OPEN {
                    // A completed result is immutable. OPEN tokens, however,
                    // cannot be installed against a retired owner.
                    continue;
                } else {
                    publication.failed = true;
                    publication.replied = true;
                    publication.buffer.clear();
                }
            }
        }
    }

    pub(super) fn wake_file_callers(&mut self, sched: &mut Scheduler) {
        for publication in self.file_publications.iter_mut().flatten() {
            if publication.woken || !publication.replied || publication.detached {
                continue;
            }
            // Deliver to the task that actually parked on the accepted
            // operation: the exact issuer, or a sibling that adopted an
            // orphaned operation.
            let waiter = publication.waiter.or_else(|| {
                sched
                    .processes
                    .iter()
                    .position(|p| process_identity(p) == publication.identity.caller && !p.is_exiting())
            });
            let Some(idx) = waiter.filter(|&idx| {
                idx < sched.processes.len() && !sched.processes[idx].is_exiting()
            }) else {
                continue;
            };
            if sched.processes[idx].pending_call.is_some()
                || file_reply_conflict(&sched.processes[idx], publication.op)
            {
                continue;
            }
            if sched.processes[idx].state == ProcessState::BlockedOnIpc {
                super::super::wake_terminal(sched, idx);
            }
            publication.woken = true;
        }
    }
}

fn private_caller_authorized(idx: usize, sched: &Scheduler) -> bool {
    let process = &sched.processes[idx];
    !process.vfs_root_rebased
        && !sched.processes[sched.shared_process_index(idx)].vfs_root_rebased
        && process.service_lookup_restrictions.is_some_and(|mask| {
            mask & sunlight_ipc::ServiceCapability::HostKeyAdmin.bit() != 0
        })
}

fn private_caller_live(identity: AdmissionIdentity, sched: &Scheduler) -> bool {
    sched.processes.iter().enumerate().any(|(idx, process)| {
        !process.is_exiting() && process_identity(process) == identity.caller
            && process.uid == identity.uid && process.gid == identity.gid
            && private_caller_authorized(idx, sched)
    })
}

/// Kernel-origin entry only. The caller must yield through the scheduler and
/// retain its exact operation until terminal delivery or cleanup.
fn file_reply_conflict(process: &crate::process::Process, op: u64) -> bool {
    if process.ipc_reply_target.is_none() {
        return false;
    }
    #[cfg(feature = "vfs_c2k2b2_candidate")]
    if process.trusted_kv_service {
        return false;
    }
    if process.trusted_auth_broker && matches!(op, api::OPEN | api::READ | api::CLOSE) {
        return false;
    }
    true
}

/// A descriptor may move only within one process lifetime (exec changes the
/// VM generation but not PID/incarnation) or within one address space (threads
/// and fork-like sharing keep the generation). It never relates to an
/// unrelated process, and the exact old/new identities must differ. This is
/// the kernel's copy of the VFS service's transfer rule: the service still
/// rechecks it, so the kernel only admission-gates and never substitutes the
/// table owner for the authenticated issuer.
pub(super) fn descriptor_owner_relation(old: Caller, new: Caller) -> bool {
    old != new
        && (old.pid == new.pid && old.incarnation == new.incarnation
            || old.address_space_generation == new.address_space_generation)
}

/// Resume from the original authenticated publication. A shared descriptor
/// can have been closed or reused while this thread was parked. When this
/// exact issuer has no continuation, a sibling of the same address space may
/// resume the accepted operation of an issuer who exited after parking it; the
/// token and therefore the operation identity are preserved.
pub(crate) fn descriptor_continuation(caller: Caller, op: u64, writev_fd: Option<i32>) -> Option<(u64, u64)> {
    let runtime = RUNTIME.lock();
    let slot = runtime.continuation_slot(caller, op, writev_fd)?;
    let publication = runtime.file_publications[slot].as_ref()?;
    Some((publication.token, publication.identity.registration.epoch))
}

/// The accepted WRITE or SYNC still parked on `token` from an issuer of this
/// task's shared table, if exactly one such operation exists.
pub(crate) fn parked_operation(
    sched: &Scheduler,
    issuer: Caller,
    token: u64,
) -> Option<Caller> {
    let idx = sched.current_process_index()?;
    if sched.processes[idx].owns_address_space || sched.shared_process_index(idx) == idx {
        return None;
    }
    RUNTIME.lock().parked_owner(issuer, token)
}

pub(crate) fn open_install_in_flight(caller: Caller) -> bool {
    RUNTIME.lock().file_publications.iter().flatten().any(|p| {
        p.identity.caller == caller && p.install_in_flight
    })
}

pub(crate) fn file_call(
    pid: usize,
    operation: FileOperation<'_>,
    descriptor: Option<(Caller, u64)>,
    sched: &mut Scheduler,
    caps: &CapabilityBroker,
    install: impl FnOnce(&mut Scheduler, u64, u64) -> Result<u64, u64>,
) -> Result<FileCall, Error> {
    let routed = sched
        .processes
        .iter()
        .any(|p| p.pid == pid && !p.is_exiting() && p.vfs_file_routed);
    let storage = (cfg!(feature = "vfs_c1e1_test") && operation.op() == api::PREPARE_STORAGE)
        || (cfg!(feature = "vfs_c1e2_test")
            && matches!(operation.op(), api::ABORT_STORAGE | api::PUBLISH_STORAGE
                | api::UNMOUNT_STORAGE | api::ACCESS_STATUS | api::INVENTORY_STORAGE | api::SETTLE_SHUTDOWN));
    let candidate_path = cfg!(feature = "vfs_c2e_candidate")
        && (operation.op() == api::OPEN || api::retained_path(operation.op()) || descriptor.is_some());
    if !routed && !storage && !candidate_path && !operation.private()
        && descriptor.is_none() && !api::mount_observation(operation.op())
    {
        return Err(Error::Identity);
    }
    if sched
        .processes
        .iter()
        .find(|p| p.pid == pid)
        .is_some_and(|p| p.pending_call.is_some() || file_reply_conflict(p, operation.op()))
    {
        return Err(Error::Busy);
    }
    let op = operation.op();
    let idx = sched
        .processes
        .iter()
        .position(|p| p.pid == pid && !p.is_exiting())
        .ok_or(Error::Identity)?;
    let caller = process_identity(&sched.processes[idx]);
    if operation.private() && !private_caller_authorized(idx, sched) {
        return Err(Error::Identity);
    }
    #[cfg(feature = "vfs_c1e1_test")]
    if storage && !matches!(op, api::ACCESS_STATUS | api::INVENTORY_STORAGE | api::SETTLE_SHUTDOWN)
        && !storage_caller_live(sched, caller, op)
    {
        return Err(Error::Identity);
    }
    {
        let mut runtime = RUNTIME.lock();
        live_registration(&mut runtime, sched, caps);
        runtime.expire_files(sched.global_tick);
        if let Some((owner, _)) = descriptor {
            if owner != caller {
                return Err(Error::Identity);
            }
        }
        let fd_operation = match operation {
            FileOperation::Writev { fd, .. } => Some(fd),
            _ => None,
        };
        let continuation = runtime.continuation_slot(caller, op, fd_operation);
        if let Some(slot) = continuation {
            let publication = runtime.file_publications[slot].as_ref().unwrap();
            // Authenticate the requester against the accepted operation. The
            // exact issuer resumes it directly; a sibling of the same address
            // space may only resume an orphaned operation, having already
            // proven the descriptor in its own table resolves to this token.
            if publication.identity.caller != caller
                && !(descriptor_owner_relation(publication.identity.caller, caller)
                    && (publication.orphaned || publication.waiter.is_none()))
            {
                return Err(Error::Identity);
            }
            if (descriptor.is_some_and(|(_, epoch)| epoch != publication.identity.registration.epoch)
                || publication.token != operation.token())
                || (op != api::OPEN
                    && !storage
                    && !api::retained_path(op)
                    && descriptor != Some((caller, publication.identity.registration.epoch)))
            {
                return Err(Error::Busy);
            }
            if let Some((path, flags)) = match &operation {
                FileOperation::ObserveMount { path } => Some((path.unwrap_or(""), [0, 0])),
                #[cfg(any(feature = "vfs_c1e2_test", feature = "vfs_c2d_candidate", feature = "vfs_c2e_candidate"))]
                FileOperation::MutateNamespace { paths, flags, .. } => Some((*paths, [*flags, 0])),
                #[cfg(feature = "vfs_c2e_candidate")]
                FileOperation::ReadDirectory { path, offset, count } => {
                    Some((*path, [*offset as u64, *count as u64]))
                }
                #[cfg(feature = "vfs_c2e_candidate")]
                FileOperation::ResolvePath { path, directory, access_mode } => Some((*path, [u64::from(*directory), u64::from(*access_mode)])),
                #[cfg(feature = "vfs_c2e_candidate")]
                FileOperation::StatAt { path, .. } => Some((*path, [0, 0])),
                _ => None,
            } {
                let valid = publication.observation.as_ref().is_some_and(|(receipt, original, original_flags)| {
                    original == path.as_bytes()
                        && *original_flags == flags
                        && runtime.registry.active() == Some(publication.identity.registration)
                        && runtime.caller_receipt(publication.identity) == Some(*receipt)
                        && sched.processes[idx].uid == publication.identity.uid
                        && sched.processes[idx].gid == publication.identity.gid
                });
                if !valid {
                    if publication.mutation_pending() {
                        runtime.file_publications[slot].as_mut().unwrap().detached = true;
                    } else {
                        runtime.file_publications[slot] = None;
                    }
                    return Err(Error::Identity);
                }
            }
            if publication.install_in_flight {
                // The first entry is still installing this token. Wait for
                // its completion rather than publishing or installing again.
                runtime.file_publications[slot].as_mut().unwrap().waiter = Some(idx);
                sched.processes[idx].state = ProcessState::BlockedOnIpc;
                return Ok(FileCall::Pending);
            }
            if op == api::OPEN && publication.replied {
                let authorized = !publication.private || private_caller_live(publication.identity, sched);
                runtime.file_publications[slot].as_mut().unwrap().install_in_flight = true;
                return runtime
                    .finish_open(slot, |token, epoch| {
                        if authorized { install(sched, token, epoch) } else { Err(13) }
                    })
                    .map(FileCall::Complete);
            }
            #[cfg(feature = "vfs_c1e1_test")]
            if op == api::PREPARE_STORAGE && publication.replied && !publication.failed {
                let valid = runtime.registry.active() == Some(publication.identity.registration)
                    && api::Reply::decode(&publication.buffer).is_ok_and(|reply| {
                        crate::vfs_n1j_test::storage_reply(
                            reply.registration, caller, reply.request_id, publication.token,
                            reply.result0, reply.errno, true,
                        )
                    });
                if !valid {
                    publication.cancel_storage();
                    runtime.file_publications[slot].as_mut().unwrap().failed = true;
                }
            }
            if let Some(completion) = runtime.take_file_at(slot, op) {
                return Ok(FileCall::Complete(completion));
            }
            // The accepted operation is now served by this task. Every later
            // wake and completion is delivered here, never to the issuer that
            // has already left.
            let resumed = runtime.file_publications[slot].as_mut().unwrap();
            resumed.waiter = Some(idx);
            resumed.orphaned = false;
            // A wake may reach the owning CPU before it switches away. Park
            // the same request again if its own completion has yet to arrive.
            sched.processes[idx].state = ProcessState::BlockedOnIpc;
            return Ok(FileCall::Pending);
        }
    }
    if matches!(operation, FileOperation::Writev { payload: [], .. } | FileOperation::Write { payload: [], .. }) {
        return Err(Error::Identity);
    }
    #[cfg(feature = "vfs_c2e_candidate")]
    if (op == api::OPEN || api::retained_path(op))
        && !RUNTIME.lock().join_shared_cwd(idx, sched, caps).map_err(|_| Error::Identity)?
    {
        return Ok(FileCall::Pending);
    }
    let identity = capture(pid, sched, caps).map_err(|_| Error::Identity)?;
    #[cfg(feature = "vfs_c1e2_test")]
    if (matches!(op, api::INVENTORY_STORAGE | api::ACCESS_STATUS) || api::mount_mutation(op))
        && !storage_view_live(sched, identity, op)
    {
        return Err(Error::Identity);
    }
    let mut runtime = RUNTIME.lock();
    if (op == api::OPEN || api::retained_path(op))
        && sched.shared_process_index(idx) != idx
        && !sched.processes[idx].vfs_root_metadata
    {
        return Err(Error::Identity);
    }
    if (op == api::OPEN || api::retained_path(op)) && runtime.chdir_busy(idx, sched) {
        return Err(Error::Busy);
    }
    if descriptor.is_some() || (op != api::OPEN && !storage && !api::retained_path(op)) {
        runtime.check_descriptor(identity, descriptor)?;
    }
    let receipt = match &operation {
        FileOperation::ObserveMount { .. } => {
            Some(runtime.caller_receipt(identity).ok_or(Error::NotReady)?)
        }
        #[cfg(any(feature = "vfs_c1e2_test", feature = "vfs_c2d_candidate", feature = "vfs_c2e_candidate"))]
        FileOperation::MutateNamespace { .. } => {
            Some(runtime.caller_receipt(identity).ok_or(Error::NotReady)?)
        }
        #[cfg(feature = "vfs_c2e_candidate")]
        FileOperation::StatAt { .. } | FileOperation::ReadDirectory { .. } | FileOperation::ResolvePath { .. } => {
            Some(runtime.caller_receipt(identity).ok_or(Error::NotReady)?)
        }
        FileOperation::Open { .. } => {
            Some(runtime.caller_receipt(identity).ok_or(Error::NotReady)?)
        }
        _ => None,
    };
    if (op == api::OPEN || op == api::STAT_AT || api::namespace_mutation(op))
        && operation.token() != 0 && descriptor.is_none()
    {
        return Err(Error::Identity);
    }
    runtime.publish_file(identity, operation, receipt, sched)?;
    #[cfg(not(test))]
    if option_env!("SUNLIGHT_QT27_CASE") == Some("faults") && op == api::ACQUIRE_BACKING {
        static CANCELLED: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);
        if !CANCELLED.swap(true, core::sync::atomic::Ordering::AcqRel) {
            let slot = runtime.caller_publication(caller).unwrap();
            let id = runtime.file_publications[slot].as_ref().unwrap().id;
            runtime.cancel_backing(identity.registration, caller, id)?;
            assert!(runtime.file_publications[slot].is_none());
            sched.processes[idx].state = ProcessState::Running;
            crate::serial_println!("[QT27] cancelled before dispatch id={id}");
            return Err(Error::NotReady);
        }
    }
    Ok(FileCall::Pending)
}

#[cfg(feature = "vfs_c1e1_test")]
impl Publication {
    fn cancel_storage(&self) {
        if self.op == api::PREPARE_STORAGE {
            crate::vfs_n1j_test::cancel_storage(self.identity.registration, self.identity.caller, self.id);
        }
    }
}

#[cfg(feature = "vfs_c1e1_test")]
fn storage_caller_live(sched: &Scheduler, caller: Caller, op: u64) -> bool {
    sched.processes.iter().any(|process| {
        !process.is_exiting() && process_identity(process) == caller
            && (sunlight_ipc::storage::authorized(process.uid, process.service_lookup_restrictions)
                || bootstrap_storage_op(sched, process, op))
    })
}

#[cfg(feature = "vfs_c1e1_test")]
fn bootstrap_storage_op(sched: &Scheduler, process: &crate::process::Process, op: u64) -> bool {
    cfg!(feature = "vfs_c2j3a_candidate")
        && matches!(op, api::PREPARE_STORAGE | api::PUBLISH_STORAGE | api::ABORT_STORAGE)
        && process.uid == 0
        && sched.supervision.is_bootstrap(Scheduler::supervision_identity(process))
}

#[cfg(feature = "vfs_c1e2_test")]
fn storage_view_live(sched: &Scheduler, identity: AdmissionIdentity, op: u64) -> bool {
    sched.processes.iter().enumerate().any(|(index, process)| {
        !process.is_exiting() && !process.vfs_root_rebased
            && process_identity(process) == identity.caller
            && !sched.processes[sched.shared_process_index(index)].vfs_root_rebased
            && process.uid == identity.uid && process.gid == identity.gid
            && (!api::mount_mutation(op)
                || sunlight_ipc::storage::authorized(process.uid, process.service_lookup_restrictions)
                || bootstrap_storage_op(sched, process, op))
    })
}

#[cfg(feature = "vfs_c1e1_test")]
pub(crate) fn acquire_storage(
    service: Caller,
    epoch: u64,
    request: u64,
    sched: &Scheduler,
    caps: &CapabilityBroker,
) -> Option<u64> {
    let mut runtime = RUNTIME.lock();
    let registration = live_registration(&mut runtime, sched, caps)?;
    if registration.epoch != epoch || registration.owner.pid != service.pid
        || registration.owner.incarnation != service.incarnation
        || registration.owner.address_space_generation != service.address_space_generation
    {
        return None;
    }
    let publication = runtime.file_publications.iter().flatten().find(|p| {
        p.id == request && p.op == api::PREPARE_STORAGE && !p.replied
            && p.identity.registration == registration
            && storage_caller_live(sched, p.identity.caller, p.op)
    })?;
    #[cfg(feature = "vfs_c2i1_candidate")]
    {
        let frame = api::Request::decode(&publication.buffer).ok()?;
        if frame.arg1 != sunlight_ipc::storage::PROTECTED_BOOT_ATTACHMENT {
            let path = core::str::from_utf8(frame.payload).ok()?;
            let uid = (frame.arg1 == sunlight_ipc::storage::PRIVATE_USER_DATA_ATTACHMENT)
                .then_some(frame.arg0 as u32);
            if crate::persistent_boot_mount::user_data_owner(publication.token, path) != Ok(uid) {
                return None;
            }
        }
    }
    #[cfg(feature = "vfs_c2j3a_candidate")]
    let protected_path = {
        let frame = api::Request::decode(&publication.buffer).ok()?;
        if frame.arg1 == sunlight_ipc::storage::PROTECTED_BOOT_ATTACHMENT {
            let process = sched.processes.iter().find(|p| process_identity(p) == publication.identity.caller)?;
            if !bootstrap_storage_op(sched, process, api::PREPARE_STORAGE) {
                return None;
            }
            Some(core::str::from_utf8(frame.payload).ok()?)
        } else {
            None
        }
    };
    crate::vfs_n1j_test::acquire_storage(
        registration, publication.identity.caller, request, publication.token,
        #[cfg(feature = "vfs_c2j3a_candidate")] protected_path,
    ).ok()
}

#[cfg(feature = "vfs_c1e2_test")]
pub(crate) fn retire_storage_fixture_caller(
    request: u64,
    epoch: u64,
    sched: &mut Scheduler,
) -> bool {
    let service = process_identity(sched.current_process());
    let caller = {
        let caps = crate::capability::CAP_BROKER.lock();
        let mut runtime = RUNTIME.lock();
        let Some(registration) = live_registration(&mut runtime, sched, &caps) else {
            return false;
        };
        if registration.epoch != epoch || registration.owner.pid != service.pid
            || registration.owner.incarnation != service.incarnation
            || registration.owner.address_space_generation != service.address_space_generation
        {
            return false;
        }
        runtime.file_publications.iter().flatten().find(|entry| {
            entry.id == request && entry.op == api::PREPARE_STORAGE && !entry.replied
                && !entry.failed && entry.identity.registration == registration
                && entry.identity.caller.pid == sunlight_ipc::storage::FIXTURE_RETIRING_PID
        }).map(|entry| entry.identity.caller)
    };
    let Some(caller) = caller else { return false };
    let pid = caller.pid as usize;
    if !sched.process_index_by_pid(pid).is_some_and(|index| {
        process_identity(&sched.processes[index]) == caller
            && sched.processes[index].state != ProcessState::Running
    }) {
        return false;
    }
    sched.terminate_process_by_pid(pid, 125, "StorageCtl parked fixture")
}

/// Drop the exact cancelled mapping read without touching ordinary Close.
#[cfg(all(not(test), any(feature = "vfs_c2j3a_candidate", all(debug_assertions, feature = "vfs_service_private_mmap"))))]
pub(crate) fn cancel_mapping_read(caller: Caller, epoch: u64, token: u64) {
    RUNTIME.lock().cancel_mapping_read(caller, epoch, token);
}

/// Expire and wake pending file operations at timer or syscall-return points.
pub(crate) fn wake_file_callers(sched: &mut Scheduler, now_tick: u64) {
    let mut runtime = RUNTIME.lock();
    runtime.expire_files(now_tick);
    runtime.wake_file_callers(sched);
}

#[cfg(test)]
#[path = "file_tests.rs"]
pub(in crate::ipc::vfs_registration) mod tests;
