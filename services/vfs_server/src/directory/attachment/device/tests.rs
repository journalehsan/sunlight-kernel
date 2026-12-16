use super::*;
use crate::device_lease::Status;
use sunlight_fat::testimg::FatImageBuilder;
use sunlight_ipc::vfs_rpc::registration::{EndpointOwner, Registration};

const TARGET: &str = "/mnt/volume";
const FILE: &str = "/mnt/volume/NEW.TXT";
const ROOT: Credential = Credential { uid: 0, gid: 0 };

#[test]
fn fat_append_uses_live_eof_and_survives_remount() {
    use crate::open::{Access, File, Seek, Table};
    use sunlight_ipc::vfs_rpc::lifecycle::Caller;

    let namespace = namespace();
    let (authority, media, session) = device(true);
    let shared = namespace.shared();
    let attach = || {
        namespace.publish_device_attachment(
            namespace.stage_device_attachment(TARGET, authority.clone(), &session, &media).unwrap()
        ).unwrap()
    };
    let mut mounted = attach();
    let path = "/mnt/volume/KEEP.TXT";
    let caller = Caller { pid: 13, incarnation: 4, address_space_generation: 5 };
    let mut files = Table::<3, AttachmentDevice>::new();
    let mut open = |access| {
        let handle = shared.lock().open(path).unwrap();
        files.insert(caller, File::new(shared.clone(), handle), access).unwrap()
    };
    let first = open(Access::ReadWrite);
    let second = open(Access::Write);
    let read_only = open(Access::Read);
    assert_eq!(files.write_with_mode(caller, read_only, b"!", true), Err(FsError::PermissionDenied));
    assert_eq!(files.write_with_mode(caller, first, b"A", true), Ok(1));
    assert_eq!(files.write_with_mode(caller, second, b"BB", true), Ok(2));
    assert_eq!(files.seek(caller, first, Seek::Current(0)), Ok(10));
    assert_eq!(files.seek(caller, first, Seek::Start(0)), Ok(0));
    assert_eq!(files.write_with_mode(caller, first, b"C", true), Ok(1));
    assert_eq!(files.seek(caller, first, Seek::Current(0)), Ok(13));
    assert_eq!(files.sync(caller, first), Ok(()));
    files.clear();
    namespace.withdraw_device_attachment(&mut mounted).unwrap();
    let _remounted = attach();
    let mut filesystem = shared.lock();
    let handle = filesystem.open(path).unwrap();
    let mut contents = [0; 13];
    assert_eq!(filesystem.read(handle, 0, &mut contents), Ok(13));
    assert_eq!(&contents, b"untouchedABBC");
    filesystem.close(handle).unwrap();
}

