use super::control::Control;
use super::*;
use crate::open::Access;
use sunlight_fs::Credential;
use sunlight_ipc::vfs_rpc::{file_transport as api, retention::wire};
const OWNER: Credential = Credential { uid: 42, gid: 43 };

struct Channel {
    current: Option<[u8; api::FRAME_BYTES]>,
    replies: usize,
}
impl Control for Channel {
    fn snapshot(&mut self) -> Option<Registration> {
        None
    }
    fn status(&mut self, _: u64) -> Result<(Registration, bool), ()> {
        Err(())
    }
    fn next(&mut self, _: u64) -> Result<Option<[u8; wire::FRAME_BYTES]>, ()> {
        Ok(None)
    }
    fn reply(&mut self, _: u64, _: &[u8; wire::FRAME_BYTES]) -> bool {
        false
    }
    fn validate_open(&mut self, _: u64, bytes: &[u8; api::FRAME_BYTES]) -> bool {
        self.current.as_ref() == Some(bytes)
    }
    fn file_next(&mut self, _: u64) -> Result<Option<[u8; api::FRAME_BYTES]>, ()> {
        Ok(self.current)
    }
    fn file_reply(&mut self, _: u64, _: &[u8; api::FRAME_BYTES]) -> bool {
        self.replies += 1;
        true
    }
}

fn fixture<const N: usize>() -> (Runtime<2, N, 2>, Channel, Receipt) {
    let mut fs = sunlight_fs::Vfs::new();
    fs.mount_tmpfs("/", Tmpfs::new(&[])).unwrap();
    fs.mkdir("/jail", 42, 43, 0o755).unwrap();
    fs.mkdir("/jail/cwd", 42, 43, 0o755).unwrap();
    let h = fs
        .create_file_exclusive("/jail/cwd/data", 42, 43, 0o600)
        .unwrap();
    fs.write(h, 0, b"abcdef").unwrap();
    fs.close(h).unwrap();
    let namespace = DirectoryNamespace::mounted(fs).unwrap();
    let mut runtime = Runtime::new();
    runtime.bind(registration()).unwrap();
    runtime
        .install(registration(), scope(), &namespace, "/jail", "/jail/cwd")
        .unwrap();
    let receipt = acquire(&mut runtime, registration(), scope(), 1);
    let channel = Channel {
        current: None,
        replies: 0,
    };
    (runtime, channel, receipt)
}

fn request(op: u64, token: u64, arg0: u64, arg1: u64, payload: &[u8]) -> api::Request<'_> {
    api::Request {
        registration: registration(),
        caller: scope().caller,
        request_id: 1,
        op,
        token,
        arg0,
        arg1,
        length: payload.len(),
        namespace_id: scope().namespace_id,
        namespace_generation: scope().namespace_generation,
        receipt_id: 1,
        receipt_generation: 1,
        directory_generation: 0,
        uid: OWNER.uid,
        gid: OWNER.gid,
        payload,
    }
}

fn io(op: u64, token: u64, arg0: u64, arg1: u64, payload: &[u8]) -> api::Request<'_> {
    api::Request {
        namespace_id: 0,
        namespace_generation: 0,
        receipt_id: 0,
        receipt_generation: 0,
        directory_generation: 0,
        uid: 0,
        gid: 0,
        ..request(op, token, arg0, arg1, payload)
    }
}

/// Owned view of one dispatched reply, so tests never borrow a transient frame.
struct Reply {
    errno: u64,
    result0: u64,
    payload: alloc::vec::Vec<u8>,
}

fn drive<const N: usize, D: BlockDevice>(
    runtime: &mut Runtime<2, N, 2, D>,
    channel: &mut Channel,
    request: api::Request<'_>,
) -> Reply {
    let bytes = request.encode().unwrap();
    channel.current = Some(bytes);
    let reply = runtime
        .file_request(channel, registration(), &bytes)
        .unwrap();
    let reply = api::Reply::decode(&reply).unwrap();
    Reply {
        errno: reply.errno,
        result0: reply.result0,
        payload: reply.payload.to_vec(),
    }
}

#[test]
fn runtime_publication_requires_owner_and_commit_authority() {
    let (mut runtime, _, receipt) = fixture::<4>();
    let registration = registration();
    let caller = scope().caller;
    let token = runtime
        .open_file(registration, receipt, "data", OWNER, Access::ReadWrite, || true)
        .unwrap();
    let other = Caller { incarnation: caller.incarnation + 1, ..caller };
    let source = "/jail/cwd/data";
    let destination = "/jail/cwd/runtime";
    assert!(matches!(
        runtime.publish_runtime(registration, other, token, source, destination, || {
            panic!("a foreign descriptor must not reach commit")
        }),
        Err(Error::Filesystem(sunlight_fs::FsError::BadHandle))
    ));
    assert!(matches!(
        runtime.publish_runtime(registration, caller, token, source, destination, || false),
        Err(Error::Filesystem(sunlight_fs::FsError::OperationNotPermitted))
    ));
    runtime
        .publish_runtime(registration, caller, token, source, destination, || true)
        .unwrap();
    assert!(matches!(
        runtime.open_file(registration, receipt, "runtime", OWNER, Access::Write, || true),
        Err(Error::Filesystem(sunlight_fs::FsError::ReadOnlyFilesystem))
    ));
    let reader = runtime
        .open_file(registration, receipt, "runtime", OWNER, Access::Read, || true)
        .unwrap();
    runtime.retire_runtime(registration, caller, token, destination, || true).unwrap();
    let mut bytes = [0; 6];
    assert_eq!(runtime.read_file(registration, caller, reader, &mut bytes).unwrap(), 6);
    assert_eq!(&bytes, b"abcdef");
    runtime.close_file(registration, caller, token).unwrap();
    runtime.close_file(registration, caller, reader).unwrap();
}

