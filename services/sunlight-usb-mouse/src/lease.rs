use sunlight_ipc::usb_storage::{ACQUIRE_EXCLUSIVE, BUSY, DENIED, FLUSH, REQUEST_VFS_READ, WRITE};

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
    attachments: impl Iterator<Item = Attachment>,
) -> Result<(), u64> {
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
}