#[test]
fn block_capable_runtime_shares_attachment_namespace() {
    use crate::{open::{Access, Seek}, runtime::Runtime};
    use sunlight_ipc::vfs_rpc::{
        lifecycle::Caller,
        retention::{wire, Scope},
    };

    let namespace = namespace();
    let (authority, media, session) = device(true);
    let registration = Registration {
        owner: EndpointOwner {
            endpoint: 7,
            pid: 12,
            incarnation: 2,
            address_space_generation: 3,
        },
        epoch: 11,
    };
    let scope = Scope {
        caller: Caller {
            pid: 13,
            incarnation: 4,
            address_space_generation: 5,
        },
        namespace_id: 1,
        namespace_generation: 1,
    };
    let mut runtime = Runtime::<1, 2, 4, AttachmentDevice>::new();
    runtime.bind(registration).unwrap();
    runtime
        .install(registration, scope, &namespace, "/", "/")
        .unwrap();
    let request = wire::PendingRetain::new(registration, scope, 1)
        .unwrap()
        .request()
        .encode()
        .unwrap();
    let wire::Frame::Retained(receipt) = runtime.request(registration, &request).unwrap() else {
        panic!("expected retained caller scope");
    };

    let mut attached = namespace
        .publish_device_attachment(
            namespace
                .stage_device_attachment(TARGET, authority.clone(), &session, &media)
                .unwrap(),
        )
        .unwrap();
    let view = namespace.caller_view("/", "/", ROOT).unwrap();
    assert_eq!(
        view.capacity("/mnt/volume/KEEP.TXT").unwrap().id,
        attached.id()
    );
    let token = runtime.open_file(
            registration,
            receipt,
            "/mnt/volume/KEEP.TXT",
            ROOT,
            Access::Read,
            || true
        ).unwrap();
    let alias = runtime.duplicate_file(registration, scope.caller, token).unwrap();
    let shared = namespace.shared();
    {
        let mut fs = shared.lock();
        assert_eq!(fs.unlink("/mnt/volume/KEEP.TXT"), Err(FsError::Busy));
        fs.rename("/mnt/volume/KEEP.TXT", "/mnt/volume/MOVED.TXT").unwrap();
        let handle = fs.create_file_exclusive("/other/data", 0, 0, 0o600).unwrap();
        fs.write(handle, 0, b"ordinary").unwrap();
        fs.close(handle).unwrap();
    }
    assert_eq!(runtime.seek_file(registration, scope.caller, alias, Seek::Start(2)), Ok(2));
    let mut part = [0; 3];
    assert_eq!(runtime.read_at_file(registration, scope.caller, token, 0, &mut part), Ok(3));
    assert_eq!(&part, b"unt");
    runtime.close_file(registration, scope.caller, token).unwrap();
    assert_eq!(runtime.read_file(registration, scope.caller, alias, &mut part), Ok(3));
    assert_eq!(&part, b"tou");
    runtime.close_file(registration, scope.caller, alias).unwrap();
    let token = runtime
        .open_file(registration, receipt, "/other/data", ROOT, Access::Read, || true)
        .unwrap();
    namespace.withdraw_device_attachment(&mut attached).unwrap();
    let mut bytes = [0; 8];
    assert_eq!(
        runtime.read_file(registration, scope.caller, token, &mut bytes),
        Ok(8)
    );
    assert_eq!(&bytes, b"ordinary");
    runtime
        .close_file(registration, scope.caller, token)
        .unwrap();
    vacant(&authority);
}

fn namespace() -> DirectoryNamespace<AttachmentDevice> {
    let mut fs = Vfs::new();
    fs.mount_tmpfs("/", Tmpfs::new(&[])).unwrap();
    fs.mkdir("/mnt", 0, 0, 0o755).unwrap();
    fs.mkdir(TARGET, 0, 0, 0o755).unwrap();
    fs.mkdir("/other", 0, 0, 0o755).unwrap();
    DirectoryNamespace::mounted_for_device(fs).unwrap()
}

fn device(valid: bool) -> (Arc<DeviceLease>, Media, Session) {
    let mut fixture = FatImageBuilder::new(1);
    fixture.add_file(fixture.root(), "KEEP.TXT", b"untouched");
    let mut image = fixture.build();
    if !valid {
        image[82] = 0;
    }
    let (device, media) = DeviceLease::disposable_image(
        image
            .chunks_exact(BLOCK_SIZE)
            .map(|sector| sector.try_into().unwrap())
            .collect(),
    )
    .unwrap();
    let session = device
        .bind_registration(Registration {
            owner: EndpointOwner {
                endpoint: 7,
                pid: 12,
                incarnation: 2,
                address_space_generation: 3,
            },
            epoch: 11,
        })
        .unwrap();
    (Arc::new(device), media, session)
}

fn vacant(device: &DeviceLease) {
    let settlement = device.snapshot();
    assert_eq!(settlement.status, Status::Vacant);
    assert!(settlement.lease.is_none());
    assert_eq!(settlement.outstanding, 0);
    assert_eq!(settlement.retained_data, 0);
    assert!(!settlement.flush_pending);
}