#[test]
fn copied_tmpfs_append_uses_live_eof_for_independent_writers() {
    let (mut runtime, mut channel, _) = fixture::<4>();
    let mut open = |runtime: &mut Runtime<2, 4, 2>| {
        let reply = drive(runtime, &mut channel,
            request(api::OPEN, 0, api::ACCESS_READ | api::ACCESS_WRITE, 0, b"data"));
        assert_eq!(reply.errno, 0);
        reply.result0
    };
    let first = open(&mut runtime);
    let second = open(&mut runtime);
    let alias = runtime.duplicate_file(registration(), scope().caller, first).unwrap();
    let mut send = |op, token, arg0, arg1, payload| {
        let reply = drive(&mut runtime, &mut channel, io(op, token, arg0, arg1, payload));
        assert_eq!(reply.errno, 0);
        reply
    };
    assert_eq!(send(api::WRITE, first, api::WRITE_APPEND, 0, b"A").result0, 1);
    assert_eq!(send(api::WRITE, second, api::WRITE_APPEND, 0, b"BB").result0, 2);
    assert_eq!(send(api::SEEK, alias, api::SEEK_CURRENT, 0, b"").result0, 7);
    assert_eq!(send(api::SEEK, alias, api::SEEK_START, 1, b"").result0, 1);
    assert_eq!(send(api::WRITE, first, api::WRITE_APPEND, 0, b"C").result0, 1);
    assert_eq!(send(api::SEEK, alias, api::SEEK_CURRENT, 0, b"").result0, 10);
    send(api::SEEK, second, api::SEEK_START, 0, b"");
    assert_eq!(send(api::READ, second, 0, 16, b"").payload, b"abcdefABBC");
}

#[test]
fn copied_open_read_write_seek_stat_dup_and_close_share_one_description() {
    let (mut rt, mut channel, _receipt) = fixture::<4>();
    let open = drive(
        &mut rt,
        &mut channel,
        request(
            api::OPEN,
            0,
            api::ACCESS_READ | api::ACCESS_WRITE,
            0,
            b"data",
        ),
    );
    assert_eq!(open.errno, 0);
    let token = open.result0;
    assert_ne!(token, 0);
    assert_eq!(channel.replies, 0);

    let read = drive(&mut rt, &mut channel, io(api::READ, token, 0, 2, &[]));
    assert_eq!((read.errno, read.result0), (0, 2));
    assert_eq!(read.payload.as_slice(), b"ab");

    let dup = drive(&mut rt, &mut channel, io(api::DUP, token, 0, 0, &[]));
    assert_eq!(dup.errno, 0);
    assert_ne!(dup.result0, token);

    // Duplicates share the offset: the second read continues at 2.
    let read = drive(&mut rt, &mut channel, io(api::READ, dup.result0, 0, 2, &[]));
    assert_eq!((read.errno, read.result0), (0, 2));
    assert_eq!(read.payload.as_slice(), b"cd");

    let seek = drive(
        &mut rt,
        &mut channel,
        io(api::SEEK, token, api::SEEK_END, (-2i64) as u64, &[]),
    );
    assert_eq!((seek.errno, seek.result0), (0, 4));

    let write = drive(&mut rt, &mut channel, io(api::WRITE, token, 0, 0, b"XY"));
    assert_eq!((write.errno, write.result0), (0, 2));

    let stat = drive(&mut rt, &mut channel, io(api::STAT, token, 0, 0, &[]));
    assert_eq!(stat.errno, 0);
    assert_eq!(stat.payload.len(), api::STAT_BYTES);
    assert_eq!(&stat.payload[..8], &6u64.to_le_bytes());

    let close = drive(&mut rt, &mut channel, io(api::CLOSE, token, 0, 0, &[]));
    assert_eq!((close.errno, close.result0), (0, 0));
    // The description stays open through the duplicate; the offset is shared.
    let read = drive(&mut rt, &mut channel, io(api::READ, dup.result0, 0, 2, &[]));
    assert_eq!(read.errno, 0);
    let close = drive(
        &mut rt,
        &mut channel,
        io(api::CLOSE, dup.result0, 0, 0, &[]),
    );
    assert_eq!((close.errno, close.result0), (0, 0));
    let stale = drive(&mut rt, &mut channel, io(api::STAT, token, 0, 0, &[]));
    assert_eq!(stale.errno, 9);
}

