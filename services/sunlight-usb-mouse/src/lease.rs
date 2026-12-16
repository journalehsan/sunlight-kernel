use sunlight_ipc::usb_storage::{
    ACQUIRE_EXCLUSIVE, BUSY, DENIED, FLUSH, REQUEST_FLUSH, REQUEST_VFS_READ, REQUEST_WRITE, WRITE,
};

#[derive(Clone, Copy)]
pub struct Attachment {
    pub own: bool,
    pub exclusive: bool,
    pub filesystem: bool,
    pub outstanding: bool,
}

#[derive(Default)]
pub struct Fence {
    reservation: Option<(u64, u64)>,
    retired: bool,
    receipt: Option<(u64, u64)>,
    mutated: bool,
    flushed: bool,
    sealed: bool,
    unclean: bool,
}

impl Fence {
    pub fn reserve(&mut self, grant: u64, lease: u64) -> Result<(), u64> {
        if self.reservation.is_some() || grant == 0 || lease == 0 {
            return Err(DENIED);
        }
        self.reservation = Some((grant, lease));
        self.receipt = None;
        self.mutated = false;
        self.flushed = false;
        self.sealed = false;
        self.retired = false;
        Ok(())
    }

    pub fn retire(&mut self, grant: u64, lease: u64) -> bool {
        if self.reservation != Some((grant, lease)) {
            return false;
        }
        self.retired = true;
        true
    }

    pub fn check_unclean_retirement(&self, key: (u64, u64)) -> Result<(), u64> {
        if self.reservation != Some(key) || self.sealed || self.retired {
            return Err(DENIED);
        }
        Ok(())
    }

    pub fn retire_unclean(&mut self, key: (u64, u64)) -> Result<(), u64> {
        self.check_unclean_retirement(key)?;
        self.retired = true;
        self.unclean = true;
        Ok(())
    }

    pub fn unclean_receipt<T: Eq>(&self, key: (u64, u64), retired: T, caller: T) -> bool {
        self.unclean && self.reservation == Some(key) && retired == caller
    }

    pub fn accepted_mutation(&mut self) {
        if self.reservation.is_some() {
            self.mutated = true;
            self.flushed = false;
        }
    }

    pub fn settled_flush(&mut self, key: (u64, u64)) {
        if self.reservation == Some(key) && !self.retired && !self.sealed {
            self.flushed = true;
        }
    }

    pub fn seal(&mut self, key: (u64, u64)) -> Result<(), u64> {
        if self.reservation != Some(key) || self.retired || self.sealed || !self.flushed {
            return Err(DENIED);
        }
        self.sealed = true;
        Ok(())
    }

    pub fn withdraw<T: Eq>(
        &mut self,
        key: (u64, u64),
        retired_identity: T,
        live_identity: Option<T>,
        settled: bool,
        status_only: bool,
    ) -> Result<bool, u64> {
        self.withdraw_mode(key, retired_identity, live_identity, settled, status_only, false)
    }

    pub fn withdraw_writable<T: Eq>(
        &mut self,
        key: (u64, u64),
        retired_identity: T,
        live_identity: Option<T>,
        settled: bool,
        status_only: bool,
    ) -> Result<bool, u64> {
        self.withdraw_mode(key, retired_identity, live_identity, settled, status_only, true)
    }

    fn withdraw_mode<T: Eq>(
        &mut self,
        key: (u64, u64),
        retired_identity: T,
        live_identity: Option<T>,
        settled: bool,
        status_only: bool,
        writable: bool,
    ) -> Result<bool, u64> {
        if self.unclean || live_identity != Some(retired_identity) || self.sealed != writable {
            return Err(DENIED);
        }
        if self.receipt == Some(key) {
            return Ok(false);
        }
        if status_only || !settled || (!writable && self.mutated) || !self.retired || self.reservation != Some(key) {
            return Err(DENIED);
        }
        // The writable receipt must reach VFS before it authorizes clearance.
        if !writable {
            self.reservation = None;
        }
        self.receipt = Some(key);
        Ok(true)
    }