#[test]
fn two_authenticated_parents_keep_mounts_and_settlement_independent() {
    let namespace = namespace();
    let shared = namespace.shared();
    let second_target = "/mnt/second";
    let second_file = "/mnt/second/NEW.TXT";
    shared.lock().mkdir(second_target, 0, 0, 0o755).unwrap();
    let (first, first_media, first_session) = device(true);
    let (second, second_media, second_session) = device(true);
    let mut first_mount = namespace.publish_device_attachment(
        namespace.stage_device_attachment(TARGET, first.clone(), &first_session, &first_media).unwrap()
    ).unwrap();
    let mut second_mount = namespace.publish_device_attachment(
        namespace.stage_device_attachment(second_target, second.clone(), &second_session, &second_media).unwrap()
    ).unwrap();
    assert_ne!(first_mount.id(), second_mount.id());
    let first_lease = first.snapshot().lease.unwrap();
    let second_lease = second.snapshot().lease.unwrap();
    assert!(first.read_authenticated(&first_session, &second_lease, Extent {
        offset: 0, length: BLOCK_SIZE as u64,
    }).is_err());
    assert!(second.read_authenticated(&first_session, &second_lease, Extent {
        offset: 0, length: BLOCK_SIZE as u64,
    }).is_err());
    assert_eq!(first.snapshot().status, Status::Active);
    assert_eq!(second.snapshot().status, Status::Active);

    for (path, payload) in [(FILE, b"first!"), (second_file, b"second")] {
        let mut fs = shared.lock();
        let handle = fs.create_file_exclusive(path, 0, 0, 0o600).unwrap();
        assert_eq!(fs.write(handle, 0, payload).unwrap(), payload.len());
        fs.close(handle).unwrap();
    }
    namespace.withdraw_device_attachment(&mut first_mount).unwrap();
    vacant(&first);
    assert_eq!(second.snapshot().lease, Some(second_lease));
    assert!(matches!(shared.lock().open(FILE), Err(FsError::NotFound)));
    for (path, expected) in [(second_file, b"second"), (FILE, b"first!")] {
        if path == FILE {
            first_mount = namespace.publish_device_attachment(
                namespace.stage_device_attachment(TARGET, first.clone(), &first_session, &first_media).unwrap()
            ).unwrap();
            assert!(first.read_authenticated(&first_session, &first_lease, Extent {
                offset: 0, length: BLOCK_SIZE as u64,
            }).is_err());
        }
        let mut fs = shared.lock();
        let handle = fs.open(path).unwrap();
        let mut payload = [0; 6];
        assert_eq!(fs.read(handle, 0, &mut payload).unwrap(), payload.len());
        assert_eq!(&payload, expected);
        fs.close(handle).unwrap();
    }
    namespace.withdraw_device_attachment(&mut second_mount).unwrap();
    vacant(&second);
    assert_eq!(first.snapshot().status, Status::Active);
    namespace.withdraw_device_attachment(&mut first_mount).unwrap();
    vacant(&first);
}

