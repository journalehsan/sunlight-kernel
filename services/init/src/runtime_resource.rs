use sunlight_ipc::{debug_log, storage::{self, runtime_resource as manifest}};
use sunlight_libc as libc;

pub(super) fn deploy() {
    if option_env!("SUNLIGHT_QT27_CASE") == Some("linux-cycle") {
        linux_cycle();
        return;
    }
    if option_env!("SUNLIGHT_QT27_CASE") == Some("wayland") {
        for plugin in manifest::QT_PLUGINS {
            let input = libc::open(plugin.input.as_bytes()).expect("plugin source");
            let (sealed, _) = publish(input, plugin.id).expect("sealed plugin");
            libc::close(sealed).unwrap();
            libc::close(input).unwrap();
        }
        debug_log("[RUNTIME] verified resource published");
        return;
    }
    if option_env!("SUNLIGHT_QT27_CASE") == Some("linux") {
        let input = libc::open(manifest::INPUT.as_bytes()).expect("fixture source");
        let (sealed, _) = publish(input, manifest::ID).expect("sealed fixture");
        libc::close(sealed).unwrap();
        libc::close(input).unwrap();
        debug_log("[RUNTIME] verified resource published");
        return;
    }
    if option_env!("SUNLIGHT_QT27") == Some("1") {
        backing_workload();
        return;
    }
    if option_env!("SUNLIGHT_QT19_SHUTDOWN_AFTER_CYCLES") == Some("hold") {
        let fd = libc::open(manifest::INPUT.as_bytes()).expect("shutdown fixture description");
        debug_log("[QT20-FIXTURE] retaining description during shutdown");
        let result = unsafe { libc::sys::syscall1(80, 0) };
        assert_eq!(result as i64, -5);
        debug_log("[QT20-FIXTURE] shutdown rejected with description retained");
        libc::close(fd).expect("close shutdown fixture description");
        return;
    }
    if option_env!("SUNLIGHT_QT18_CENSUS") != Some("1") {
        let _ = deploy_cycle();
        return;
    }
    debug_log("[RUNTIME-CYCLES] baseline");
    for _ in 0..100 {
        if !deploy_cycle() {
            debug_log("[RUNTIME-CYCLES] failed");
            return;
        }
        debug_log("[RUNTIME-CYCLES] settled");
    }
    debug_log("[RUNTIME-CYCLES] complete cycles=100");
    if option_env!("SUNLIGHT_QT19_SHUTDOWN_AFTER_CYCLES") == Some("1") {
        sunlight_libc::power::shutdown();
    }
}

fn linux_cycle() {
    let stage = |path: &str, id| {
        let input = libc::open(path.as_bytes()).unwrap();
        let result = publish(input, id).unwrap();
        libc::close(input).unwrap();
        result
    };
    let reader = |mode: &[u8], ready: &[u8]| {
        let pid = libc::spawn(b"/mnt/mapguest", &[b"mapguest", manifest::DESTINATION.as_bytes(), mode], None).unwrap();
        let start = sunlight_ipc::monotonic_millis();
        loop {
            if let Ok(fd) = libc::open(ready) { libc::close(fd).unwrap(); break; }
            assert!(libc::try_waitpid(pid).unwrap().is_none());
            assert!(sunlight_ipc::monotonic_millis() - start < 20000);
            sunlight_ipc::process_yield();
        }
        pid
    };
    let (old, _) = stage(manifest::INPUT, manifest::ID);
    libc::close(old).unwrap();
    let first = reader(b"held", b"/tmp/old-ready");
    let (new, generation) = stage(manifest::REPLACEMENT_INPUT, manifest::REPLACEMENT_ID);
    let second = reader(b"next", b"/tmp/new-ready");
    assert_eq!(operation(storage::RETIRE_RUNTIME, new, generation), generation as i64);
    libc::close(new).unwrap();
    for pid in [first, second] {
        loop {
            if let Some(status) = libc::try_waitpid(pid).unwrap() { assert_eq!(status, 0); break; }
            sunlight_ipc::process_yield();
        }
    }
    for marker in [b"/tmp/old-ready", b"/tmp/new-ready"] { libc::unlink(marker).unwrap(); }
    let start = sunlight_ipc::monotonic_millis();
    while operation(2904, libc::Fd(first as u32), second) != 0 {
        assert!(sunlight_ipc::monotonic_millis() - start < 15000);
        sunlight_ipc::process_yield();
    }
    libc::power::shutdown();
}