#[test]
fn copied_channel_rejects_foreign_registration_and_access_mode() {
    let (mut rt, mut channel, _) = fixture::<4>();
    let open = drive(
        &mut rt,
        &mut channel,
        request(api::OPEN, 0, api::ACCESS_READ, 0, b"data"),
    );
    let token = open.result0;
    let write = drive(&mut rt, &mut channel, io(api::WRITE, token, 0, 0, b"x"));
    assert_eq!(write.errno, 13);
    let read = drive(&mut rt, &mut channel, io(api::READ, token, 0, 16, &[]));
    assert_eq!(read.errno, 0);

    let mut foreign = io(api::STAT, token, 0, 0, &[]);
    foreign.registration = Registration {
        epoch: foreign.registration.epoch + 1,
        ..foreign.registration
    };
    let bytes = foreign.encode().unwrap();
    channel.current = Some(bytes);
    assert!(rt
        .file_request(&mut channel, registration(), &bytes)
        .is_none());

    let mut wrong_receipt = request(api::OPEN, 0, api::ACCESS_READ, 0, b"data");
    wrong_receipt.receipt_id = 99;
    let bytes = wrong_receipt.encode().unwrap();
    channel.current = Some(bytes);
    let reply = rt
        .file_request(&mut channel, registration(), &bytes)
        .unwrap();
    assert_eq!(api::Reply::decode(&reply).unwrap().errno, 5);
}

fn open_read_only<const N: usize>(runtime: &mut Runtime<2, N, 2>, receipt: Receipt) -> u64 {
    runtime
        .open_file(registration(), receipt, "data", OWNER, Access::Read, || {
            true
        })
        .unwrap()
}

#[test]
fn copied_teardown_preserves_descriptions_like_local_owner_operations() {
    let (mut rt, mut channel, receipt) = fixture::<4>();
    let token = open_read_only(&mut rt, receipt);
    let read = drive(&mut rt, &mut channel, io(api::READ, token, 0, 1, &[]));
    assert_eq!(read.errno, 0);
    let bytes = io(api::STAT, token, 0, 0, &[]).encode().unwrap();
    channel.current = Some(bytes);
    rt.retire_caller(scope().caller);
    let reply = rt
        .file_request(&mut channel, registration(), &bytes)
        .unwrap();
    assert_eq!(api::Reply::decode(&reply).unwrap().errno, 0);
    rt.retire_file_owner(scope().caller);
    let reply = rt
        .file_request(&mut channel, registration(), &bytes)
        .unwrap();
    assert_eq!(api::Reply::decode(&reply).unwrap().errno, 9);
}

#[test]
fn transfer_rekeys_one_description_and_survives_old_owner_teardown() {
    let (mut rt, mut channel, receipt) = fixture::<4>();
    let token = open_read_only(&mut rt, receipt);
    let read = drive(&mut rt, &mut channel, io(api::READ, token, 0, 1, &[]));
    assert_eq!((read.errno, read.result0), (0, 1));

    let new_owner = sunlight_ipc::vfs_rpc::lifecycle::Caller {
        pid: scope().caller.pid,
        incarnation: scope().caller.incarnation,
        address_space_generation: scope().caller.address_space_generation + 1,
    };
    let payload = api::encode_caller(new_owner);
    let transfer = api::Request {
        request_id: 2,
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
        ..request(api::TRANSFER, token, 0, 0, &payload)
    };
    let transferred = drive(&mut rt, &mut channel, transfer);
    assert_eq!((transferred.errno, transferred.result0), (0, token));

    // The old owner no longer names the description.
    let stale = drive(&mut rt, &mut channel, io(api::STAT, token, 0, 0, &[]));
    assert_eq!(stale.errno, 9);

    // The replacement owner continues at the shared offset.
    let mut next = io(api::READ, token, 0, 1, &[]);
    next.caller = new_owner;
    let read = drive(&mut rt, &mut channel, next);
    assert_eq!((read.errno, read.result0), (0, 1));
    assert_eq!(read.payload.as_slice(), b"b");

    // Old-owner teardown cannot close a transferred description.
    rt.retire_file_owner(scope().caller);
    let mut stat = io(api::STAT, token, 0, 0, &[]);
    stat.caller = new_owner;
    let stat = drive(&mut rt, &mut channel, stat);
    assert_eq!(stat.errno, 0);
}