#[test]
fn authenticated_fat_attachment_survives_reopen_and_fences_closing_views() {
    let namespace = namespace();
    let (device, media, session) = device(true);
    let shared = namespace.shared();
    let payload = b"leased bytes";
    let mut previous_id = 0;
    for cycle in 0..4 {
        let before = namespace.caller_view("/", "/", ROOT).unwrap();
        let staged = namespace
            .stage_device_attachment(TARGET, device.clone(), &session, &media)
            .unwrap();
        assert_eq!(before.snapshot().unwrap().rows().len(), 1);
        let mut attached = namespace.publish_device_attachment(staged).unwrap();
        assert!(attached.id() > previous_id);
        if previous_id != 0 {
            assert!(matches!(
                shared.lock().prepare_device_withdrawal(previous_id),
                Err(FsError::NotFound)
            ));
        }
        previous_id = attached.id();
        assert!(matches!(before.snapshot(), Err(Error::Stale)));
        let view = namespace.caller_view("/", "/", ROOT).unwrap();
        let rows = view.snapshot().unwrap();
        assert_eq!(rows.rows()[1].id, attached.id());
        assert_eq!(rows.rows()[1].mountpoint, TARGET);
        assert_eq!(before.capacity(TARGET), Err(Error::Stale));
        let capacity = view.capacity(TARGET).unwrap();
        assert_eq!(capacity.id, rows.rows()[1].id);
        assert_eq!(view.capacity("/mnt/volume/keep.txt"), Ok(capacity));
        assert_eq!(
            view.capacity("/mnt/volume/absent/.."),
            Err(FsError::NotFound.into())
        );
        let root_capacity = view.capacity("/other").unwrap();
        assert_eq!(root_capacity.id, rows.rows()[0].id);
        assert!(!root_capacity.fat);
        assert!(capacity.fat);
        assert_eq!(
            namespace
                .caller_view("/other", "/other", ROOT)
                .unwrap()
                .capacity("../mnt/volume"),
            Err(FsError::NotFound.into())
        );
        assert_eq!(
            namespace
                .caller_view("/other", "/other", ROOT)
                .unwrap()
                .snapshot()
                .unwrap()
                .rows()
                .len(),
            1
        );
        let handle = {
            let mut fs = shared.lock();
            let keep = fs.open("/mnt/volume/KEEP.TXT").unwrap();
            let mut original = [0; 9];
            assert_eq!(fs.read(keep, 0, &mut original).unwrap(), original.len());
            assert_eq!(&original, b"untouched");
            fs.close(keep).unwrap();
            let handle = if cycle == 0 {
                let handle = fs.create_file_exclusive(FILE, 0, 0, 0o644).unwrap();
                assert_eq!(fs.write(handle, 0, payload).unwrap(), payload.len());
                handle
            } else {
                fs.open(FILE).unwrap()
            };
            assert_eq!(fs.stat(FILE).unwrap().size as usize, payload.len());
            handle
        };
        let after = view.capacity(FILE).unwrap();
        assert_eq!(after.id, capacity.id);
        assert_eq!(after.free, capacity.free - u32::from(cycle == 0));
        assert_eq!(
            namespace.withdraw_device_attachment(&mut attached),
            Err(FsError::Busy.into())
        );
        assert_eq!(
            rows.install(|_| panic!("stale snapshot")),
            Err(Error::Stale)
        );
        assert_eq!(view.capacity(FILE), Err(Error::Stale));
        assert_eq!(
            namespace
                .caller_view("/", "/", ROOT)
                .unwrap()
                .capacity(FILE),
            Err(FsError::Busy.into())
        );
        assert_eq!(
            namespace
                .caller_view("/", "/", ROOT)
                .unwrap()
                .snapshot()
                .unwrap()
                .rows()
                .len(),
            1
        );
        {
            let mut fs = shared.lock();
            assert_eq!(fs.open(FILE), Err(FsError::Busy));
            let mut bytes = [0; 5];
            assert_eq!(fs.read(handle, 2, &mut bytes).unwrap(), bytes.len());
            assert_eq!(&bytes, &payload[2..7]);
            fs.close(handle).unwrap();
        }
        namespace.withdraw_device_attachment(&mut attached).unwrap();
        vacant(&device);
        assert_eq!(
            namespace
                .caller_view("/", "/", ROOT)
                .unwrap()
                .snapshot()
                .unwrap()
                .rows()
                .len(),
            1
        );
    }
}

#[test]
fn authenticated_fat_attachment_compensates_probe_and_publication_failures() {
    let namespace = namespace();
    let initial = namespace.shared().lock().topology_revision();
    let (invalid, media, session) = device(false);
    assert!(matches!(
        namespace.stage_device_attachment(TARGET, invalid.clone(), &session, &media),
        Err(Error::Filesystem(FsError::Io))
    ));
    vacant(&invalid);
    assert_eq!(namespace.shared().lock().topology_revision(), initial);

    let (valid, media, session) = device(true);
    let staged = namespace
        .stage_device_attachment(TARGET, valid.clone(), &session, &media)
        .unwrap();
    valid.withdraw_registration(&session).unwrap();
    assert!(matches!(
        namespace.publish_device_attachment(staged),
        Err(Error::Lease(crate::device_lease::Error::Unauthorized))
    ));
    vacant(&valid);
    assert_eq!(namespace.shared().lock().topology_revision(), initial);

    let (valid, media, session) = device(true);
    let staged = namespace
        .stage_device_attachment(TARGET, valid.clone(), &session, &media)
        .unwrap();
    let other = namespace.stage_attachment(TARGET, Tmpfs::new(&[])).unwrap();
    let other_id = namespace.publish_attachment(other).unwrap();
    assert!(matches!(
        namespace.publish_device_attachment(staged),
        Err(Error::Stale)
    ));
    vacant(&valid);
    assert_eq!(namespace.shared().lock().topology_revision(), initial + 1);
    namespace.withdraw_attachment(other_id).unwrap();
}