fn backing_workload() {
    let first = libc::open(manifest::INPUT.as_bytes()).expect("original input");
    let (old, _) = publish(first, manifest::ID).expect("sealed original");
    if option_env!("SUNLIGHT_QT27_CASE") == Some("vm") {
        vm_workload(first, old);
        return;
    }
    if option_env!("SUNLIGHT_QT27_CASE") == Some("capacity") {
        let mut ids = [0; 28];
        for _ in 0..4 {
            let id = operation(2701, old, 0);
            assert!(id > 0);
            assert_eq!(operation(2702, old, id as u64), 0);
        }
        for id in &mut ids {
            let result = operation(2701, old, 0);
            assert!(result > 0);
            *id = result as u64;
        }
        assert!(operation(2701, old, 0) < 0);
        debug_log("[QT27] rejected record 33");
        libc::fstat(old).unwrap();
        let reused = operation(2701, old, 0);
        assert!(reused > 0);
        for id in ids { assert_eq!(operation(2702, old, id), 0); }
        assert_eq!(operation(2702, old, reused as u64), 0);
    }
    if option_env!("SUNLIGHT_QT27_CASE") == Some("child") {
    let child = libc::spawn(b"/bin/storagectl", &[b"storagectl", b"qt27-acquire"], None).unwrap();
    let start = sunlight_ipc::monotonic_millis();
    while operation(2704, old, 0) != child as i64 {
        assert!(sunlight_ipc::monotonic_millis() - start < 15000);
        sunlight_ipc::process_yield();
    }
    libc::kill(child, 9).unwrap();
    while libc::try_waitpid(child).unwrap().is_none() {
        assert!(sunlight_ipc::monotonic_millis() - start < 15000);
        sunlight_ipc::process_yield();
    }
    debug_log("[QT27] child reaped before acquire reply");
    assert_eq!(operation(2705, old, child), 0);
    }
    if option_env!("SUNLIGHT_QT27_CASE") == Some("faults") {
        assert!(operation(2701, old, 0) < 0);
    }
    let id = operation(2701, old, 0);
    assert!(id > 0, "acquire failed {id}");
    let independent = if option_env!("SUNLIGHT_QT27_CASE").is_none() {
        let second = operation(2701, old, 0);
        assert!(second > 0 && second != id);
        Some(second)
    } else { None };
    libc::close(old).unwrap();
    libc::close(first).unwrap();
    let second = libc::open(manifest::REPLACEMENT_INPUT.as_bytes()).unwrap();
    let (new, generation) = publish(second, manifest::REPLACEMENT_ID).unwrap();
    let replacement = independent.map(|_| {
        let result = operation(2701, new, 0);
        assert!(result > 0 && result != id);
        result
    });
    assert_eq!(operation(storage::RETIRE_RUNTIME, new, generation), generation as i64);
    libc::close(new).unwrap();
    libc::close(second).unwrap();
    debug_log("[QT27] closed and retired");
    assert_eq!(operation(2702, libc::Fd(0), id as u64), 0);
    if let Some(second) = independent {
        assert_eq!(operation(2702, libc::Fd(0), second as u64), 0);
    }
    if let Some(replacement) = replacement {
        assert_eq!(operation(2702, libc::Fd(0), replacement as u64), 0);
    }
    debug_log("[QT27] releases submitted");
    if option_env!("SUNLIGHT_QT27_CASE") == Some("withdraw") {
        let result = unsafe { libc::sys::syscall1(80, 0) } as i64;
        assert!(result < 0);
        debug_log("[QT27] shutdown rejected with unresolved backing");
        loop { sunlight_ipc::process_yield(); }
    }
    libc::power::shutdown();
}