#[cfg(feature = "vfs-c2e-candidate")]
#[test]
fn copied_downloads_mutations_require_a_live_directory_description() {
    let mut fs: sunlight_fs::Vfs = sunlight_fs::Vfs::new();
    const SEED: &[sunlight_fs::RamEntry] = &[
        sunlight_fs::RamEntry::dir("/root", 0, 0, 0o40700),
        sunlight_fs::RamEntry::dir("/root/Downloads", 0, 0, 0o40700),
    ];
    fs.mount_tmpfs("/", Tmpfs::new(SEED)).unwrap();
    fs.mount_service_downloads().unwrap();
    let namespace = DirectoryNamespace::mounted(fs).unwrap();
    let mut rt = Runtime::<2, 4, 2>::new();
    rt.bind(registration()).unwrap();
    rt.install(registration(), scope(), &namespace, "/", "/").unwrap();
    acquire(&mut rt, registration(), scope(), 1);
    let mut channel = Channel { current: None, replies: 0 };
    let root_request = |op, token, arg0, arg1, payload| api::Request {
        uid: 0,
        gid: 0,
        ..request(op, token, arg0, arg1, payload)
    };
    let baseline = namespace.shared().lock().open_handle_count();
    let opened = drive(&mut rt, &mut channel, root_request(
        api::OPEN, 0, api::ACCESS_READ | api::OPEN_DIRECTORY, 0, b"/root/Downloads",
    ));
    assert_eq!(opened.errno, 0);
    let directory = opened.result0;
    assert_eq!(drive(&mut rt, &mut channel, root_request(
        api::MKDIR, directory, 0o700, 0, b"subdir",
    )).errno, 0);
    let file = drive(&mut rt, &mut channel, root_request(
        api::OPEN, directory, api::ACCESS_WRITE | api::OPEN_CREATE, 0o600, b"subdir/old",
    ));
    assert_eq!(file.errno, 0);
    assert_eq!(drive(&mut rt, &mut channel, root_request(
        api::MKDIR, file.result0, 0o700, 0, b"denied",
    )).errno, 20);
    assert_eq!(drive(&mut rt, &mut channel, io(api::CLOSE, file.result0, 0, 0, b"")).errno, 0);
    let target = drive(&mut rt, &mut channel, root_request(
        api::OPEN, directory, api::ACCESS_READ | api::OPEN_DIRECTORY, 0, b"subdir",
    ));
    assert_eq!(target.errno, 0);
    let stale = drive(&mut rt, &mut channel, root_request(
        api::OPEN, directory, api::ACCESS_READ | api::OPEN_DIRECTORY, 0, b"subdir",
    ));
    assert_eq!(stale.errno, 0);
    assert_eq!(drive(&mut rt, &mut channel, io(api::CLOSE, stale.result0, 0, 0, b"")).errno, 0);
    assert_eq!(drive(&mut rt, &mut channel, root_request(
        api::RENAME, directory, stale.result0, api::RENAME_DISTINCT_DIRS, b"subdir/old\0new",
    )).errno, 9);
    assert_eq!(drive(&mut rt, &mut channel, root_request(
        api::STAT_AT, target.result0, 0, 0, b"old",
    )).errno, 0);
    assert_eq!(drive(&mut rt, &mut channel, root_request(
        api::RENAME, directory, target.result0, api::RENAME_DISTINCT_DIRS, b"subdir/old\0new",
    )).errno, 0);
    assert_eq!(drive(&mut rt, &mut channel, root_request(
        api::RENAME, target.result0, directory, api::RENAME_DISTINCT_DIRS, b"new\0../escaped",
    )).errno, 18);
    let stat = drive(&mut rt, &mut channel, root_request(
        api::STAT_AT, target.result0, 0, 0, b"./new",
    ));
    assert_eq!(stat.errno, 0);
    assert_eq!(stat.payload[18], 1);
    assert_eq!(drive(&mut rt, &mut channel, root_request(
        api::UNLINK, target.result0, 0, 0, b"new",
    )).errno, 0);
    assert_eq!(drive(&mut rt, &mut channel, io(api::CLOSE, target.result0, 0, 0, b"")).errno, 0);
    assert_eq!(drive(&mut rt, &mut channel, io(api::CLOSE, directory, 0, 0, b"")).errno, 0);
    assert_eq!(drive(&mut rt, &mut channel, root_request(
        api::MKDIR, directory, 0o700, 0, b"stale",
    )).errno, 9);
    assert_eq!(namespace.shared().lock().open_handle_count(), baseline);
}

#[cfg(all(feature = "vfs-c2e-candidate", feature = "vfs-c2i1-candidate"))]
#[test]
fn ordinary_copied_directory_open_resolves_outside_downloads() {
    let mut fs: sunlight_fs::Vfs = sunlight_fs::Vfs::new();
    fs.mount_tmpfs("/", Tmpfs::new(&[])).unwrap();
    fs.mkdir("/config", 0, 0, 0o755).unwrap();
    let namespace = DirectoryNamespace::mounted(fs).unwrap();
    let mut rt = Runtime::<2, 4, 2>::new();
    rt.bind(registration()).unwrap();
    rt.install(registration(), scope(), &namespace, "/", "/").unwrap();
    acquire(&mut rt, registration(), scope(), 1);
    let baseline = namespace.shared().lock().open_handle_count();
    let mut channel = Channel { current: None, replies: 0 };
    let flags = api::ACCESS_READ | api::OPEN_DIRECTORY;
    assert_eq!(drive(&mut rt, &mut channel, request(
        api::OPEN, 0, flags, 0, b"/config/missing",
    )).errno, 2);
    let opened = drive(&mut rt, &mut channel, request(
        api::OPEN, 0, flags, 0, b"/config",
    ));
    assert_eq!(opened.errno, 0);
    assert_eq!(drive(&mut rt, &mut channel, io(
        api::CLOSE, opened.result0, 0, 0, b"",
    )).errno, 0);
    assert_eq!(namespace.shared().lock().open_handle_count(), baseline);
}

