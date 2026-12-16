use super::*;
use alloc::{rc::Rc, vec::Vec};
use core::cell::{Cell, RefCell};
use sunlight_block::{BlockError, CachedBlockDevice, BLOCK_SIZE};
use sunlight_fat::testimg::FatImageBuilder;

#[derive(Clone)]
struct Disk {
    read_only: bool,
    bytes: Rc<RefCell<Vec<u8>>>,
    fail_sync: Rc<Cell<bool>>,
    quarantine: Rc<Cell<bool>>,
    mutations: Rc<Cell<usize>>,
}
impl BlockDevice for Disk {
    fn is_read_only(&self) -> bool { self.read_only }
    fn barrier_only_failure(&self) -> bool { true }
    fn mutation_uncertain(&mut self) { self.quarantine.set(true); }
    fn read_block(&mut self, lba: u64, buf: &mut [u8; BLOCK_SIZE]) -> Result<(), BlockError> {
        let offset = usize::try_from(lba)
            .ok()
            .and_then(|n| n.checked_mul(BLOCK_SIZE))
            .ok_or(BlockError::OutOfRange)?;
        buf.copy_from_slice(
            self.bytes
                .borrow()
                .get(offset..offset + BLOCK_SIZE)
                .ok_or(BlockError::OutOfRange)?,
        );
        Ok(())
    }
    fn write_block(&mut self, lba: u64, buf: &[u8; BLOCK_SIZE]) -> Result<(), BlockError> {
        self.mutations.set(self.mutations.get() + 1);
        let offset = usize::try_from(lba)
            .ok()
            .and_then(|n| n.checked_mul(BLOCK_SIZE))
            .ok_or(BlockError::OutOfRange)?;
        self.bytes
            .borrow_mut()
            .get_mut(offset..offset + BLOCK_SIZE)
            .ok_or(BlockError::OutOfRange)?
            .copy_from_slice(buf);
        Ok(())
    }
    fn flush(&mut self) -> Result<(), BlockError> {
        self.mutations.set(self.mutations.get() + 1);
        if self.fail_sync.get() {
            Err(BlockError::Io)
        } else {
            Ok(())
        }
    }
    fn block_count(&self) -> u64 {
        (self.bytes.borrow().len() / BLOCK_SIZE) as u64
    }
}
type Cache = CachedBlockDevice<Disk, 2>;
fn fixture() -> (Vfs<Cache>, Disk) {
    static ROOT: &[crate::RamEntry] = &[crate::RamEntry::dir("/mnt", 0, 0, mode::DIR_755)];
    fixture_with_root(ROOT)
}
fn fixture_with_root(root: &'static [crate::RamEntry]) -> (Vfs<Cache>, Disk) {
    let mut image = FatImageBuilder::new(1);
    image.add_file(image.root(), "HELLO.TXT", b"fixture\n");
    let disk = Disk {
        read_only: false,
        bytes: Rc::new(RefCell::new(image.build())),
        fail_sync: Rc::new(Cell::new(false)),
        quarantine: Rc::new(Cell::new(false)),
        mutations: Rc::new(Cell::new(0)),
    };
    let mut vfs = Vfs::new();
    vfs.mount_ramfs("/", RamFs::new(root)).unwrap();
    (vfs, disk)
}

#[test]
fn client_open_baseline_across_attachment_observation() {
    let path = "/mnt/HELLO.TXT";
    for read_only in [true, false] {
        let (_, mut disk) = fixture();
        disk.read_only = read_only;
        let mut fs = Vfs::new();
        fs.mount_tmpfs("/", crate::Tmpfs::new(&[])).unwrap();
        fs.mkdir("/mnt", 0, 0, 0o755).unwrap();
        fs.mkdir("/local", 1001, 1001, 0o755).unwrap();
        let root = fs.open("/").unwrap();
        let publication = fs
            .publish_retained_device("/mnt", 42, false, || {
                FatFs::new_attachment(Fat32::mount(disk.clone()).unwrap())
            })
            .unwrap();
        let baseline = fs.open_handle_count();
        let mutations = disk.mutations.get();
        for uid in [1001, 0] {
            let caller = crate::Credential { uid, gid: uid };
            for observed in [false, true] {
                if observed {
                    assert_eq!(
                        fs.observe_attachment(root, "/mnt", caller, |id, device, _, _, _| (
                            id,
                            device.is_read_only()
                        )),
                        Ok(Some((publication, read_only)))
                    );
                }
                let parent = fs.stat_beneath(root, root, "/mnt", caller).unwrap().stat;
                assert_eq!((parent.uid, parent.gid, parent.mode & 0o777), (0, 0, 0o755));
                assert_eq!(
                    fs.mkdir_beneath(root, root, "/mnt/new", caller, 0o755, |_, _| {
                        Err(FsError::ReadOnlyFilesystem)
                    }),
                    Err(if uid == 0 {
                        FsError::ReadOnlyFilesystem
                    } else {
                        FsError::PermissionDenied
                    })
                );
                let local = "/local/note";
                let save = OpenOptions {
                    write: true,
                    create_mode: Some(0o644),
                    truncate: true,
                    ..OpenOptions::default()
                };
                let handle = fs
                    .open_file_options_beneath(root, root, local, caller, save, |_, _| Ok(()))
                    .unwrap();
                let data = if observed {
                    &b"new"[..]
                } else {
                    &b"original"[..]
                };
                assert_eq!(fs.write(handle, 0, data), Ok(data.len()));
                fs.close(handle).unwrap();
                let handle = fs
                    .open_file_options_beneath(
                        root,
                        root,
                        local,
                        caller,
                        OpenOptions {
                            read: true,
                            write: true,
                            ..OpenOptions::default()
                        },
                        |_, _| panic!(),
                    )
                    .unwrap();
                let mut reopened = [0; 16];
                assert_eq!(fs.read(handle, 0, &mut reopened), Ok(data.len()));
                assert_eq!(&reopened[..data.len()], data);
                fs.close(handle).unwrap();
                for (read, write) in [(true, false), (false, true), (true, true)] {
                    let opened = fs.open_file_options_beneath(
                        root,
                        root,
                        path,
                        caller,
                        OpenOptions {
                            read,
                            write,
                            ..OpenOptions::default()
                        },
                        |_, _| panic!("unexpected mode-only authorization"),
                    );
                    if write && uid != 0 {
                        assert!(matches!(opened, Err(FsError::PermissionDenied)));
                        continue;
                    }
                    let handle = opened.unwrap();
                    let stat = fs.fstat_handle(handle).unwrap();
                    assert_eq!((stat.uid, stat.gid, stat.mode & 0o777), (0, 0, 0o755));
                    if read {
                        let mut bytes = [0; 8];
                        assert_eq!(fs.read(handle, 0, &mut bytes), Ok(8));
                        assert_eq!(&bytes, b"fixture\n");
                    }
                    if write && read_only {
                        assert_eq!(fs.write(handle, 0, b"x"), Err(FsError::ReadOnlyFilesystem));
                        assert_eq!(fs.write(handle, 8, b"x"), Err(FsError::ReadOnlyFilesystem));
                        if read {
                            let mut after = [0; 9];
                            assert_eq!(fs.read(handle, 0, &mut after), Ok(8));
                            assert_eq!(&after[..8], b"fixture\n");
                        }
                    }
                    fs.close(handle).unwrap();
                }
                for (target, truncate) in [(path, true), ("/mnt/new", false)] {
                    let opened = fs.open_file_options_beneath(
                        root,
                        root,
                        target,
                        caller,
                        OpenOptions {
                            write: true,
                            create_mode: Some(0o644),
                            truncate,
                            exclusive: !truncate,
                            ..OpenOptions::default()
                        },
                        |_, _| Err(FsError::ReadOnlyFilesystem),
                    );
                    if uid != 0 {
                        assert!(matches!(opened, Err(FsError::PermissionDenied)));
                    } else {
                        assert!(matches!(opened, Err(FsError::ReadOnlyFilesystem)));
                    }
                }
                assert!(matches!(fs.stat("/mnt/new"), Err(FsError::NotFound)));
                assert_eq!(fs.open_handle_count(), baseline);
                assert_eq!(disk.mutations.get(), mutations);
            }
        }
        fs.close(root).unwrap();
    }
}