#[test]
fn compensated_publication_preserves_an_unrelated_committed_mount() {
    const OTHER: &str = "/mnt/other";
    let namespace = namespace();
    let shared = namespace.shared();
    shared.lock().mkdir(OTHER, 0, 0, 0o755).unwrap();
    let (first, first_media, first_session) = device(true);
    let mut attached = namespace
        .publish_device_attachment(
            namespace
                .stage_device_attachment(TARGET, first.clone(), &first_session, &first_media)
                .unwrap(),
        )
        .unwrap();
    let lease = first.snapshot().lease.unwrap().generation();

    let (second, second_media, second_session) = device(true);
    let staged = namespace
        .stage_device_attachment(OTHER, second.clone(), &second_session, &second_media)
        .unwrap();
    let conflict = namespace
        .publish_attachment(namespace.stage_attachment(OTHER, Tmpfs::new(&[])).unwrap())
        .unwrap();
    assert!(matches!(
        namespace.publish_device_attachment(staged),
        Err(Error::Stale)
    ));
    vacant(&second);
    assert_eq!(first.snapshot().lease.unwrap().generation(), lease);
    let observed = namespace.caller_view("/", "/", ROOT).unwrap();
    assert_eq!(observed.capacity("/mnt/volume/KEEP.TXT").unwrap().id, attached.id());

    namespace.withdraw_attachment(conflict).unwrap();
    namespace.withdraw_device_attachment(&mut attached).unwrap();
    vacant(&first);
}

#[test]
fn authenticated_fat_attachment_fences_unsettled_withdrawal() {
    let namespace = namespace();
    let (device, media, session) = device(true);
    let staged = namespace
        .stage_device_attachment(TARGET, device.clone(), &session, &media)
        .unwrap();
    let mut attached = namespace.publish_device_attachment(staged).unwrap();
    let lease = device.snapshot().lease.unwrap();
    let retained = device
        .read_authenticated(
            &session,
            &lease,
            Extent {
                offset: 0,
                length: BLOCK_SIZE as u64,
            },
        )
        .unwrap();
    assert_eq!(
        namespace.withdraw_device_attachment(&mut attached),
        Err(FsError::Io.into())
    );
    assert!(matches!(device.snapshot().status, Status::Fenced(_)));
    assert_eq!(device.snapshot().retained_data, 1);
    assert_eq!(
        namespace.shared().lock().mount_info(1).unwrap().id,
        attached.id()
    );
    assert!(matches!(
        device.complete(&retained, Outcome::Success),
        Ok(Completion::Read(_))
    ));
    assert_eq!(device.snapshot().retained_data, 0);
    assert!(matches!(device.snapshot().status, Status::Fenced(_)));
}

#[test]
fn split_withdrawal_keeps_topology_available_and_rejects_duplicate_work() {
    let namespace = namespace();
    let (authority, media, session) = device(true);
    let mut attached = namespace
        .publish_device_attachment(
            namespace
                .stage_device_attachment(TARGET, authority.clone(), &session, &media)
                .unwrap(),
        )
        .unwrap();
    let id = attached.id();
    let shared = namespace.shared();
    let mut reached_sync = false;
    namespace
        .withdraw_device_attachment_with(&mut attached, |work| {
            reached_sync = true;
            {
                let mut topology = shared.try_lock().expect("writeback holds topology");
                assert_eq!(topology.stat(TARGET).unwrap_err(), FsError::Busy);
                assert!(matches!(
                    topology.prepare_device_withdrawal(id),
                    Err(FsError::Busy)
                ));
                assert_eq!(
                    topology.validate_tmpfs_attachment(TARGET).unwrap_err(),
                    FsError::AlreadyExists
                );
                assert_eq!(topology.finish_device_withdrawal(work), Err(FsError::Busy));
            }
            assert!(authority.snapshot().lease.is_some());
            work.synchronize()
        })
        .unwrap();
    assert!(reached_sync);
    assert_eq!(shared.lock().open_handle_count(), 0);
    assert_eq!(
        namespace.withdraw_device_attachment(&mut attached),
        Err(Error::Stale)
    );
    vacant(&authority);
}