fn vm_workload(input: libc::Fd, old: libc::Fd) {
    let id = operation(2701, old, 0);
    assert!(id > 0);
    assert!(operation(2900, old, id as u64) < 0);
    let base = operation(2901, old, id as u64);
    assert!(base > 0);
    assert!(operation(2702, old, id as u64) < 0);
    assert!(operation(2901, old, id as u64) < 0);
    libc::close(old).unwrap();
    libc::close(input).unwrap();
    let spawn_view = |mode: &'static [u8]| {
        let pid = libc::spawn(b"/bin/storagectl", &[b"storagectl", mode], None).unwrap();
        let start = sunlight_ipc::monotonic_millis();
        while operation(2704, libc::Fd(0), 0) != pid as i64 {
            assert!(sunlight_ipc::monotonic_millis() - start < 20000);
            sunlight_ipc::process_yield();
        }
        pid
    };
    let reader = spawn_view(b"qt29-exec");
    let input = libc::open(manifest::REPLACEMENT_INPUT.as_bytes()).unwrap();
    let (new, generation) = publish(input, manifest::REPLACEMENT_ID).unwrap();
    let replacement = spawn_view(b"qt29-exit");
    assert_eq!(operation(storage::RETIRE_RUNTIME, new, generation), generation as i64);
    libc::close(new).unwrap();
    libc::close(input).unwrap();
    let source = libc::open(manifest::INPUT.as_bytes()).unwrap();
    let mut bytes = [0; 512];
    for offset in (0..manifest::SIZE).step_by(bytes.len()) {
        let count = bytes.len().min(manifest::SIZE - offset);
        assert_eq!(libc::read(source, &mut bytes[..count]), Ok(count));
        assert_eq!(unsafe { core::slice::from_raw_parts((base as usize + offset) as *const u8, count) }, &bytes[..count]);
    }
    assert!((unsafe { libc::sys::syscall3(52, base as u64, 4096, 3) } as i64) < 0);
    libc::lseek(source, 0, 0).unwrap();
    assert!((unsafe { libc::sys::syscall3(libc::sys::SYS_READ, source.0.into(), base as u64, 1) } as i64) < 0);
    libc::mman::munmap((base + 4096) as *mut u8, 4096).unwrap();
    for offset in [0usize, 8192, 12288, 16384] {
        libc::lseek(source, offset as i64, 0).unwrap();
        assert_eq!(libc::read(source, &mut bytes), Ok(bytes.len()));
        assert_eq!(unsafe { core::slice::from_raw_parts((base as usize + offset) as *const u8, bytes.len()) }, &bytes);
    }
    libc::close(source).unwrap();
    debug_log("[QT29] original bytes and surviving split verified; writable destinations rejected");
    libc::mman::munmap(base as *mut u8, manifest::SIZE).unwrap();
    assert_eq!(operation(2705, libc::Fd(0), 1), 0);
    for pid in [reader, replacement] {
        loop {
            if let Some(code) = libc::try_waitpid(pid).unwrap() { assert_eq!(code, 0); break; }
            sunlight_ipc::process_yield();
        }
    }
    debug_log("[QT29] both application images reaped");
    let start = sunlight_ipc::monotonic_millis();
    while operation(2904, libc::Fd(reader as u32), replacement) != 0 {
        assert!(sunlight_ipc::monotonic_millis() - start < 15000);
        sunlight_ipc::process_yield();
    }
    libc::power::shutdown();
}