#[test]
fn observation_follows_publication_without_mutating_or_pinning_media() {
    let (mut vfs, disk) = fixture();
    let root = vfs.open("/").unwrap();
    let backend = || FatFs::new_attachment(Fat32::mount(Cache::new(disk.clone())).unwrap());
    let mut previous = None;
    for source in [42, 43] {
        let id = vfs.publish_retained_device("/mnt", source, false, backend).unwrap();
        assert_ne!(previous, Some(id));
        let before = disk.mutations.get();
        for uid in [0, 1001, 1002] {
            let caller = crate::Credential { uid, gid: uid };
            assert_eq!(vfs.observe_attachment(root, "/mnt", caller,
                |current, _, protected, closed, uncertain| (current, protected, closed, uncertain)),
                Ok(Some((id, false, false, false))));
        }
        assert_eq!(disk.mutations.get(), before);
        let mut work = vfs.prepare_device_withdrawal(id).unwrap();
        work.synchronize().unwrap();
        vfs.finish_device_withdrawal(&work).unwrap();
        assert_eq!(vfs.observe_attachment(root, "/mnt", crate::Credential { uid: 0, gid: 0 },
            |current, _, _, _, _| current), Ok(None));
        previous = Some(id);
    }
}

#[test]
fn private_fat_enforces_uid_and_drops_policy_at_withdrawal() {
    static ROOT: &[crate::RamEntry] = &[
        crate::RamEntry::dir("/mnt", 0, 0, mode::DIR_755),
        crate::RamEntry::dir("/mnt/work", 0, 0, mode::DIR_755),
    ];
    let (mut vfs, disk) = fixture_with_root(ROOT);
    let backend = || FatFs::new_attachment(Fat32::mount(Cache::new(disk.clone())).unwrap());
    let (target, file) = ("/mnt/work", "/mnt/work/hello.txt");
    assert_eq!(vfs.publish_retained_device_with_owner(target, 42, true, Some(1001), backend),
        Err(FsError::PermissionDenied));
    let id = vfs.publish_retained_device_with_owner(target, 42, false, Some(1001), backend).unwrap();
    let root = vfs.open("/").unwrap();
    let owner = crate::Credential { uid: 1001, gid: 100 };
    for uid in [0, 1002] {
        let outsider = crate::Credential { uid, gid: 1001 };
        assert_eq!(vfs.stat_beneath(root, root, target, outsider), Err(FsError::PermissionDenied));
        assert_eq!(vfs.observe_attachment(root, target, outsider, |_, _, _, _, _| ()),
            Err(FsError::PermissionDenied));
        assert_eq!(vfs.open_file_beneath(root, root, file, outsider, true, true),
            Err(FsError::PermissionDenied));
    }
    let stat = vfs.stat_beneath(root, root, target, owner).unwrap().stat;
    assert_eq!((stat.uid, stat.mode), (1001, 0o700));
    let handle = vfs.open_file_beneath(root, root, file, owner, true, true).unwrap();
    assert_eq!(vfs.fstat_handle(handle).unwrap().mode, 0o600);
    assert_eq!(vfs.chmod_beneath(root, root, file, owner, 0o600, |_, _| Ok(())), Ok(()));
    for mode in [0o700, 0o644, 0o2600] {
        assert_eq!(vfs.chmod_beneath(root, root, file, owner, mode, |_, _| Ok(())),
            Err(FsError::Unsupported));
    }
    assert_eq!(vfs.prepare_device_withdrawal(id).err(), Some(FsError::Busy));
    vfs.close(handle).unwrap();
    let mut withdrawal = vfs.prepare_device_withdrawal(id).unwrap();
    withdrawal.synchronize().unwrap();
    vfs.finish_device_withdrawal(&withdrawal).unwrap();
    drop(withdrawal);
    let new_id = vfs.publish_retained_device(target, 42, false, backend).unwrap();
    assert_ne!(new_id, id);
    assert_eq!(vfs.prepare_device_withdrawal(id).err(), Some(FsError::NotFound));
    assert_eq!(vfs.private_user_data_owner(file), None);
    assert_eq!(vfs.stat_beneath(root, root, file, owner).unwrap().stat.mode & 0o7777, 0o755);
    vfs.close(root).unwrap();
}
fn mount(vfs: &mut Vfs<Cache>, disk: &Disk) {
    vfs.mount_runtime_fat("/mnt", 42, Fat32::mount(Cache::new(disk.clone())).unwrap())
        .unwrap();
}

