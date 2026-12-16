pub use access::{State, Status};
use core::sync::atomic::{AtomicU64, Ordering};
use sunlight_ipc::vfs_rpc::access;

pub fn query(path: &str, parent: bool) -> Option<Status> {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    let id = NEXT
        .fetch_update(Ordering::Relaxed, Ordering::Relaxed, |n| n.checked_add(1))
        .ok()?;
    observe(path, parent, id, |buf, len| unsafe {
        crate::sys::syscall3(
            sunlight_ipc::SunlightSyscall::StorageCtl as u64,
            sunlight_ipc::storage::ACCESS_STATUS,
            len as u64,
            buf.as_mut_ptr() as u64,
        )
    })
}

fn observe(
    path: &str,
    parent: bool,
    id: u64,
    call: impl FnOnce(&mut [u8], usize) -> u64,
) -> Option<Status> {
    let mut buf = [0; access::MAX];
    let selector = if parent {
        access::PARENT
    } else {
        access::TARGET
    };
    let len = access::encode(&mut buf, id, selector, path.as_bytes())?;
    if call(&mut buf, len) != access::SIZE as u64 {
        return None;
    }
    Status::parse(&buf[..access::SIZE], id)
}

#[test]
fn old_peer_and_replayed_observation_are_unavailable() {
    for rc in [0, 1, u64::MAX] {
        assert!(observe("/mnt", false, 1, |_, _| rc).is_none());
    }
    for id in [1, 2] {
        let status = observe("/mnt/file", true, id, |buf, len| {
            assert_eq!(
                access::decode(&buf[..len]),
                Some((id, access::PARENT, &b"/mnt/file"[..]))
            );
            buf[..access::SIZE]
                .copy_from_slice(&Status::observation(2, 5, State::Restricted).reply(1));
            access::SIZE as u64
        });
        assert_eq!(status.is_some(), id == 1);
    }
}