#[cfg(all(feature = "vfs-c2e-candidate", feature = "vfs-c2i1-candidate"))]
#[test]
fn copied_directory_cursor_survives_rename_and_is_shared_by_duplicates() {
    let mut fs: sunlight_fs::Vfs = sunlight_fs::Vfs::new();
    fs.mount_tmpfs("/", Tmpfs::new(&[])).unwrap();
    fs.mkdir("/listing", 0, 0, 0o755).unwrap();
    let name = "abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789ab";
    let file_path = alloc::format!("/listing/{name}");
    let handle = fs.create_file(&file_path, 0, 0, 0o644).unwrap();
    fs.close(handle).unwrap();
    fs.mkdir("/listing/sub", 0, 0, 0o755).unwrap();
    let namespace = DirectoryNamespace::mounted(fs).unwrap();
    let mut runtime = Runtime::<2, 4, 2>::new();
    runtime.bind(registration()).unwrap();
    runtime.install(registration(), scope(), &namespace, "/", "/").unwrap();
    acquire(&mut runtime, registration(), scope(), 1);
    let baseline = namespace.shared().lock().open_handle_count();
    let mut channel = Channel { current: None, replies: 0 };
    let mut call = |request| drive(&mut runtime, &mut channel, request);
    let flags = api::ACCESS_READ | api::OPEN_DIRECTORY;
    let opened = call(request(api::OPEN, 0, flags, 0, b"/listing"));
    assert_eq!(opened.errno, 0);
    let token = opened.result0;
    let duplicate = call(io(api::DUP, token, 0, 0, b"")).result0;
    namespace.shared().lock().rename("/listing", "/moved").unwrap();
    namespace.shared().lock().mkdir("/listing", 0, 0, 0o755).unwrap();
    let read = |token, budget| io(api::READ_DIRECTORY_FD, token, 0, budget, b"");
    assert_eq!(call(read(token, 23)).errno, 22);
    let expected = [(name.as_bytes(), 1), (b"sub".as_slice(), 2)];
    for (index, (name, kind)) in expected.into_iter().enumerate() {
        let result = call(read(
            if index == 0 { duplicate } else { token },
            api::directory_record_len(name.len()) as u64,
        ));
        assert_eq!(result.errno, 0);
        let row = api::directory_records(&result.payload).next().unwrap().unwrap();
        assert_ne!(row[..8], [0; 8]);
        assert_eq!(row[8..16], ((index + 1) as u64).to_le_bytes());
        assert_eq!(row[18], kind);
        assert_eq!(&row[20..20 + name.len()], name);
    }
    for descriptor in [token, duplicate] {
        let end = call(read(descriptor, 4096));
        assert_eq!((end.errno, end.result0), (0, 0));
        assert_eq!(call(io(api::CLOSE, descriptor, 0, 0, b"")).errno, 0);
        assert_eq!(call(read(descriptor, 4096)).errno, 9);
    }
    let empty = call(request(api::OPEN, 0, flags, 0, b"/listing")).result0;
    let end = call(read(empty, 4096));
    assert_eq!((end.errno, end.result0), (0, 0));
    assert_eq!(call(io(api::CLOSE, empty, 0, 0, b"")).errno, 0);
    let regular = call(request(api::OPEN, 0, api::ACCESS_READ, 0,
        b"/moved/sub/../abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789ab"));
    assert_eq!(regular.errno, 0);
    assert_eq!(call(read(regular.result0, 4096)).errno, 20);
    assert_eq!(call(io(api::CLOSE, regular.result0, 0, 0, b"")).errno, 0);
    assert_eq!(namespace.shared().lock().open_handle_count(), baseline);
}

#[test]
fn boot_root_seed_precedes_registration_and_writable_service_publication() {
    use crate::boot_root::{read_seed_file, BootRoot};
    use sunlight_fs::{Vfs, INITRAMFS};

    let mut vfs = Vfs::new();
    BootRoot::Writable.mount(&mut vfs, INITRAMFS).unwrap();
    let mut bytes = [0; 256];
    let count = read_seed_file(INITRAMFS, "/etc/resolv.conf", &mut bytes);
    assert!(core::str::from_utf8(&bytes[..count])
        .unwrap()
        .contains("nameserver 208.67.222.222"));
    let count = read_seed_file(INITRAMFS, "/etc/passwd", &mut bytes);
    assert_eq!(sunlight_fs::parse_passwd(&bytes[..count]).1, 2);
    let count = read_seed_file(INITRAMFS, "/etc/group", &mut bytes);
    assert_eq!(sunlight_fs::parse_group(&bytes[..count]).1, 7);
    let count = read_seed_file(INITRAMFS, "/etc/fstab", &mut bytes);
    assert!(count > 0);
    assert_eq!(vfs.open_handle_count(), 0);

    let namespace = DirectoryNamespace::mounted(vfs).unwrap();
    let shared = namespace.shared();
    let r = registration();
    let s = scope();
    let mut runtime = Runtime::<2, 2, 2>::new();
    assert_eq!(
        runtime.install(r, s, &namespace, "/", "/tmp"),
        Err(Error::Identity)
    );
    runtime.bind(r).unwrap();
    runtime.install(r, s, &namespace, "/", "/tmp").unwrap();
    let receipt = acquire(&mut runtime, r, s, 1);
    let mut channel = Channel {
        current: None,
        replies: 0,
    };
    let home = b"/home/user/Documents/../Music";
    let as_user = |op, arg0, arg1, path| api::Request {
        uid: 1000,
        gid: 1000,
        ..request(op, 0, arg0, arg1, path)
    };
    let resolved = drive(&mut runtime, &mut channel, as_user(api::RESOLVE_PATH, 1, 0, home));
    assert_eq!(resolved.errno, 0);
    assert_eq!(resolved.payload, b"/home/user/Music");
    assert_eq!(drive(&mut runtime, &mut channel,
        as_user(api::RESOLVE_PATH, 1, 0, b"/root")).errno, 13);
    assert_eq!(drive(&mut runtime, &mut channel,
        as_user(api::MKDIR, 0o700, 0, b"/home/user/Documents/guest")).errno, 0);
    assert_eq!(drive(&mut runtime, &mut channel,
        request(api::MKDIR, 0, 0o700, 0, b"/home/user/Documents/foreign")).errno, 13);
    let reply = drive(
        &mut runtime,
        &mut channel,
        request(
            api::OPEN,
            0,
            api::ACCESS_WRITE | api::OPEN_CREATE,
            0o600,
            b"c2i-test",
        ),
    );
    assert_eq!(reply.errno, 0);
    runtime.write_file(r, s.caller, reply.result0, b"root").unwrap();

    let stat = shared.lock().stat("/tmp/c2i-test").unwrap();
    assert_eq!((stat.uid, stat.gid, stat.size), (42, 43, 4));
    assert_eq!(drive(&mut runtime, &mut channel,
        as_user(api::RESOLVE_PATH, 0, 0, b"c2i-test")).errno, 0);
    assert_eq!(drive(&mut runtime, &mut channel,
        as_user(api::RESOLVE_PATH, 0, 4, b"c2i-test")).errno, 13);
    assert_eq!(drive(&mut runtime, &mut channel,
        as_user(api::RESOLVE_PATH, 0, 4, b"/etc/gitconfig")).errno, 2);
    let read_only = runtime
        .open_file(r, receipt, "c2i-test", OWNER, Access::Read, || true)
        .unwrap();
    let mut contents = [0; 3];
    assert_eq!(
        runtime.read_at_file(r, s.caller, read_only, 1, &mut contents).unwrap(),
        3
    );
    assert_eq!(&contents, b"oot");

    runtime.retire_registration(r).unwrap();
    assert!(runtime.read_file(r, s.caller, read_only, &mut contents).is_err());
    // Withdrawal closes file descriptions. The delivered namespace lease
    // owns its two directory pins until the corresponding release arrives.
    assert_eq!(shared.lock().open_handle_count(), 2);
    runtime
        .request(r, &wire::Frame::Release(receipt).encode().unwrap())
        .unwrap();
    assert_eq!(shared.lock().open_handle_count(), 0);
    shared.lock().unlink("/tmp/c2i-test").unwrap();
    assert!(INITRAMFS.iter().all(|entry| entry.path != "/tmp/c2i-test"));
}