#[test]
fn protected_fat_publication_preserves_access_and_rejects_withdrawal() {
    let (mut vfs, disk) = fixture();
    assert!(vfs.validate_device_attachment("/mnt", true).is_ok());
    assert_eq!(
        vfs.validate_device_attachment("/mnt/other", true),
        Err(FsError::OperationNotPermitted),
    );
    let backend = FatFs::new_attachment(Fat32::mount(Cache::new(disk)).unwrap());
    let id = vfs.publish_retained_device("/mnt", 42, true, || backend).unwrap();
    let row = vfs.mount_info(1).unwrap();
    assert_eq!((row.id, row.source, row.protected), (id, 42, true));
    let file = vfs.open("/mnt/HELLO.TXT").unwrap();
    assert!(vfs.read(file, 0, &mut [0; 32]).unwrap() > 0);
    vfs.close(file).unwrap();
    assert_eq!(vfs.unmount(id), Err(FsError::OperationNotPermitted));
}

#[test]
fn uncertain_attachment_closes_handles_and_retains_mount_for_verification() {
    let (mut vfs, disk) = fixture();
    let backend = || FatFs::new_attachment(Fat32::mount(Cache::new(disk.clone())).unwrap());
    let id = vfs.publish_retained_device("/mnt", 42, false, backend).unwrap();
    let handle = vfs.open("/mnt/HELLO.TXT").unwrap();
    disk.fail_sync.set(true);
    assert_eq!(vfs.rename("/mnt/HELLO.TXT", "/mnt/MOVED.TXT"), Err(FsError::Io));
    disk.fail_sync.set(false);
    assert_eq!(vfs.prepare_device_withdrawal(id).err(), Some(FsError::Busy));
    vfs.close(handle).unwrap();
    assert_eq!(vfs.prepare_device_withdrawal(id).err(), Some(FsError::Io));
    assert_eq!(vfs.publish_retained_device("/other", 43, false, backend), Err(FsError::Io));
    assert_eq!(vfs.next_shutdown_attachment(), Some(id));
}

#[test]
fn protected_shutdown_requires_close_and_successful_sync_before_withdrawal() {
    let (mut vfs, disk) = fixture();
    let backend = FatFs::new_attachment(Fat32::mount(Cache::new(disk.clone())).unwrap());
    let id = vfs.publish_retained_device("/mnt", 42, true, || backend).unwrap();
    let file = vfs.open("/mnt/HELLO.TXT").unwrap();
    assert_eq!(vfs.prepare_device_withdrawal(id).err(), Some(FsError::PermissionDenied));
    assert_eq!(vfs.prepare_shutdown_withdrawal(id).err(), Some(FsError::Busy));
    vfs.close(file).unwrap();
    let mut work = vfs.prepare_shutdown_withdrawal(id).unwrap();
    disk.fail_sync.set(true);
    assert_eq!(work.synchronize(), Err(FsError::Io));
    assert_eq!(vfs.finish_device_withdrawal(&work), Err(FsError::Busy));
    assert_eq!(vfs.next_shutdown_attachment(), Some(id));
    disk.fail_sync.set(false);
    work.synchronize().unwrap();
    vfs.finish_device_withdrawal(&work).unwrap();
    assert_eq!(vfs.next_shutdown_attachment(), None);
}