    pub fn clear_writable<T: Eq>(
        &mut self,
        key: (u64, u64),
        retired_identity: T,
        live_identity: Option<T>,
        settled: bool,
        status_only: bool,
    ) -> Result<bool, u64> {
        if live_identity != Some(retired_identity) || !settled || !self.sealed
            || self.receipt != Some(key)
        {
            return Err(DENIED);
        }
        if self.reservation.is_none() {
            return Ok(false);
        }
        if status_only || self.reservation != Some(key) {
            return Err(DENIED);
        }
        self.reservation = None;
        Ok(true)
    }

    pub fn admit(
        &self,
        operation: u64,
        caller: Option<(u64, u64)>,
        active: bool,
        closed: bool,
        quarantined: bool,
        attachments: impl Iterator<Item = Attachment>,
    ) -> Result<(), u64> {
        if operation == ACQUIRE_EXCLUSIVE && !self.retired {
            admit(operation, active, closed, quarantined, attachments)?;
            return self.check(operation, caller);
        }
        self.check(operation, caller)?;
        let owned = self.reservation.is_some() && self.reservation == caller && !self.retired;
        admit(operation, active, closed, quarantined, attachments.map(|mut slot| {
            if owned && slot.own && slot.exclusive && matches!(operation, WRITE | FLUSH) {
                slot.filesystem = false;
            }
            slot
        }))
    }

    pub fn check(&self, operation: u64, caller: Option<(u64, u64)>) -> Result<(), u64> {
        if self.reservation.is_some() {
            match operation {
                WRITE | FLUSH if self.retired || self.sealed || caller != self.reservation => return Err(DENIED),
                REQUEST_WRITE | REQUEST_FLUSH | REQUEST_VFS_READ | ACQUIRE_EXCLUSIVE => return Err(DENIED),
                _ => (),
            }
        }
        Ok(())
    }
}