#[cfg(feature = "vfs-c2e-candidate")]
#[test]
fn protected_staging_publication_and_retirement_use_the_same_service_objects() {
    struct PublicationChannel {
        acknowledged: bool,
        errno: Option<u64>,
    }

    impl Control for PublicationChannel {
        fn snapshot(&mut self) -> Option<Registration> {
            None
        }
        fn status(&mut self, _: u64) -> Result<(Registration, bool), ()> {
            Err(())
        }
        fn next(&mut self, _: u64) -> Result<Option<[u8; wire::FRAME_BYTES]>, ()> {
            Ok(None)
        }
        fn reply(&mut self, _: u64, _: &[u8; wire::FRAME_BYTES]) -> bool {
            false
        }
        fn file_reply(&mut self, _: u64, bytes: &[u8; api::FRAME_BYTES]) -> bool {
            assert!(self.errno.is_none());
            self.errno = Some(api::Reply::decode(bytes).unwrap().errno);
            self.acknowledged
        }
    }

    const DESTINATION: &[u8] = b"/etc/sunlight/test-private";
    const TEMPORARY: &[u8] = b"/etc/sunlight/.test-private.tmp.synthetic";
    const PATHS: &[u8] = b"/etc/sunlight/.test-private.tmp.synthetic\0/etc/sunlight/test-private";
    let mut fs = sunlight_fs::Vfs::new();
    let tmpfs = Tmpfs::with_limits(&[], TmpfsLimits::new(2 * 4096, 16)).unwrap();
    fs.mount_tmpfs("/", tmpfs).unwrap();
    fs.mkdir("/etc", 0, 0, 0o755).unwrap();
    fs.mkdir("/etc/sunlight", 0, 0, 0o755).unwrap();
    let namespace = DirectoryNamespace::mounted(fs).unwrap();
    let shared = namespace.shared();
    let mut runtime = Runtime::<2, 5, 2>::new();
    let registration = registration();
    runtime.bind(registration).unwrap();
    runtime
        .install(registration, scope(), &namespace, "/", "/etc")
        .unwrap();
    let receipt = acquire(&mut runtime, registration, scope(), 1);
    let mut channel = Channel {
        current: None,
        replies: 0,
    };
    let stage_request = || {
        request(
            api::OPEN,
            0,
            api::OPEN_PRIVATE | api::ACCESS_WRITE | api::OPEN_CREATE | api::OPEN_EXCLUSIVE,
            0o600,
            TEMPORARY,
        )
    };
    let reopen_request = || {
        request(
            api::OPEN,
            0,
            api::OPEN_PRIVATE | api::ACCESS_READ,
            0,
            DESTINATION,
        )
    };
    let publish = |runtime: &mut Runtime<2, 5, 2>, token, replace, accepted, paths| {
        let request = api::Request {
            uid: OWNER.uid,
            gid: OWNER.gid,
            ..io(api::PUBLISH_PRIVATE, token, u64::from(replace), 0, paths)
        };
        let mut control = PublicationChannel {
            acknowledged: accepted,
            errno: None,
        };
        assert_eq!(
            runtime.dispatch_file(&mut control, registration, &request.encode().unwrap()),
            accepted
        );
        control.errno.unwrap()
    };
    let baseline = shared.lock().open_handle_count();
    assert_eq!(
        drive(
            &mut runtime,
            &mut channel,
            request(
                api::OPEN,
                0,
                api::ACCESS_WRITE | api::OPEN_CREATE,
                0o600,
                TEMPORARY
            )
        )
        .errno,
        13,
    );
    assert_eq!(drive(&mut runtime, &mut channel, reopen_request()).errno, 2);

    // An OPEN whose revalidation is refused rolls back the provisional inode.
    let bytes = stage_request().encode().unwrap();
    channel.current = None;
    let reply = runtime
        .file_request(&mut channel, registration, &bytes)
        .unwrap();
    assert_ne!(api::Reply::decode(&reply).unwrap().errno, 0);
    assert_eq!(shared.lock().open_handle_count(), baseline);
    assert!(matches!(
        shared.lock().stat(core::str::from_utf8(TEMPORARY).unwrap()),
        Err(FsError::NotFound)
    ));

    let stage = drive(&mut runtime, &mut channel, stage_request());
    assert_eq!(stage.errno, 0);
    assert_eq!(drive(&mut runtime, &mut channel, stage_request()).errno, 17);
    let token = stage.result0;
    let stat = drive(&mut runtime, &mut channel, io(api::STAT, token, 0, 0, &[]));
    assert_eq!(stat.errno, 0);
    assert_eq!(
        u16::from_le_bytes(stat.payload[16..18].try_into().unwrap()),
        0o100600
    );
    assert_eq!(
        drive(&mut runtime, &mut channel, io(api::READ, token, 0, 1, &[])).errno,
        13
    );
    assert_eq!(
        drive(
            &mut runtime,
            &mut channel,
            io(api::WRITE, token, 0, 0, &[1])
        )
        .result0,
        1
    );
    assert_eq!(publish(&mut runtime, token, false, true, PATHS), 0);
    assert_eq!(
        drive(
            &mut runtime,
            &mut channel,
            io(api::WRITE, token, 0, 0, &[2])
        )
        .errno,
        13
    );
    assert_eq!(
        drive(&mut runtime, &mut channel, io(api::CLOSE, token, 0, 0, &[])).errno,
        0
    );
    assert_eq!(publish(&mut runtime, token, true, true, PATHS), 9);

    let old = drive(&mut runtime, &mut channel, reopen_request()).result0;
    let wrong_credentials = api::Request {
        uid: OWNER.uid + 1,
        gid: OWNER.gid + 1,
        ..reopen_request()
    };
    assert_eq!(
        drive(&mut runtime, &mut channel, wrong_credentials).errno,
        13
    );
    let ordinary_read = request(api::OPEN, 0, api::ACCESS_READ, 0, b"sunlight/test-private");
    assert_eq!(drive(&mut runtime, &mut channel, ordinary_read).errno, 13);
    for (replace, accepted, expected) in [(false, true, 17), (true, false, 0), (true, true, 0)] {
        let stage = drive(&mut runtime, &mut channel, stage_request());
        assert_eq!(stage.errno, 0);
        assert_eq!(
            drive(
                &mut runtime,
                &mut channel,
                io(api::WRITE, stage.result0, 0, 0, &[2])
            )
            .result0,
            1
        );
        assert_eq!(
            publish(&mut runtime, stage.result0, replace, accepted, PATHS),
            expected
        );
        assert_eq!(
            drive(
                &mut runtime,
                &mut channel,
                io(api::CLOSE, stage.result0, 0, 0, &[])
            )
            .errno,
            0
        );
        let latest = drive(&mut runtime, &mut channel, reopen_request()).result0;
        let data = drive(&mut runtime, &mut channel, io(api::READ, latest, 0, 1, &[]));
        assert!(data.payload == [if replace && accepted { 2 } else { 1 }]);
        assert_eq!(
            drive(
                &mut runtime,
                &mut channel,
                io(api::CLOSE, latest, 0, 0, &[])
            )
            .errno,
            0
        );
        assert_eq!(shared.lock().open_handle_count(), baseline + 1);
    }
    // The pinned old inode and the committed replacement exhaust this
    // fixture's page budget. Closing an unwritten stage drops its inode.
    let unwritten = drive(&mut runtime, &mut channel, stage_request());
    assert_eq!(unwritten.errno, 0);
    assert_eq!(
        drive(
            &mut runtime,
            &mut channel,
            io(api::WRITE, unwritten.result0, 0, 0, &[3])
        )
        .errno,
        28
    );
    assert_eq!(
        drive(
            &mut runtime,
            &mut channel,
            io(api::CLOSE, unwritten.result0, 0, 0, &[])
        )
        .errno,
        0
    );
    assert_eq!(shared.lock().open_handle_count(), baseline + 1);
    assert!(drive(&mut runtime, &mut channel, io(api::READ, old, 0, 1, &[])).payload == [1]);
    assert_eq!(
        drive(&mut runtime, &mut channel, io(api::CLOSE, old, 0, 0, &[])).errno,
        0
    );

    // Abrupt retirement of the exact owner drops its stage. A later cleanup
    // for that token must never remove a replacement at the staging name.
    let stage = drive(&mut runtime, &mut channel, stage_request());
    assert_eq!(stage.errno, 0);
    let temporary = core::str::from_utf8(TEMPORARY).unwrap();
    {
        let mut fs = shared.lock();
        fs.unlink(temporary).unwrap();
        let replacement = fs
            .create_private_file_exclusive(temporary, OWNER.uid, OWNER.gid, 0o600)
            .unwrap();
        fs.close(replacement).unwrap();
    }
    assert_ne!(publish(&mut runtime, stage.result0, true, true, PATHS), 0);
    let different_incarnation = Caller {
        incarnation: scope().caller.incarnation + 1,
        ..scope().caller
    };
    runtime.retire_file_owner(different_incarnation);
    assert_eq!(shared.lock().open_handle_count(), baseline + 1);
    runtime.retire_file_owner(scope().caller);
    assert_eq!(shared.lock().open_handle_count(), baseline);
    assert!(shared.lock().stat(temporary).is_ok());
    shared.lock().unlink(temporary).unwrap();

    assert_eq!(drive(&mut runtime, &mut channel, stage_request()).errno, 0);
    runtime.retire_registration(registration).unwrap();
    assert!(shared.lock().stat(temporary).is_err());
    assert_eq!(shared.lock().open_handle_count(), baseline);
    runtime
        .request(
            registration,
            &wire::Frame::Release(receipt).encode().unwrap(),
        )
        .unwrap();
    assert_eq!(shared.lock().open_handle_count(), 0);
    let bytes = reopen_request().encode().unwrap();
    assert!(!runtime.dispatch_file(&mut channel, registration, &bytes));
}