#[test]
fn attached_fat_keeps_renamed_roots_and_descendants() {
    let (mut vfs, disk) = fixture();
    let backend = || FatFs::new_attachment(Fat32::mount(Cache::new(disk.clone())).unwrap());
    let mut retained = Some(backend());
    let handle = retained.as_mut().unwrap().open("/HELLO.TXT").unwrap();
    let object = retained.as_mut().unwrap().handle_object_id(handle).unwrap();
    assert!(object.is_some());
    retained.as_mut().unwrap().close(handle).unwrap();
    assert_eq!(
        vfs.publish_retained_device("/", 42, false, || retained.take().unwrap()),
        Err(FsError::InvalidPath)
    );
    let id = vfs
        .publish_retained_device("/mnt", 42, false, || retained.take().unwrap())
        .unwrap();
    assert!(retained.is_none());
    let row = vfs.mount_info(1).unwrap();
    assert_eq!((row.id, row.source, row.protected), (id, 42, false));
    let opened = vfs.open("/mnt/hello.txt").unwrap();
    assert_eq!(vfs.handle_object_id(opened).unwrap(), object);
    vfs.close(opened).unwrap();
    let caller = crate::Credential { uid: 0, gid: 0 };
    let outer = vfs.open("/").unwrap();
    vfs.mkdir("/mnt/TREE", 0, 0, 0o755).unwrap();
    let file = vfs.create_file_exclusive("/mnt/TREE/DATA", 0, 0, 0o644).unwrap();
    let (root, cwd) = vfs.pin_root_beneath(outer, outer, "/mnt/tree", caller).unwrap();
    let before = vfs.stat_beneath(root, cwd, "/DATA", caller).unwrap();
    assert_eq!(vfs.handle_object_id(file).unwrap(), Some(before.object_id - 1));
    vfs.rename("/mnt/tree", "/mnt/Renamed Branch").unwrap();
    vfs.mkdir("/mnt/TREE", 0, 0, 0o755).unwrap();
    assert_eq!(vfs.stat_beneath(root, cwd, "/../../data", caller).unwrap(), before);
    assert_eq!(vfs.rename("/mnt/Renamed Branch", "/mnt/TREE/OTHER"), Err(FsError::Unsupported));
    vfs.write(file, 0, b"retained").unwrap();
    let mut output = [0; 8];
    assert_eq!(vfs.read(file, 0, &mut output), Ok(8));
    assert_eq!(&output, b"retained");
    for handle in [file, root, cwd] {
        vfs.close(handle).unwrap();
    }
    let mut work = vfs.prepare_device_withdrawal(id).unwrap();
    work.synchronize().unwrap();
    vfs.finish_device_withdrawal(&work).unwrap();
    drop(work);
    let remount = vfs.publish_prepared_device("/mnt", backend()).unwrap();
    assert_ne!(remount, id);
    assert_eq!(vfs.read(file, 0, &mut output), Err(FsError::BadHandle));
    let after = vfs.stat_beneath(outer, outer, "/mnt/Renamed Branch/DATA", caller).unwrap();
    assert_ne!(before.mount_generation, after.mount_generation);
    vfs.close(outer).unwrap();
    assert_eq!(vfs.open_handle_count(), 0);
}

#[test]
fn attached_fat_uncertain_rename_cannot_authorize_io() {
    let (_, disk) = fixture();
    let mut fs = FatFs::new(Fat32::mount(disk.clone()).unwrap());
    fs.stable_objects = true;
    let handle = fs.open("/HELLO.TXT").unwrap();
    let identity = fs.handle_object_id(handle).unwrap();
    disk.fail_sync.set(true);
    assert_eq!(fs.rename("/HELLO.TXT", "/MOVED.TXT"), Err(FsError::Io));
    assert_eq!(fs.identities.values().copied().map(Some).collect::<Vec<_>>(), [identity]);
    assert_eq!(fs.stable_id("/MOVED.TXT"), Err(FsError::Io));
    assert_eq!(fs.read(handle, 0, &mut [0; 8]), Err(FsError::BadHandle));
    fs.close(handle).unwrap();
    assert!(fs.handles.iter().all(Option::is_none));
    assert!(fs.fat.stat_path(b"/MOVED.TXT").is_none());
    let mut image = disk.bytes.borrow().clone();
    let mut inspection = Fat32::mount(sunlight_block::MemDisk::new(&mut image)).unwrap();
    assert!(inspection.stat_path(b"/MOVED.TXT").is_some());
    assert!(inspection.stat_path(b"/HELLO.TXT").is_some());
}

#[test]
fn uncertain_attachment_latches_quarantine_and_blocks_readmission() {
    let (mut vfs, disk) = fixture();
    let backend = || FatFs::new_attachment(Fat32::mount(Cache::new(disk.clone())).unwrap());
    let id = vfs.publish_retained_device("/mnt", 42, false, backend).unwrap();
    let handle = vfs.open("/mnt/HELLO.TXT").unwrap();
    assert_eq!(vfs.quarantined_attachment(), None);
    assert!(!vfs.fat_quarantine_active());
    disk.fail_sync.set(true);
    assert_eq!(vfs.rename("/mnt/HELLO.TXT", "/mnt/MOVED.TXT"), Err(FsError::Io));
    assert!(disk.quarantine.get(), "provider hook not invoked");
    let root = vfs.open("/").unwrap();
    let before = disk.mutations.get();
    assert_eq!(vfs.observe_attachment(root, "/mnt", crate::Credential { uid: 0, gid: 0 },
        |current, _, _, _, uncertain| (current, uncertain)), Ok(Some((id, true))));
    assert_eq!(disk.mutations.get(), before);
    vfs.close(root).unwrap();
    assert_eq!(vfs.quarantined_attachment(), Some(id));
    assert!(vfs.fat_quarantine_active());
    // Reads and writes through the retained mount follow the containment
    // contract instead of reaching the backend again.
    assert_eq!(vfs.read(handle, 0, &mut [0; 8]), Err(FsError::BadHandle));
    assert_eq!(vfs.create_file_exclusive("/mnt/NEW.TXT", 0, 0, 0o644), Err(FsError::Io));
    // Safe description closure still succeeds; withdrawal and lease release
    // cannot move the uncertain writable attachment into a clean settlement.
    assert_eq!(vfs.prepare_device_withdrawal(id).err(), Some(FsError::Busy));
    vfs.close(handle).unwrap();
    assert_eq!(vfs.prepare_device_withdrawal(id).err(), Some(FsError::Io));
    // A fresh attachment, including a replacement source, cannot bypass the
    // live namespace quarantine.
    assert_eq!(vfs.publish_retained_device("/other", 43, false, backend), Err(FsError::Io));
    assert_eq!(vfs.publish_retained_device("/mnt", 44, false, backend), Err(FsError::Io));
    assert_eq!(vfs.next_shutdown_attachment(), Some(id));
}

