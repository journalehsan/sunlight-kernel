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
