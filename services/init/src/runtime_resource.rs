use sunlight_ipc::{debug_log, storage::{self, runtime_resource as manifest}};
use sunlight_libc as libc;

pub(super) fn deploy() {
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
    let flags = libc::O_RDWR | libc::O_CREAT | libc::O_EXCL | libc::O_CLOEXEC;
    let Ok(stage) = libc::open_with_flags_mode(manifest::STAGE.as_bytes(), flags, 0o644) else {
        return None;
    };
    if copy_exact(input, stage) {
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

fn copy_exact(input: libc::Fd, stage: libc::Fd) -> bool {
    let mut buffer = [0; 1024];
    let mut remaining = manifest::SIZE;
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