#[test]
fn unclean_shutdown_waits_for_close_and_retries_without_writeback() {
    let (mut vfs, disk) = fixture();
    let backend = || FatFs::new_attachment(Fat32::mount(Cache::new(disk.clone())).unwrap());
    let id = vfs.publish_retained_device("/mnt", 42, false, backend).unwrap();
    let handle = vfs.open("/mnt/HELLO.TXT").unwrap();
    disk.fail_sync.set(true);
    assert_eq!(vfs.rename("/mnt/HELLO.TXT", "/mnt/MOVED.TXT"), Err(FsError::Io));
    let mutations = disk.mutations.get();
    assert_eq!(
        vfs.prepare_shutdown_with_unclean_withdrawal(id).err(),
        Some(FsError::Busy)
    );
    vfs.close(handle).unwrap();
    assert_eq!(vfs.prepare_shutdown_withdrawal(id).err(), Some(FsError::Io));
    let work = vfs.prepare_shutdown_with_unclean_withdrawal(id).unwrap();
    assert!(work.is_unclean());
    assert_eq!(vfs.finish_device_withdrawal(&work), Err(FsError::Busy));
    // Lost provider confirmation returns the backend to the closing mount.
    vfs.retry_device_withdrawal(work).unwrap();
    assert_eq!(vfs.quarantined_attachment(), Some(id));
    let work = vfs.prepare_shutdown_with_unclean_withdrawal(id).unwrap();
    vfs.finish_unclean_device_withdrawal(&work).unwrap();
    assert_eq!(vfs.next_shutdown_attachment(), None);
    assert!(vfs.finish_unclean_device_withdrawal(&work).is_err());
    drop(work);
    assert!(disk.quarantine.get());
    assert_eq!(disk.mutations.get(), mutations);
}

#[test]
fn mountinfo_samples_one_fat_incarnation_and_requires_its_source() {
    let (mut vfs, disk) = fixture();
    let root = "1 1 0:0 / / rw - tmpfs tmpfs rw\n";
    mount(&mut vfs, &disk);
    let first = vfs.mount_info(1).unwrap().id;
    let expected = alloc::format!("{first} 1 240:42 / /mnt rw - vfat helios-block:42 rw\n{root}");
    let bytes = vfs.linux_mountinfo(expected.len(), |id| id == 42).unwrap();
    assert_eq!(bytes, expected);
    assert_eq!(
        vfs.linux_mountinfo(8192, |_| false),
        Err(FsError::Unsupported)
    );
    assert_eq!(
        vfs.linux_mountinfo(bytes.len() - 1, |_| true),
        Err(FsError::NoMemory)
    );
    vfs.unmount(first).unwrap();
    assert_eq!(vfs.linux_mountinfo(8192, |_| false).unwrap(), root);
    mount(&mut vfs, &disk);
    let second = vfs.mount_info(1).unwrap().id;
    assert_eq!(second, first + MAX_MOUNTS as u64);
    assert_eq!(vfs.unmount(first), Err(FsError::NotFound));
    assert_eq!(
        vfs.linux_mountinfo(8192, |id| id == 42).unwrap(),
        alloc::format!("{second} 1 240:42 / /mnt rw - vfat helios-block:42 rw\n{root}")
    );
    assert_eq!(bytes, expected);
}

#[test]
fn runtime_publication_keeps_capacity_and_source_bound_to_one_incarnation() {
    let (mut vfs, disk) = fixture();
    let mut fat = Fat32::mount(Cache::new(disk.clone())).unwrap();
    fat.sample_capacity(1024).unwrap();
    let capacity = fat.capacity().unwrap();
    assert_eq!(
        vfs.mount_runtime_fat("/state", 42, fat),
        Err(FsError::OperationNotPermitted)
    );
    assert!(vfs.mount_info(1).is_none());

    let mut fat = Fat32::mount(Cache::new(disk.clone())).unwrap();
    fat.sample_capacity(1024).unwrap();
    vfs.mount_runtime_fat("/mnt", 42, fat).unwrap();
    let published = vfs.mount_info(1).unwrap();
    assert_eq!(published.id, 2); // Failed staging did not consume the slot tag.
    assert_eq!(published.source, 42);
    assert!(!published.protected);
    assert_eq!(published.path, "/mnt");
    let first = published.id;
    let resolved = vfs
        .resolve_existing("/", "/mnt/HELLO.TXT", &crate::Credential { uid: 0, gid: 0 })
        .unwrap();
    assert_eq!(resolved.metadata.mount_id, first);
    assert_eq!(vfs.fat_capacity(first), Ok(capacity));

    disk.fail_sync.set(true);
    assert_eq!(vfs.unmount(first), Err(FsError::Io));
    assert_eq!(vfs.fat_capacity(first), Ok(capacity));
    disk.fail_sync.set(false);
    vfs.unmount(first).unwrap();
    assert!(vfs.mount_info(1).is_none());
    mount(&mut vfs, &disk);
    let second = vfs.mount_info(1).unwrap().id;
    assert_eq!(second, first + MAX_MOUNTS as u64);
    assert_eq!(vfs.fat_capacity(first), Err(FsError::NotFound));
    assert_eq!(vfs.fat_capacity(second), Err(FsError::Unsupported));
}