#[test]
fn removable_policy_copied_errors_and_directory_tokens() {
    let (namespace, mut mounted, _) = crate::directory::attachment::denied_fat_fixture();
    let mut runtime = Runtime::<2, 4, 2, _>::new();
    runtime.bind(registration()).unwrap();
    runtime
        .install(registration(), scope(), &namespace, "/", "/")
        .unwrap();
    let retained = runtime
        .request(registration(), &retain(registration(), scope(), 1))
        .unwrap();
    assert!(matches!(retained, wire::Frame::Retained(_)));
    let mut channel = Channel {
        current: None,
        replies: 0,
    };
    let mut send = |req: api::Request<'_>| drive(&mut runtime, &mut channel, req);
    let path = b"/mnt/volume/KEEP.TXT";
    let rw = api::ACCESS_READ | api::ACCESS_WRITE;
    for (uid, expected) in [(0, 30), (1001, 13)] {
        for (op, flags, name) in [
            (api::OPEN, rw | api::OPEN_TRUNCATE, &path[..]),
            (
                api::OPEN,
                rw | api::OPEN_CREATE | api::OPEN_EXCLUSIVE,
                b"/mnt/volume/new",
            ),
            #[cfg(any(feature = "vfs-c1e2-test", feature = "vfs-c2e-candidate"))]
            (api::MKDIR, 0o755, b"/mnt/volume/new"),
            #[cfg(any(feature = "vfs-c1e2-test", feature = "vfs-c2e-candidate"))]
            (api::UNLINK, 0, path),
            #[cfg(any(feature = "vfs-c1e2-test", feature = "vfs-c2e-candidate"))]
            (api::RENAME, 0, b"/mnt/volume/KEEP.TXT\0/mnt/volume/new"),
        ] {
            let req = api::Request {
                uid,
                gid: uid,
                ..request(op, 0, flags, 0, name)
            };
            assert_eq!(send(req).errno, expected, "op {op} uid {uid}");
        }
    }
    let root = |op, token, flags, name| api::Request {
        uid: 0,
        gid: 0,
        ..request(op, token, flags, 0, name)
    };
    let opened = send(root(api::OPEN, 0, rw, path));
    assert_eq!(opened.errno, 0);
    let token = opened.result0;
    for flag in [0, api::WRITE_APPEND] {
        assert_eq!(send(io(api::WRITE, token, flag, 0, b"x")).errno, 13);
    }
    assert_eq!(send(io(api::TRUNCATE, token, 0, 0, b"")).errno, 13);
    assert_eq!(send(io(api::READ, token, 0, 9, b"")).payload, b"untouched");
    assert_eq!(send(io(api::CLOSE, token, 0, 0, b"")).errno, 0);
    #[cfg(any(feature = "vfs-c1e2-test", feature = "vfs-c2e-candidate"))]
    {
        let dir = send(root(
            api::OPEN,
            0,
            api::ACCESS_READ | api::OPEN_DIRECTORY,
            b"/mnt/volume",
        ));
        if cfg!(all(feature = "vfs-c2e-candidate", feature = "vfs-c2i1-candidate")) {
            assert_eq!(dir.errno, 0);
            // The retained directory route is confined to Downloads. Runtime
            // maps unsupported anchored mkdir to ENOSYS and rename to EXDEV.
            assert_eq!(send(root(api::MKDIR, dir.result0, 0o755, b"new")).errno, 38);
            assert_eq!(
                send(root(api::RENAME, dir.result0, 0, b"KEEP.TXT\0new")).errno,
                18
            );
            assert_eq!(send(io(api::CLOSE, dir.result0, 0, 0, b"")).errno, 0);
        } else {
            assert_eq!(dir.errno, 95);
        }
    }
    assert!(matches!(
        namespace.shared().lock().stat("/mnt/volume/new"),
        Err(FsError::NotFound)
    ));
    namespace.withdraw_device_attachment(&mut mounted).unwrap();
}