pub(crate) fn denied_fat_fixture() -> (
    DirectoryNamespace<AttachmentDevice>,
    DeviceAttachment,
    Arc<DeviceLease>,
) {
    let namespace = namespace();
    let (authority, media, session) = device(true);
    let mut staged = namespace
        .stage_device_attachment(TARGET, authority.clone(), &session, &media)
        .unwrap();
    staged.backend.deny_mutations();
    let mounted = namespace.publish_device_attachment(staged).unwrap();
    (namespace, mounted, authority)
}

#[test]
fn removable_policy_follows_the_attachment_through_last_close() {
    use crate::open::{Access, Seek, Table};
    use sunlight_fs::vfs::OpenOptions;
    use sunlight_ipc::vfs_rpc::lifecycle::Caller;

    let (namespace, mut mounted, authority) = denied_fat_fixture();
    let pair = namespace.pin("/", "/").unwrap();
    let path = "/mnt/volume/KEEP.TXT";
    let open = |path, caller, options| {
        pair.open_file(
            path, caller, options, false, false, false, false, false, None,
        )
    };
    let user = Credential {
        uid: 1001,
        gid: 1001,
    };
    let rw = OpenOptions {
        read: true,
        write: true,
        ..Default::default()
    };
    for (target, truncate) in [(path, true), (FILE, false)] {
        let options = OpenOptions {
            create_mode: Some(0o644),
            exclusive: !truncate,
            truncate,
            ..rw
        };
        assert!(matches!(
            open(target, ROOT, options),
            Err(FsError::ReadOnlyFilesystem)
        ));
        assert!(matches!(
            open(target, user, options),
            Err(FsError::PermissionDenied)
        ));
    }
    assert!(matches!(
        open(path, user, rw),
        Err(FsError::PermissionDenied)
    ));
    let caller = Caller {
        pid: 13,
        incarnation: 4,
        address_space_generation: 5,
    };
    let peer = Caller {
        incarnation: 6,
        ..caller
    };
    let mut files = Table::<3, AttachmentDevice>::new();
    let wo = open(path, ROOT, OpenOptions { read: false, ..rw }).unwrap();
    let writer = files.insert(caller, wo, Access::Write).unwrap();
    assert_eq!(
        files.write(caller, writer, b"x"),
        Err(FsError::PermissionDenied)
    );
    files.close(caller, writer).unwrap();
    let token = files
        .insert(caller, open(path, ROOT, rw).unwrap(), Access::ReadWrite)
        .unwrap();
    let alias = files.duplicate(caller, token).unwrap();
    files.transfer(caller, alias, peer).unwrap();
    assert_eq!(files.write(caller, token, b""), Ok(0));
    assert_eq!(
        files.write(caller, token, b"x"),
        Err(FsError::PermissionDenied)
    );
    assert_eq!(
        files.write_with_mode(peer, alias, b"x", true),
        Err(FsError::PermissionDenied)
    );
    assert_eq!(files.seek(caller, token, Seek::Current(0)), Ok(0));
    let mut bytes = [0; 10];
    assert_eq!(files.read(caller, token, &mut bytes), Ok(9));
    assert_eq!(&bytes[..9], b"untouched");
    files.retire_caller(caller);
    assert_eq!(
        files.write(peer, alias, b"x"),
        Err(FsError::PermissionDenied)
    );
    assert_eq!(files.truncate(peer, alias), Err(FsError::PermissionDenied));
    assert_eq!(files.seek(peer, alias, Seek::Current(0)), Ok(9));
    assert_eq!(files.stat(peer, alias).unwrap().size, 9);
    assert!(matches!(pair.stat(FILE, ROOT), Err(FsError::NotFound)));
    assert_eq!(
        namespace.withdraw_device_attachment(&mut mounted),
        Err(FsError::Busy.into())
    );
    files.close(peer, alias).unwrap();
    namespace.withdraw_device_attachment(&mut mounted).unwrap();
    vacant(&authority);
}