#[test]
fn rejects_invalid_system_occupied_and_duplicate_targets() {
    let (mut vfs, disk) = fixture();
    for path in ["/", "/state", "/boot", "/etc", "/state/users"] {
        assert_eq!(
            vfs.validate_runtime_target(path, 42),
            Err(FsError::OperationNotPermitted)
        );
    }
    for path in ["mnt", "/mnt/../state", "/mnt/", "/mnt//one"] {
        assert_eq!(
            vfs.validate_runtime_target(path, 42),
            Err(FsError::InvalidPath)
        );
    }
    assert_eq!(
        vfs.validate_runtime_target("/mnt/missing", 42),
        Err(FsError::NotFound)
    );
    assert_eq!(vfs.unmount(999), Err(FsError::NotFound));
    let root = vfs.mount_info(0).unwrap().id;
    assert_eq!(vfs.unmount(root), Err(FsError::OperationNotPermitted));
    let file = vfs.create_file("/mnt/occupied", 0, 0, 0o600).unwrap();
    vfs.close(file).unwrap();
    assert_eq!(
        vfs.validate_runtime_target("/mnt/occupied", 42),
        Err(FsError::NotDir)
    );
    assert_eq!(vfs.validate_runtime_target("/mnt", 42), Err(FsError::Busy));
    vfs.unlink("/mnt/occupied").unwrap();
    static INSECURE: &[crate::RamEntry] =
        &[crate::RamEntry::dir("/mnt", 0, 0, mode::S_IFDIR | 0o777)];
    let mut insecure: Vfs<Cache> = Vfs::new();
    insecure.mount_ramfs("/", RamFs::new(INSECURE)).unwrap();
    assert_eq!(
        insecure.validate_runtime_target("/mnt", 42),
        Err(FsError::InsecureMetadata)
    );
    mount(&mut vfs, &disk);
    assert_eq!(
        vfs.validate_runtime_target("/mnt", 42),
        Err(FsError::AlreadyExists)
    );
    assert_eq!(
        vfs.validate_runtime_target("/mnt", 43),
        Err(FsError::AlreadyExists)
    );
    assert_eq!(
        vfs.validate_runtime_target("/mnt/other", 42),
        Err(FsError::AlreadyExists)
    );
    assert_eq!(
        vfs.validate_runtime_target("/mnt/other", 43),
        Err(FsError::Busy)
    );
}

#[test]
fn busy_close_sync_failure_retry_and_exact_remount() {
    let (mut vfs, disk) = fixture();
    mount(&mut vfs, &disk);
    let id = vfs.mount_info(1).unwrap().id;
    let file = vfs.create_file("/mnt/PROBE.TXT", 0, 0, 0o600).unwrap();
    let content = b"exact durable bytes\0\xff\n";
    assert_eq!(vfs.write(file, 0, content), Ok(content.len()));
    assert_eq!(vfs.unmount(id), Err(FsError::Busy));
    vfs.close(file).unwrap();
    let directory = vfs.open("/mnt").unwrap();
    assert_eq!(vfs.unmount(id), Err(FsError::Busy));
    vfs.close(directory).unwrap();
    disk.fail_sync.set(true);
    assert_eq!(vfs.unmount(id), Err(FsError::Io));
    assert_eq!(vfs.mount_info(1).unwrap().id, id);
    let still_live = vfs.open("/mnt/PROBE.TXT").unwrap();
    let mut bytes = [0; 64];
    let n = vfs.read(still_live, 0, &mut bytes).unwrap();
    assert_eq!(&bytes[..n], content);
    vfs.close(still_live).unwrap();
    disk.fail_sync.set(false);
    vfs.unmount(id).unwrap();
    assert!(vfs.mount_info(1).is_none());
    assert_eq!(vfs.unmount(id), Err(FsError::NotFound));
    mount(&mut vfs, &disk);
    assert_ne!(vfs.mount_info(1).unwrap().id, id);
    let reopened = vfs.open("/mnt/PROBE.TXT").unwrap();
    for stale in [file, directory, still_live] {
        assert_eq!(vfs.read(stale, 0, &mut bytes), Err(FsError::BadHandle));
        assert_eq!(vfs.close(stale), Err(FsError::BadHandle));
    }
    let n = vfs.read(reopened, 0, &mut bytes).unwrap();
    assert_eq!(&bytes[..n], content);
    vfs.close(reopened).unwrap();
    vfs.unmount(vfs.mount_info(1).unwrap().id).unwrap();
}

#[test]
fn exhausted_mount_incarnations_retire_without_aliasing() {
    let (mut vfs, disk) = fixture();
    let mut oldest = None;
    // Seven runtime slots, each with 32 nonwrapping incarnations.
    for _ in 0..224 {
        mount(&mut vfs, &disk);
        let handle = vfs.open("/mnt/HELLO.TXT").unwrap();
        assert_eq!(
            handle.0 & !0x3fff_ffff,
            0,
            "kernel fd kind bits must stay clear"
        );
        if let Some(old) = oldest {
            assert_eq!(vfs.close(old), Err(FsError::BadHandle));
        } else {
            oldest = Some(handle);
        }
        vfs.close(handle).unwrap();
        vfs.unmount(vfs.mount_info(1).unwrap().id).unwrap();
    }
    let fat = Fat32::mount(Cache::new(disk)).unwrap();
    assert_eq!(
        vfs.mount_runtime_fat("/mnt", 42, fat),
        Err(FsError::TooManyOpenFiles)
    );
}

#[test]
fn canonical_fat_spelling_and_honest_identity_capabilities() {
    let (mut vfs, disk) = fixture();
    mount(&mut vfs, &disk);
    let cred = crate::Credential { uid: 0, gid: 0 };
    let resolved = vfs.resolve_existing("/", "/mnt//hello.txt", &cred).unwrap();
    assert_eq!(resolved.path, "/mnt/HELLO.TXT");
    let mode = vfs.stat("/mnt/HELLO.TXT").unwrap().mode;
    assert_eq!(vfs.chmod("/mnt/HELLO.TXT", 0o600), Err(FsError::Unsupported));
    assert_eq!(vfs.stat("/mnt/HELLO.TXT").unwrap().mode, mode);
    assert_eq!(resolved.metadata.object_id, None);
    assert_eq!(resolved.metadata.capabilities, BackendCapabilities::FAT);
    assert_eq!(
        vfs.resolve_existing("/", "/mnt/hello.txt/..", &cred),
        Err(FsError::NotDir)
    );
    let stale = vfs.open("/mnt/HELLO.TXT").unwrap();
    vfs.close(stale).unwrap();
    for _ in 0..HANDLE_GENERATION_MAX {
        let live = vfs.open("/mnt/HELLO.TXT").unwrap();
        assert_eq!(vfs.metadata_handle(stale), Err(FsError::BadHandle));
        vfs.close(live).unwrap();
    }
}