pub fn admit(
    operation: u64,
    active: bool,
    closed: bool,
    quarantined: bool,
    attachments: impl Iterator<Item = Attachment>,
) -> Result<(), u64> {
    if quarantined
        && matches!(
            operation,
            WRITE | FLUSH | ACQUIRE_EXCLUSIVE | REQUEST_WRITE | REQUEST_FLUSH | REQUEST_VFS_READ
        )
    {
        return Err(DENIED);
    }
    if closed && matches!(operation, WRITE | FLUSH | ACQUIRE_EXCLUSIVE) {
        return Err(DENIED);
    }
    if operation == ACQUIRE_EXCLUSIVE && active {
        return Err(BUSY);
    }
    for slot in attachments {
        match operation {
            ACQUIRE_EXCLUSIVE if slot.exclusive || slot.filesystem || slot.outstanding => {
                return Err(BUSY)
            }
            REQUEST_VFS_READ if slot.exclusive => return Err(BUSY),
            REQUEST_VFS_READ if slot.outstanding => return Err(BUSY),
            WRITE | FLUSH if slot.filesystem => return Err(DENIED),
            WRITE | FLUSH if slot.exclusive && !slot.own => return Err(DENIED),
            _ => (),
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn disconnected_flushed_attachment_keeps_its_fence_across_replacement() {
        let mut fence = Fence::default();
        let key = (11, 7);
        fence.reserve(11, 7).unwrap();
        fence.accepted_mutation();
        fence.settled_flush(key);
        for stale in [(11, 8), (12, 7)] {
            assert_eq!(fence.retire_unclean(stale), Err(DENIED));
        }
        fence.retire_unclean(key).unwrap();
        assert_eq!(fence.retire_unclean(key), Err(DENIED));
        assert!(fence.unclean_receipt(key, 3, 3));
        assert!(!fence.unclean_receipt(key, 3, 4));
        assert_eq!(fence.withdraw_writable(key, 3, Some(4), true, false), Err(DENIED));
        assert_eq!(fence.reserve(12, 8), Err(DENIED));
        for op in [WRITE, FLUSH, REQUEST_VFS_READ, REQUEST_WRITE, ACQUIRE_EXCLUSIVE] {
            assert_eq!(fence.check(op, Some(key)), Err(DENIED));
        }
    }

    #[test]
    fn clean_reply_is_bound_to_exact_retired_reservation() {
        let mut fence = Fence::default();
        fence.reserve(11, 7).unwrap();
        for op in [WRITE, FLUSH] {
            let current = Attachment { own: true, exclusive: true, filesystem: true, outstanding: false };
            let decide = |quarantined| fence.admit(op, Some((11, 7)), false, false, quarantined, core::iter::once(current));
            assert_eq!(decide(false), Ok(()));
            assert_eq!(decide(true), Err(DENIED));
            assert_eq!(fence.check(op, Some((11, 7))), Ok(()));
            assert_eq!(fence.check(op, Some((12, 7))), Err(DENIED));
            assert_eq!(fence.check(op, Some((11, 8))), Err(DENIED));
        }
        let identity = [3, 50, 25, 56, 3, 1, 91];
        let live = Some(identity);
        assert_eq!(fence.withdraw((11, 7), identity, live, true, false), Err(DENIED));
        assert_eq!(fence.reserve(12, 8), Err(DENIED));
        assert!(fence.retire(11, 7));
        assert!(fence.retire(11, 7));
        assert_eq!(fence.withdraw((11, 7), identity, live, true, true), Err(DENIED));
        for key in [(11, 8), (12, 7)] {
            assert_eq!(fence.withdraw(key, identity, live, true, false), Err(DENIED));
        }
        for index in 0..identity.len() {
            let mut stale = identity;
            stale[index] += 1;
            assert_eq!(fence.withdraw((11, 7), identity, Some(stale), true, false), Err(DENIED));
        }
        assert_eq!(fence.withdraw((11, 7), identity, None, true, false), Err(DENIED));
        assert_eq!(fence.withdraw((11, 7), identity, live, false, false), Err(DENIED));
        assert_eq!(fence.reserve(12, 8), Err(DENIED));
        assert_eq!(fence.withdraw((11, 7), identity, live, true, false), Ok(true));
        assert_eq!(fence.withdraw((11, 7), identity, live, true, true), Ok(false));
        assert_eq!(fence.withdraw((11, 7), identity, live, true, false), Ok(false));
        fence.reserve(12, 8).unwrap();
        assert!(fence.retire(12, 8));
        assert_eq!(fence.withdraw((11, 7), identity, live, true, false), Err(DENIED));
        assert_eq!(fence.check(ACQUIRE_EXCLUSIVE, None), Err(DENIED));
    }

    #[test]
    fn accepted_mutation_permanently_excludes_no_io_completion() {
        let mut fence = Fence::default();
        fence.reserve(11, 7).unwrap();
        fence.accepted_mutation();
        assert!(fence.retire(11, 7));
        for settled in [false, true] {
            assert_eq!(fence.withdraw((11, 7), 3, Some(3), settled, false), Err(DENIED));
            for op in [WRITE, FLUSH, REQUEST_WRITE, REQUEST_FLUSH, ACQUIRE_EXCLUSIVE] {
                assert_eq!(fence.check(op, Some((11, 7))), Err(DENIED));
            }
        }
    }

    #[test]
    fn writable_withdrawal_requires_last_flush_and_seals_admission() {
        let mut fence = Fence::default();
        let key = (11, 7);
        let identity = [3, 50, 25, 56, 3, 1, 91];
        fence.reserve(key.0, key.1).unwrap();
        fence.accepted_mutation();
        assert_eq!(fence.seal(key), Err(DENIED));
        fence.settled_flush(key);
        fence.accepted_mutation();
        assert_eq!(fence.seal(key), Err(DENIED));
        fence.settled_flush(key);
        assert_eq!(fence.seal((11, 8)), Err(DENIED));
        assert_eq!(fence.seal(key), Ok(()));
        for operation in [WRITE, FLUSH, REQUEST_WRITE, REQUEST_FLUSH, ACQUIRE_EXCLUSIVE] {
            assert_eq!(fence.check(operation, Some(key)), Err(DENIED));
        }
        assert!(fence.retire(key.0, key.1));
        assert_eq!(fence.withdraw(key, identity, Some(identity), true, false), Err(DENIED));
        assert_eq!(fence.withdraw_writable(key, identity, Some(identity), false, false), Err(DENIED));
        assert_eq!(fence.withdraw_writable(key, identity, Some(identity), true, true), Err(DENIED));
        assert_eq!(fence.withdraw_writable(key, identity, None, true, false), Err(DENIED));
        assert_eq!(fence.clear_writable(key, identity, Some(identity), true, false), Err(DENIED));
        assert_eq!(fence.withdraw_writable(key, identity, Some(identity), true, false), Ok(true));
        assert_eq!(fence.withdraw_writable(key, identity, Some(identity), true, true), Ok(false));
        assert_eq!(fence.check(WRITE, Some(key)), Err(DENIED));
        assert_eq!(fence.reserve(12, 8), Err(DENIED));
        assert_eq!(fence.clear_writable(key, identity, Some(identity), true, true), Err(DENIED));
        assert_eq!(fence.clear_writable(key, identity, None, true, false), Err(DENIED));
        assert_eq!(fence.clear_writable(key, identity, Some(identity), true, false), Ok(true));
        assert_eq!(fence.clear_writable(key, identity, Some(identity), true, true), Ok(false));
    }

    #[test]
    fn owner_exit_without_revoke_leaves_no_matching_live_slot() {
        let mut fence = Fence::default();
        fence.reserve(9, 2).unwrap();
        for op in [WRITE, FLUSH, REQUEST_WRITE, REQUEST_FLUSH, ACQUIRE_EXCLUSIVE] {
            assert_eq!(fence.check(op, None), Err(DENIED));
            assert_eq!(fence.check(op, Some((10, 2))), Err(DENIED));
        }
        assert!(!fence.retire(10, 2));
        assert_eq!(fence.reserve(10, 2), Err(DENIED));
    }

    #[test]
    fn preexisting_grants_requests_and_withdrawal() {
        let check = |op, active, closed, own, exclusive, filesystem, outstanding| {
            admit(
                op,
                active,
                closed,
                false,
                core::iter::once(Attachment {
                    own,
                    exclusive,
                    filesystem,
                    outstanding,
                }),
            )
        };
        assert_eq!(
            check(ACQUIRE_EXCLUSIVE, false, false, false, false, false, false),
            Ok(())
        );
        for (active, exclusive, filesystem, outstanding) in [
            (true, false, false, false),
            (false, true, false, false),
            (false, false, true, false),
            (false, false, false, true),
        ] {
            assert_eq!(
                check(
                    ACQUIRE_EXCLUSIVE,
                    active,
                    false,
                    false,
                    exclusive,
                    filesystem,
                    outstanding
                ),
                Err(BUSY)
            );
        }
        for op in [WRITE, FLUSH] {
            for own in [false, true] {
                assert_eq!(check(op, false, false, own, false, true, false), Err(DENIED));
            }
            assert_eq!(
                check(op, false, false, false, true, false, false),
                Err(DENIED)
            );
            assert_eq!(check(op, false, false, true, true, false, false), Ok(()));
            assert_eq!(
                check(op, false, true, true, false, false, false),
                Err(DENIED)
            );
        }
        assert_eq!(
            check(ACQUIRE_EXCLUSIVE, false, true, true, false, false, false),
            Err(DENIED)
        );
        assert_eq!(
            check(REQUEST_VFS_READ, false, false, false, true, false, false),
            Err(BUSY)
        );
        assert_eq!(
            check(REQUEST_VFS_READ, false, false, false, false, false, true),
            Err(BUSY)
        );
        assert_eq!(
            check(REQUEST_VFS_READ, false, false, false, false, true, false),
            Ok(())
        );
    }

    #[test]
    fn quarantine_blocks_writable_admission_but_not_reads_or_withdrawal() {
        let check = |op| {
            admit(
                op,
                false,
                false,
                true,
                core::iter::once(Attachment {
                    own: true,
                    exclusive: true,
                    filesystem: true,
                    outstanding: false,
                }),
            )
        };
        for op in [WRITE, FLUSH, ACQUIRE_EXCLUSIVE, REQUEST_WRITE, REQUEST_FLUSH, REQUEST_VFS_READ] {
            assert_eq!(check(op), Err(DENIED), "operation {op}");
        }
        for op in [
            sunlight_ipc::usb_storage::READ,
            sunlight_ipc::usb_storage::LIST,
            sunlight_ipc::usb_storage::INFO,
            sunlight_ipc::usb_storage::CAPABILITIES,
            sunlight_ipc::usb_storage::STATUS,
            sunlight_ipc::usb_storage::CHUNK,
            sunlight_ipc::usb_storage::CANCEL,
            sunlight_ipc::usb_storage::RELEASE,
            sunlight_ipc::usb_storage::RELEASE_EXCLUSIVE,
            sunlight_ipc::usb_storage::REVOKE_GRANT,
        ] {
            assert_eq!(check(op), Ok(()), "operation {op}");
        }
    }
}
