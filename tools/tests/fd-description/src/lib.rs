//! Host harness for shared open descriptions. Pipe/eventfd backends are inert;
//! their live behavior is covered by the native pipeline gate.
extern crate alloc;
mod linux_procfs {
    pub enum OpenFile {}
}
mod inet_socket {
    pub fn retain(_: u32) { unreachable!("host fixture has no network sockets") }
    pub fn release(_: u32) { unreachable!("host fixture has no network sockets") }
}
use inet_socket as route_netlink;
mod memory {
    pub mod accounting {
        pub enum PhysicalMemoryClass { SharedMemory }
    }
    pub mod pmm {
        use x86_64::PhysAddr;
        pub enum PhysicalMemoryManager {}
        impl PhysicalMemoryManager {
            pub fn alloc_frame_class(&mut self, _: super::accounting::PhysicalMemoryClass) -> Option<PhysAddr> { match *self {} }
            pub fn free_frame(&mut self, _: PhysAddr) { match *self {} }
        }
    }
    pub mod security {
        pub fn sanitize_user_frame(_: x86_64::PhysAddr, _: x86_64::VirtAddr) -> bool { unreachable!("host fixture has no PMM") }
    }
}
mod pipe {
    pub fn socket_retain(_: u32, _: usize) {}
    pub fn pipe_retain_end(_: u32, _: bool) {}
    pub fn pipe_close_end(_: u32, _: bool) {}
    pub fn socket_close(_: u32, _: usize) {}
    pub fn socket_stream(_: u32, _: usize) -> Option<(u32, u32)> { None }
}
mod eventfd {
    pub fn retain(_: u32) {}
    pub fn release(_: u32) {}
}
#[path = "../../../../kernel/src/process/fd_table.rs"]
mod fd_table;

mod unix_socket {
    pub fn retain(_: u32) {}
    pub fn release(_: u32) {}
}
#[path = "../../../../kernel/src/process/thread_admission.rs"]
mod thread_admission;

#[test]
fn shared_table_close_race_reuse_and_last_participant_cleanup() {
    use fd_table::{service_description, CapRights, FdTable};
    use std::sync::{Arc, Barrier, Mutex};

    let rights = CapRights::new(CapRights::READ);
    let mut table = FdTable::new_boxed();
    let number = table.open_service(119, 7, rights, 0).unwrap();
    let original = table.get(number).unwrap().handle.service_index();
    let table = Arc::new(Mutex::new(table));
    let survivor = table.clone();
    drop(table);
    assert_eq!(service_description(original), Some((119, 7)));
    let barrier = Barrier::new(2);
    let close = || {
        barrier.wait();
        survivor.lock().unwrap().take(number).map(|entry| entry.release_backend)
    };
    std::thread::scope(|scope| {
        let competing = scope.spawn(close);
        let results = [close(), competing.join().unwrap()];
        assert_eq!(results.iter().filter(|result| matches!(result, Ok(true))).count(), 1);
        assert_eq!(results.iter().filter(|result| result.is_err()).count(), 1);
    });
    assert_eq!(service_description(original), None);
    let mut table = survivor.lock().unwrap();
    assert_eq!(table.open_service(120, 7, rights, 0).unwrap(), number);
    let replacement = table.get(number).unwrap().handle.service_index();
    table.dup(number).unwrap();
    assert_eq!(service_description(replacement), Some((120, 7)));
    table.take_all_handles();
    assert_eq!(service_description(replacement), None);
    table.take_all_handles();
}

#[cfg(test)]
mod open_unlink {
    use super::fd_table::{CapRights, FdTable};
    use sunlight_fs::{FsError, RamEntry, Tmpfs, Vfs};

    #[test]
    fn vfs_open_unlink_seek_dup_and_exit_cleanup() {
        let baseline = sunlight_mm::testutil::live_frames();
        static SEED: &[RamEntry] = &[RamEntry::dir("/tmp", 0, 0, 0o41777)];
        let mut vfs: Vfs = Vfs::new();
        vfs.mount_tmpfs("/", Tmpfs::new(SEED)).unwrap();
        let handle = vfs.create_file_exclusive("/tmp/contract", 1000, 1000, 0o600).unwrap();
        let mut parent = FdTable::new_boxed();
        let fd = parent.open_service(1, 1, CapRights::new(CapRights::READ | CapRights::WRITE | CapRights::FSTAT), 2).unwrap();
        let duplicate = parent.dup(fd).unwrap();
        let mut child = parent.clone_boxed();
        vfs.unlink("/tmp/contract").unwrap();
        assert_eq!(vfs.open("/tmp/contract"), Err(FsError::NotFound));
        let description = parent.get(fd).unwrap().handle;
        assert_eq!(child.get(duplicate).unwrap().handle, description);
        let start = parent.get(fd).unwrap().current_offset();
        let n = vfs.write(handle, start, b"anonymous").unwrap();
        parent.get_mut(fd).unwrap().set_offset(start + n);
        assert_eq!(child.get(fd).unwrap().current_offset(), 9);
        parent.get_mut(duplicate).unwrap().set_offset(0);
        let start = child.get(fd).unwrap().current_offset();
        let mut out = [0; 9];
        assert_eq!(vfs.read(handle, start, &mut out), Ok(9));
        assert_eq!(&out, b"anonymous");
        assert_eq!(vfs.fstat_handle(handle).unwrap().nlinks, 0);
        assert_eq!(sunlight_mm::testutil::live_frames(), baseline + 2);
        assert!(!parent.take(fd).unwrap().release_backend);
        parent.take_all_handles();
        assert_eq!(vfs.read(handle, 0, &mut out), Ok(9));
        assert!(!child.take(fd).unwrap().release_backend);
        assert!(child.take(duplicate).unwrap().release_backend);
        vfs.close(handle).unwrap();
        assert_eq!(vfs.read(handle, 0, &mut out), Err(FsError::BadHandle));
        assert_eq!(sunlight_mm::testutil::live_frames(), baseline);
    }
}