#[test]
fn fat_revokes_unlinked_aliases_before_slot_and_cluster_reuse() {
    let (mut vfs, disk) = fixture();
    mount(&mut vfs, &disk);
    let a = vfs.create_file("/mnt/LIVE.TXT", 0, 0, 0o600).unwrap();
    vfs.write(a, 0, b"old").unwrap();
    let alias = vfs.open("/mnt//live.txt").unwrap();
    vfs.unlink("/mnt/live.txt").unwrap();
    let b = vfs.create_file("/mnt/LIVE.TXT", 0, 0, 0o600).unwrap();
    vfs.write(b, 0, b"new").unwrap();
    for stale in [a, alias] {
        assert_eq!(vfs.read(stale, 0, &mut [0; 3]), Err(FsError::BadHandle));
        assert_eq!(vfs.write(stale, 0, b"BAD"), Err(FsError::BadHandle));
        assert_eq!(vfs.truncate(stale), Err(FsError::BadHandle));
        assert_eq!(vfs.fstat_handle(stale), Err(FsError::BadHandle));
        assert_eq!(
            vfs.handle_path(stale, &mut [0; 128]),
            Err(FsError::BadHandle)
        );
        vfs.close(stale).unwrap();
        assert_eq!(vfs.close(stale), Err(FsError::BadHandle));
    }
    let mut bytes = [0; 3];
    assert_eq!(vfs.read(b, 0, &mut bytes), Ok(3));
    assert_eq!(&bytes, b"new");
    assert_eq!(vfs.open_handle_count(), 1);
    vfs.close(b).unwrap();
    assert_eq!(vfs.open_handle_count(), 0);
    let id = vfs.mount_info(1).unwrap().id;
    vfs.unmount(id).unwrap();
}

#[test]
fn fat_rename_replacement_rebinds_source_and_revokes_destination_alias() {
    let (mut vfs, disk) = fixture();
    mount(&mut vfs, &disk);
    let a = vfs.create_file("/mnt/A.TXT", 0, 0, 0o600).unwrap();
    let a2 = vfs.open("/mnt/a.txt").unwrap();
    let b = vfs.create_file("/mnt/B.TXT", 0, 0, 0o600).unwrap();
    vfs.write(a, 0, b"source").unwrap();
    vfs.write(b, 0, b"victim").unwrap();
    vfs.rename("/mnt//a.txt", "/mnt/b.txt").unwrap();
    assert_eq!(vfs.write(b, 0, b"BAD"), Err(FsError::BadHandle));
    assert_eq!(vfs.read(b, 0, &mut [0; 6]), Err(FsError::BadHandle));
    assert_eq!(vfs.fstat_handle(a2).unwrap().size, 6);
    vfs.write(a2, 0, b"SOURCE").unwrap();
    let mut bytes = [0; 6];
    vfs.read(a, 0, &mut bytes).unwrap();
    assert_eq!(&bytes, b"SOURCE");
    vfs.rename("/mnt/B.TXT", "/mnt/b.txt").unwrap(); // alias-to-self must not unlink
    assert_eq!(vfs.stat("/mnt/B.TXT").unwrap().size, 6);
    for h in [a, a2, b] {
        vfs.close(h).unwrap();
    }
}

#[test]
fn fat_truncate_and_extension_refresh_all_open_snapshots() {
    let (mut vfs, disk) = fixture();
    mount(&mut vfs, &disk);
    let a = vfs.create_file("/mnt/A.TXT", 0, 0, 0o600).unwrap();
    let a2 = vfs.open("/mnt/a.txt").unwrap();
    vfs.write(a, 0, b"original").unwrap();
    assert_eq!(vfs.fstat_handle(a2).unwrap().size, 8);
    vfs.truncate(a).unwrap();
    let b = vfs.create_file("/mnt/B.TXT", 0, 0, 0o600).unwrap();
    vfs.write(b, 0, b"private!").unwrap();
    assert_eq!(vfs.read(a2, 0, &mut [0; 8]), Ok(0));
    vfs.write(a2, 0, b"fresh").unwrap();
    let mut bytes = [0; 8];
    vfs.read(b, 0, &mut bytes).unwrap();
    assert_eq!(&bytes, b"private!");
    for h in [a, a2, b] {
        vfs.close(h).unwrap();
    }
}

#[test]
fn fat_partial_retirement_poison_preserves_close_and_mount_ownership() {
    let (mut vfs, disk) = fixture();
    mount(&mut vfs, &disk);
    let a = vfs.create_file("/mnt/A.TXT", 0, 0, 0o600).unwrap();
    vfs.write(a, 0, b"old").unwrap();
    let b = vfs.open("/mnt/HELLO.TXT").unwrap();
    disk.fail_sync.set(true);
    assert_eq!(vfs.unlink("/mnt/A.TXT"), Err(FsError::Io));
    disk.fail_sync.set(false);
    assert_eq!(vfs.write(a, 0, b"BAD"), Err(FsError::BadHandle));
    assert_eq!(vfs.read(b, 0, &mut [0; 8]), Err(FsError::BadHandle));
    assert_eq!(vfs.open("/mnt/HELLO.TXT"), Err(FsError::Io));
    let id = vfs.mount_info(1).unwrap().id;
    assert_eq!(vfs.unmount(id), Err(FsError::Busy));
    vfs.close(a).unwrap();
    vfs.close(b).unwrap();
    assert_eq!(vfs.open_handle_count(), 0);
    // No claim that poisoned disk state is recoverable by remounting.
}