fn deploy_cycle() -> bool {
    let Ok(first) = libc::open(manifest::INPUT.as_bytes()) else { return false };
    let Some((old, generation)) = publish(first, manifest::ID) else {
        let _ = libc::close(first);
        debug_log("[RUNTIME] publication failed");
        return false;
    };
    debug_log("[RUNTIME] verified resource published");
    let mut success = false;
    if let Ok(input) = libc::open(manifest::REPLACEMENT_INPUT.as_bytes()) {
        if let Some((new, replacement)) = publish(input, manifest::REPLACEMENT_ID) {
            let result = lifecycle(first, old, generation, input, new, replacement);
            success = libc::close(new).is_ok() && result;
            debug_log(if result { "[RUNTIME] descriptor lifecycle passed" }
                else { "[RUNTIME] descriptor lifecycle failed" });
        } else {
            debug_log("[RUNTIME] replacement publication failed");
        }
        success &= libc::close(input).is_ok();
    }
    success &= libc::close(old).is_ok();
    success &= libc::close(first).is_ok();
    success
}

fn operation(op: u64, fd: libc::Fd, argument: u64) -> i64 {
    unsafe { libc::sys::syscall3(storage::PROTECTED_BOOT_HANDOFF_SYSCALL,
        op, u64::from(fd.0), argument) as i64 }
}

fn publish(input: libc::Fd, id: u64) -> Option<(libc::Fd, u64)> {
    let resource = manifest::resources().find(|entry| entry.id == id)?;
    let flags = libc::O_RDWR | libc::O_CREAT | libc::O_EXCL | libc::O_CLOEXEC;
    let Ok(stage) = libc::open_with_flags_mode(manifest::STAGE.as_bytes(), flags, 0o644) else {
        return None;
    };
    if copy_exact(input, stage, resource.size) {
        let generation = operation(storage::PUBLISH_RUNTIME, stage, id);
        if generation > 0 { return Some((stage, generation as u64)); }
    }
    let _ = libc::close(stage);
    None
}

fn exact(left: libc::Fd, right: libc::Fd) -> bool {
    if [left, right].iter().any(|fd| libc::lseek(*fd, 0, 0) != Ok(0)) { return false; }
    let mut a = [0; 512];
    let mut b = [0; 512];
    let mut offset = 0;
    while offset < manifest::SIZE {
        let n = a.len().min(manifest::SIZE - offset);
        if libc::read(left, &mut a[..n]) != Ok(n) || libc::read(right, &mut b[..n]) != Ok(n)
            || a[..n] != b[..n] { return false; }
        offset += n;
    }
    libc::read(left, &mut a[..1]) == Ok(0) && libc::read(right, &mut b[..1]) == Ok(0)
}

fn lifecycle(first: libc::Fd, old: libc::Fd, generation: u64, second: libc::Fd,
    new: libc::Fd, replacement: u64) -> bool {
    let path = manifest::DESTINATION.as_bytes();
    let Ok(reader) = libc::open(path) else { return false };
    let protected = match libc::open_with_flags(path, libc::O_RDWR) {
        Err(_) => true,
        Ok(fd) => { let denied = libc::write(fd, b"x").is_err(); let _ = libc::close(fd); denied }
    };
    let checked = generation != replacement && protected && libc::write(old, b"x").is_err()
        && libc::write(new, b"x").is_err()
        && operation(storage::RETIRE_RUNTIME, old, generation) < 0
        && operation(storage::RETIRE_RUNTIME, new, generation) < 0
        && exact(first, old) && exact(second, reader)
        && operation(storage::RETIRE_RUNTIME, new, replacement) == replacement as i64
        && libc::open(path) == Err(libc::Errno::NoEntry)
        && operation(storage::RETIRE_RUNTIME, new, replacement) < 0
        && exact(second, reader);
    let _ = libc::close(reader);
    checked
}

fn copy_exact(input: libc::Fd, stage: libc::Fd, size: usize) -> bool {
    let mut buffer = [0; 1024];
    let mut remaining = size;
    while remaining != 0 {
        let limit = remaining.min(buffer.len());
        let Ok(count) = libc::read(input, &mut buffer[..limit]) else { return false };
        if count == 0 || count > limit || libc::write_all(stage, &buffer[..count]).is_err() {
            return false;
        }
        remaining -= count;
    }
    libc::read(input, &mut buffer[..1]) == Ok(0)
}