#[test]
fn disconnected_writable_retirement_waits_for_descriptions_and_never_syncs() {
    for held in [false, true] {
        let (mut vfs, disk) = fixture();
        let backend = || FatFs::new_attachment(Fat32::mount(Cache::new(disk.clone())).unwrap());
        let id = vfs.publish_retained_device("/mnt", 42, false, backend).unwrap();
        vfs.rename("/mnt/HELLO.TXT", "/mnt/MOVED.TXT").unwrap();
        let mutations = disk.mutations.get();
        let handle = held.then(|| vfs.open("/mnt/MOVED.TXT").unwrap());
        assert_eq!(vfs.disconnected_attachment(|_| true), Some((id, held as usize, true)));
        if let Some(fd) = handle {
            assert_eq!(vfs.prepare_device_withdrawal(id).err(), Some(FsError::Busy));
            assert_eq!(vfs.disconnected_attachment(|_| true), Some((id, 1, false)));
            assert!(vfs.open("/mnt/MOVED.TXT").is_err());
            vfs.close(fd).unwrap();
        }
        for retry in [true, false] {
            let mut work = vfs.prepare_device_withdrawal(id).unwrap();
            work.observe_disconnect(|_| true);
            work.observe_disconnect(|_| false);
            assert!(work.is_unclean());
            assert_eq!(work.synchronize(), Err(FsError::Io));
            assert_eq!(vfs.finish_device_withdrawal(&work), Err(FsError::Busy));
            if retry {
                vfs.retry_device_withdrawal(work).unwrap();
            } else {
                vfs.finish_unclean_device_withdrawal(&work).unwrap();
                assert!(vfs.finish_unclean_device_withdrawal(&work).is_err());
            }
        }
        assert_eq!(vfs.disconnected_attachment(|_| true), None);
        let fresh = vfs.publish_retained_device("/mnt", 43, false, backend).unwrap();
        assert_ne!(fresh, id);
        assert!(vfs.prepare_device_withdrawal(id).is_err());
        assert_eq!(disk.mutations.get(), mutations);
    }
}

#[test]
fn denied_attachment_effects_never_reach_fat_or_change_device_mode() {
    for read_only in [true, false] {
        let (_, mut disk) = fixture();
        let mut fs = Vfs::new();
        fs.mount_tmpfs("/", crate::Tmpfs::new(&[])).unwrap();
        fs.mkdir("/mnt", 0, 0, 0o755).unwrap();
        let mut image = FatImageBuilder::new(1);
        image.add_file(image.root(), "HELLO.TXT", b"fixture\n");
        image.add_file(image.root(), "OTHER.TXT", b"victim");
        image.add_dir(image.root(), "DIR");
        *disk.bytes.borrow_mut() = image.build();
        disk.read_only = read_only;
        let mut backend = FatFs::new_attachment(Fat32::mount(disk.clone()).unwrap());
        backend.deny_mutations();
        let id = fs.publish_prepared_device("/mnt", backend).unwrap();
        let root = fs.open("/").unwrap();
        let caller = crate::Credential { uid: 0, gid: 0 };
        assert_eq!(
            fs.observe_attachment(root, "/mnt", caller, |_, disk, _, _, _| disk.is_read_only()),
            Ok(Some(read_only))
        );
        fs.close(root).unwrap();
        let before = disk.bytes.borrow().clone();
        let denied = if read_only {
            FsError::ReadOnlyFilesystem
        } else {
            FsError::PermissionDenied
        };
        let path = "/mnt/HELLO.TXT";
        let new = "/mnt/NEW.TXT";
        let handle = fs.open(path).unwrap();
        for offset in [0, 8] {
            assert_eq!(fs.write(handle, offset, b"x"), Err(denied));
        }
        assert_eq!(fs.truncate(handle), Err(denied));
        // FAT reservation is advisory and must remain allocation-free.
        assert_eq!(fs.reserve(handle, 4096), Ok(()));
        fs.close(handle).unwrap();
        assert_eq!(fs.mkdir(new, 0, 0, 0o755), Err(denied));
        assert_eq!(fs.create_file_exclusive(new, 0, 0, 0o644), Err(denied));
        assert_eq!(
            fs.create_file_exclusive("/mnt/hello.txt", 0, 0, 0o644),
            Err(FsError::AlreadyExists)
        );
        assert_eq!(fs.rename(path, new), Err(denied));
        assert_eq!(fs.rename(path, "/mnt/OTHER.TXT"), Err(denied));
        assert_eq!(fs.unlink(path), Err(denied));
        assert_eq!(fs.unlink("/mnt/DIR"), Err(denied));
        let metadata_error = if read_only {
            FsError::ReadOnlyFilesystem
        } else {
            FsError::Unsupported
        };
        assert_eq!(fs.chmod(path, 0o777), Err(metadata_error));
        assert_eq!(fs.chown(path, 1001, 1001), Err(metadata_error));
        assert_eq!(fs.stat("/mnt/OTHER.TXT").unwrap().size, 6);
        assert_eq!(fs.stat("/mnt/DIR").unwrap().file_type, FileType::Directory);
        assert_eq!(fs.stat(path).unwrap().size, 8);
        assert!(matches!(fs.stat(new), Err(FsError::NotFound)));
        assert_eq!(fs.open_handle_count(), 0);
        assert_eq!(disk.mutations.get(), 0);
        assert_eq!(*disk.bytes.borrow(), before);
        assert!(!disk.quarantine.get());

        let mut work = fs.prepare_device_withdrawal(id).unwrap();
        work.synchronize().unwrap();
        fs.finish_device_withdrawal(&work).unwrap();
        drop(work);
        let mut replacement = FatFs::new_attachment(Fat32::mount(disk.clone()).unwrap());
        replacement.deny_mutations();
        let fresh = fs.publish_prepared_device("/mnt", replacement).unwrap();
        assert_ne!(id, fresh);
        let before_reuse = disk.mutations.get();
        let reopened = fs.open(path).unwrap();
        assert_eq!(fs.write(handle, 0, b"x"), Err(FsError::BadHandle));
        assert_eq!(fs.write(reopened, 0, b"x"), Err(denied));
        fs.close(reopened).unwrap();
        assert_eq!(disk.mutations.get(), before_reuse);
        assert_eq!(*disk.bytes.borrow(), before);
    }
}
