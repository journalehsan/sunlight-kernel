//! Privileged interface to the authoritative StorageCtl mount table.
#![no_std]
#![no_main]

use core::fmt::{self, Write};
use sunlight_ipc::storage as api;
use sunlight_libc::{crt0, exit, sys, write_all, STDOUT};

struct Output;
impl Write for Output {
    fn write_str(&mut self, text: &str) -> fmt::Result {
        write_all(STDOUT, text.as_bytes()).map_err(|_| fmt::Error)
    }
}

fn control(op: u64, value: u64, pointer: u64) -> Result<u64, i64> {
    let result = unsafe {
        sys::syscall3(
            sunlight_ipc::SunlightSyscall::StorageCtl as u64,
            op,
            value,
            pointer,
        )
    } as i64;
    if result < 0 {
        Err(result)
    } else {
        Ok(result as u64)
    }
}
fn word(record: &[u8], index: usize) -> u64 {
    u64::from_le_bytes(record[index * 8..index * 8 + 8].try_into().unwrap())
}
fn number(value: &[u8]) -> Result<u64, i64> {
    core::str::from_utf8(value)
        .ok()
        .and_then(|s| s.parse().ok())
        .ok_or(-22)
}
fn mount(id: u64, path: &[u8]) -> Result<(), i64> {
    let mut target = [0u8; api::TARGET_MAX];
    if path.is_empty() || path.len() >= target.len() || path.contains(&0) {
        return Err(-22);
    }
    target[..path.len()].copy_from_slice(path);
    api::mount_fat32(id, target.as_ptr() as u64, control)
}

fn diagnostic(args: fmt::Arguments<'_>) {
    struct Line {
        bytes: [u8; 512],
        len: usize,
    }
    impl Write for Line {
        fn write_str(&mut self, s: &str) -> fmt::Result {
            if self.len + s.len() > self.bytes.len() {
                return Err(fmt::Error);
            }
            self.bytes[self.len..self.len + s.len()].copy_from_slice(s.as_bytes());
            self.len += s.len();
            Ok(())
        }
    }
    let mut line = Line {
        bytes: [0; 512],
        len: 0,
    };
    let _ = line.write_fmt(args);
    if let Ok(text) = core::str::from_utf8(&line.bytes[..line.len]) {
        sunlight_ipc::debug_log(text);
        let _ = writeln!(Output, "{text}");
    }
}

// Reapplication is idempotent only for the exact source and target.
fn apply_mount(device: u64, target: &str) -> Result<(), i64> {
    let mut row = [0; api::MOUNT_RECORD_SIZE];
    for index in 0.. {
        if control(api::LIST_MOUNTS, index, row.as_mut_ptr() as u64)? == 0 {
            break;
        }
        let len = word(&row, 3) as usize;
        if len >= api::TARGET_MAX {
            return Err(-5);
        }
        if word(&row, 1) == device && &row[32..32 + len] == target.as_bytes() {
            return Ok(());
        }
    }
    mount(device, target.as_bytes())
}

fn apply_fstab() -> Result<(), i64> {
    use sunlight_utils::fstab;
    // Reject oversized input instead of parsing a prefix.
    let fd = sunlight_libc::open(b"/etc/fstab").map_err(|_| {
        diagnostic(format_args!("[FSTAB] cannot open /etc/fstab"));
        -5
    })?;
    let mut bytes = [0; fstab::MAX_FSTAB_BYTES + 1];
    let mut len = 0;
    let read_result = loop {
        match sunlight_libc::read(fd, &mut bytes[len..]) {
            Ok(0) => break Ok(()),
            Ok(n) => {
                len += n;
                if len == bytes.len() {
                    break Err(-22);
                }
            }
            Err(_) => break Err(-5),
        }
    };
    sunlight_libc::close(fd).map_err(|_| -5)?;
    read_result.map_err(|error| {
        diagnostic(format_args!(
            "[FSTAB] read failed or configuration exceeds 4096 bytes errno={error}"
        ));
        error
    })?;
    let text = core::str::from_utf8(&bytes[..len]).map_err(|_| {
        diagnostic(format_args!("[FSTAB] invalid UTF-8"));
        -22
    })?;
    let entries = fstab::parse_fstab(text).map_err(|error| {
        diagnostic(format_args!(
            "[FSTAB] line {}: {}",
            error.line, error.reason
        ));
        -22
    })?;
    let mut devices = [(0, [0; 16]); api::MAX_DEVICES];
    let mut count = 0;
    let mut usb = [false; api::MAX_DEVICES];
    let mut record = [0; api::INVENTORY_RECORD_SIZE];
    for index in 0..api::MAX_DEVICES {
        if !sunlight_utils::storage_inventory::query(api::INVENTORY, index as u64, &mut record)? {
            break;
        }
        devices[count] = (word(&record, 0), record[64..80].try_into().unwrap());
        usb[count] = word(&record, 4) & 16 != 0;
        count += 1;
    }
    let mut failed = false;
    for entry in entries.iter().flatten().filter(|e| e.fs_type == "fat32") {
        let device = match fstab::resolve_entry(entry, devices[..count].iter().copied()) {
            Ok(Some(id)) => id,
            Ok(None) => {
                diagnostic(format_args!(
                    "[FSTAB] optional missing {} {}",
                    entry.device, entry.mountpoint
                ));
                continue;
            }
            Err(error) => {
                diagnostic(format_args!(
                    "[FSTAB] REQUIRED FAILURE {} {}: {:?}",
                    entry.device, entry.mountpoint, error
                ));
                failed = true;
                continue;
            }
        };
        let result = apply_mount(device, entry.mountpoint);
        match result {
            Ok(()) => diagnostic(format_args!(
                "[FSTAB] mounted {} {} runtime={}",
                entry.device, entry.mountpoint, device
            )),
            Err(error) => {
                diagnostic(format_args!(
                    "[FSTAB] REQUIRED FAILURE {} {} errno={}",
                    entry.device, entry.mountpoint, error
                ));
                failed = true;
            }
        }
    }
    let source = control(api::AUTOMATIC_MNT_SOURCE, 0, 0)?;
    if source != 0 {
        let target = api::AUTOMATIC_MNT_TARGET;
        let transport = if devices[..count].iter().zip(usb).any(|((id, _), usb)| *id == source && usb) {
            "USB"
        } else {
            "VirtIO"
        };
        match apply_mount(source, target) {
            Ok(()) => diagnostic(format_args!("[FSTAB] automatic {transport} mounted runtime={source} {target}")),
            Err(error) => diagnostic(format_args!(
                "[FSTAB] optional automatic {transport} failed runtime={source} {target} errno={error}"
            )),
        }
    }
    if failed {
        Err(-5)
    } else {
        diagnostic(format_args!("[FSTAB] apply PASS"));
        Ok(())
    }
}

fn usb_matrix(rounds: u8) -> Result<(), sunlight_libc::Errno> {
    use sunlight_libc as fs;
    const A: &[u8] = b"/mnt/TEMP.BIN";
    const B: &[u8] = b"/mnt/MOVED.BIN";
    for round in 1..=rounds {
        diagnostic(format_args!("[USB-FAT] round={round} create"));
        let fd = fs::open_with_flags_mode(A, fs::O_CREAT | fs::O_EXCL | fs::O_WRONLY, 0o644)?;
        fs::write_all(fd, &[round; 512])?;
        fs::write_all(fd, &[round + 1; 19])?;
        fs::close(fd)?;
        let fd = fs::open_with_flags_mode(A, fs::O_WRONLY, 0)?;
        fs::write_all(fd, &[round + 2; 7])?;
        diagnostic(format_args!("[USB-FAT] round={round} sync"));
        fs::file_sync(fd)?;
        fs::close(fd)?;
        fs::rename(A, B)?;
        let fd = fs::open(B)?;
        let mut data = [0; 512];
        assert_eq!(fs::read(fd, &mut data)?, 512);
        assert_eq!(data[..7], [round + 2; 7]);
        assert_eq!(data[7..], [round; 505]);
        assert_eq!(fs::read(fd, &mut data)?, 19);
        assert_eq!(data[..19], [round + 1; 19]);
        assert_eq!(fs::read(fd, &mut data)?, 0);
        fs::close(fd)?;
        diagnostic(format_args!("[USB-FAT] round={round} truncate"));
        let fd = fs::open_with_flags_mode(B, fs::O_WRONLY | fs::O_TRUNC, 0)?;
        fs::close(fd)?;
        let fd = fs::open(B)?;
        assert_eq!(fs::read(fd, &mut data)?, 0);
        fs::close(fd)?;
        fs::unlink(B)?;
        diagnostic(format_args!("[USB-FAT] round={round} verified and deleted"));
    }
    fs::mkdir(b"/mnt/EMPTY", 0o755)?;
    diagnostic(format_args!("[USB-FAT] rmdir={:?}", fs::unlink(b"/mnt/EMPTY")));
    // Directory sync is unavailable. The writable unmount synchronizes metadata.
    Ok(())
}

fn usb_new_files(write: bool) -> Result<(), i64> {
    use sunlight_libc as fs;
    const HELLO: &[u8] = b"Hello from SunlightOS Ring 3 USB storage!";
    let mut binary = [0; 3073];
    for (offset, byte) in binary.iter_mut().enumerate() {
        *byte = (offset * 37 + offset / 512 * 19) as u8;
    }
    for (path, expected) in [(b"/mnt/HELLO.TXT".as_slice(), HELLO), (b"/mnt/STRIDE.BIN", binary.as_slice())] {
        let name = core::str::from_utf8(path).unwrap();
        if write {
            let fd = fs::open_with_flags_mode(path, fs::O_CREAT | fs::O_EXCL | fs::O_WRONLY, 0o644)
                .map_err(|error| {
                    diagnostic(format_args!("[USB-FAT] create {name} error={error:?}"));
                    -5
                })?;
            diagnostic(format_args!("[USB-FAT] created {name}"));
            for chunk in expected.chunks(512) {
                if fs::write(fd, chunk).map_err(|error| {
                    diagnostic(format_args!("[USB-FAT] write {name} error={error:?}"));
                    -5
                })? != chunk.len() { return Err(-5); }
            }
            fs::close(fd).map_err(|_| -5)?;
            diagnostic(format_args!("[USB-FAT] wrote and closed {name} bytes={}", expected.len()));
        }
        let fd = fs::open(path).map_err(|_| -5)?;
        let mut bytes = [0; 512];
        let mut offset = 0;
        loop {
            let count = fs::read(fd, &mut bytes).map_err(|_| -5)?;
            if count == 0 { break; }
            if expected.get(offset..offset + count) != Some(&bytes[..count]) { return Err(-5); }
            offset += count;
        }
        fs::close(fd).map_err(|_| -5)?;
        if offset != expected.len() { return Err(-5); }
        diagnostic(format_args!("[USB-FAT] reopened and verified {name} bytes={offset}"));
    }
    Ok(())
}

fn usb_check_fence() -> Result<(), i64> {
    use sunlight_libc as fs;
    let await_file = |path: &[u8]| {
        let deadline = sunlight_ipc::monotonic_millis() + 30000;
        loop {
            if let Ok(fd) = fs::open(path) {
                return fs::close(fd).map_err(|_| -5);
            }
            if sunlight_ipc::monotonic_millis() >= deadline { return Err(-5); }
            sunlight_ipc::process_yield();
        }
    };
    let child = sunlight_libc::spawn(
        b"/bin/sunlightctl",
        &[b"sunlightctl", b"usb", b"future", b"quarantine"],
        None,
    ).map_err(|_| -5)?;
    if sunlight_libc::waitpid(child) != Ok(0) { return Err(-5); }
    diagnostic(format_args!("[USB-FAT] fresh grants denied"));
    let fd = fs::create(b"/tmp/usb-quarantine-check").map_err(|_| -5)?;
    fs::close(fd).map_err(|_| -5)?;
    await_file(b"/tmp/usb-quarantine-checked")?;
    let fd = fs::open(b"/tmp/usb-quarantine-result").map_err(|_| -5)?;
    let mut data = [0u8; 16];
    let count = fs::read(fd, &mut data).map_err(|_| -5)?;
    fs::close(fd).map_err(|_| -5)?;
    diagnostic(format_args!(
        "[USB-FAT] quarantine contender result={}",
        core::str::from_utf8(&data[..count]).unwrap_or("?")
    ));
    if &data[..count] != b"PASS" { return Err(-5); }
    Ok(())
}

fn usb_fault_containment(id: u64, source: u64) -> Result<(), i64> {
    use sunlight_libc as fs;
    match fs::open(b"/mnt/README.TXT") {
        Ok(fd) => {
            let _ = fs::close(fd);
            return Err(-5);
        }
        Err(error) => diagnostic(format_args!("[USB-FAT] post-fault read denied error={error:?}")),
    }
    match fs::mkdir(b"/mnt/AFTER", 0o755) {
        Ok(()) => return Err(-5),
        Err(error) => diagnostic(format_args!("[USB-FAT] post-fault mkdir denied error={error:?}")),
    }
    usb_check_fence()?;
    match control(api::UNMOUNT, id, 0) {
        Ok(_) => return Err(-5),
        Err(error) => diagnostic(format_args!("[USB-FAT] post-fault unmount denied error={error}")),
    }
    match mount(source, b"/mnt") {
        Ok(()) => return Err(-5),
        Err(error) => diagnostic(format_args!("[USB-FAT] post-fault mount denied error={error}")),
    }
    Ok(())
}

fn usb_read_fixture(mode: &[u8]) -> Result<(), i64> {
    use sunlight_libc as fs;
    let preflight = option_env!("SUNLIGHT_USB_VFS_PREFLIGHT") == Some("1");
    let contender = preflight
        && matches!(option_env!("SUNLIGHT_USB_VFS_CONTENDER"), Some("1"));
    let await_signal = |path: &[u8]| {
        let deadline = sunlight_ipc::monotonic_millis() + 30000;
        loop {
            if let Ok(fd) = fs::open(path) {
                return fs::close(fd).map_err(|_| -5);
            }
            if sunlight_ipc::monotonic_millis() >= deadline { return Err(-5); }
            sunlight_ipc::process_yield();
        }
    };
    if contender {
        // Hold the commit until an independent client has obtained its raw
        // grants, so the contender races a live attachment rather than a gap.
        await_signal(b"/tmp/usb-contender-ready")?;
    }
    let mut row = [0; api::INVENTORY_RECORD_SIZE];
    let mut source = None;
    for index in 0..api::MAX_DEVICES {
        if control(api::INVENTORY, index as u64, row.as_mut_ptr() as u64)? == 0 { break; }
        if word(&row, 4) == 17 && word(&row, 1) == 0 {
            if source.replace(word(&row, 0)).is_some() { return Err(-22); }
        }
    }
    let source = source.ok_or(-2)?;
    diagnostic(format_args!("[USB-FAT] mounting source={source}"));
    mount(source, b"/mnt")?;
    if preflight {
        // The attachment is now committed; release the independent contender.
        let fd = fs::create(b"/tmp/usb-vfs-bound").map_err(|_| -5)?;
        fs::close(fd).map_err(|_| -5)?;
    }
    let mut mounts = [0; api::MOUNT_RECORD_SIZE];
    let mut id = None;
    for index in 0.. {
        if control(api::LIST_MOUNTS, index, mounts.as_mut_ptr() as u64)? == 0 { break; }
        if word(&mounts, 1) == source && &mounts[32..36] == b"/mnt" { id = Some(word(&mounts, 0)); }
    }
    let id = id.ok_or(-2)?;
    diagnostic(format_args!("[USB-FAT] mount={id} source={source}"));
    let mut entries = [fs::DirEntry::zeroed(); 8];
    let count = fs::read_dir(b"/mnt", &mut entries).map_err(|_| -5)?;
    let mut names = 0;
    for entry in &entries[..count] {
        diagnostic(format_args!("[USB-FAT] entry={}", core::str::from_utf8(entry.name_bytes()).unwrap_or("?")));
        if entry.name_bytes().eq_ignore_ascii_case(b"README.TXT") { names |= 1; }
        if entry.name_bytes().eq_ignore_ascii_case(b"DATA.BIN") { names |= 2; }
    }
    if names != 3 { return Err(-2); }
    let verify_seeds = || {
        for (path, expected) in [(b"/mnt/README.TXT".as_slice(), 24usize), (b"/mnt/DATA.BIN",8192)] {
            let fd = fs::open(path).map_err(|_| -2)?;
            let mut hash = 0xcbf29ce484222325u64;
            let mut pos = 0;
            let mut data = [0; 1024];
            loop {
                let count = fs::read(fd, &mut data).map_err(|_| -5)?;
                if count == 0 { break; }
                for &byte in &data[..count] {
                    if pos >= expected || byte != if expected == 24 { b"SunlightOS HW-USB-11A-1\n"[pos] }
                        else { (pos * 29 + pos / 512 * 17) as u8 } { return Err(-5); }
                    hash = (hash ^ u64::from(byte)).wrapping_mul(0x100000001b3);
                    pos += 1;
                }
            }
            fs::close(fd).map_err(|_| -5)?;
            if pos != expected { return Err(-5); }
            diagnostic(format_args!("[USB-FAT] read={} bytes={pos} fnv={hash:016x}", core::str::from_utf8(path).unwrap()));
        }
        Ok(())
    };
    verify_seeds()?;
    if matches!(mode, b"usb-idle" | b"usb-open" | b"usb-idle-new" | b"usb-open-new") {
        if !contender || option_env!("SUNLIGHT_USB_VFS_WRITABLE_FAT") != Some("1") {
            return Err(-22);
        }
        await_signal(b"/tmp/usb-contender-checked")?;
        usb_new_files(true)?;
        let held = if matches!(mode, b"usb-open" | b"usb-open-new") {
            Some((fs::open(b"/mnt/DATA.BIN").map_err(|_| -5)?,
                fs::open_with_flags_mode(b"/mnt/HELLO.TXT", fs::O_WRONLY, 0).map_err(|_| -5)?))
        } else { None };
        diagnostic(format_args!("[USB-FAT] remove armed mount={id} held={held:?}"));
        let deadline = sunlight_ipc::monotonic_millis() + 30000;
        let check = || -> Result<(), i64> {
            if fs::open(b"/mnt/README.TXT").is_ok() { return Err(-5); }
            if let Some((reader, writer)) = held {
                let read = fs::read(reader, &mut [0; 1]);
                let write = fs::write(writer, b"x");
                diagnostic(format_args!("[USB-FAT] stale read={read:?} write={write:?}"));
                if read.is_ok() || write.is_ok() { return Err(-5); }
            }
            Ok(())
        };
        while control(api::INVENTORY, 0, row.as_mut_ptr() as u64)? != 0 {
            if sunlight_ipc::monotonic_millis() >= deadline { return Err(-5); }
            sunlight_ipc::process_yield();
        }
        check()?;
        diagnostic(format_args!("[USB-FAT] invalidated attachment rejected"));
        if mode.ends_with(b"-new") {
            while control(api::INVENTORY, 0, row.as_mut_ptr() as u64)? == 0 {
                if sunlight_ipc::monotonic_millis() >= deadline { return Err(-5); }
                sunlight_ipc::process_yield();
            }
            let replacement = word(&row, 0);
            if replacement == source { return Err(-5); }
            check()?;
            diagnostic(format_args!("[USB-FAT] replacement isolated source={replacement}"));
        }
        if let Some((reader, writer)) = held {
            fs::close(reader).map_err(|_| -5)?;
            fs::close(writer).map_err(|_| -5)?;
            diagnostic(format_args!("[USB-FAT] descriptions closed"));
        }
        if control(api::UNMOUNT, id, 0).is_ok() { return Err(-5); }
        diagnostic(format_args!("[USB-FAT] stale mount rejected"));
        usb_check_fence()?;
    } else if mode == b"usb-closed" {
        diagnostic(format_args!("[USB-FAT] remove armed mount={id}"));
    } else if matches!(mode, b"usb-remove" | b"usb-held" | b"usb-replace") {
        let fd = fs::open(b"/mnt/DATA.BIN").map_err(|_| -2)?;
        if fs::read(fd, &mut [0; 1]).map_err(|_| -5)? != 1 { return Err(-5); }
        diagnostic(format_args!("[USB-FAT] remove armed mount={id}"));
        let deadline = sunlight_ipc::monotonic_millis() + 30000;
        loop {
            if control(api::INVENTORY, 0, row.as_mut_ptr() as u64)? == 0 { break; }
            if sunlight_ipc::monotonic_millis() >= deadline { return Err(-5); }
            sunlight_ipc::process_yield();
        }
        if fs::read(fd, &mut [0; 1]).is_ok() || fs::open(b"/mnt/README.TXT").is_ok() { return Err(-5); }
        diagnostic(format_args!("[USB-FAT] invalidated attachment rejected"));
        if mode == b"usb-held" {
            fs::close(fd).map_err(|_| -5)?;
            return Ok(());
        }
        while control(api::INVENTORY, 0, row.as_mut_ptr() as u64)? == 0 {
            if sunlight_ipc::monotonic_millis() >= deadline { return Err(-5); }
            sunlight_ipc::process_yield();
        }
        let replacement = word(&row, 0);
        if replacement == source || fs::read(fd, &mut [0; 1]).is_ok()
            || fs::open(b"/mnt/README.TXT").is_ok() { return Err(-5); }
        fs::close(fd).map_err(|_| -5)?;
        diagnostic(format_args!("[USB-FAT] old descriptor rejected replacement={replacement}"));
        if mode == b"usb-replace" {
            let _ = control(api::UNMOUNT, id, 0);
            mount(replacement, b"/mnt")?;
            let mut fresh = None;
            for index in 0.. {
                if control(api::LIST_MOUNTS, index, mounts.as_mut_ptr() as u64)? == 0 { break; }
                if word(&mounts, 1) == replacement { fresh = Some(word(&mounts, 0)); }
            }
            let fresh = fresh.ok_or(-2)?;
            if fresh == id || control(api::UNMOUNT, id, 0).is_ok() { return Err(-5); }
            let fd = fs::open(b"/mnt/README.TXT").map_err(|_| -2)?;
            let mut data = [0; 64];
            let count = fs::read(fd, &mut data).map_err(|_| -5)?;
            fs::close(fd).map_err(|_| -5)?;
            if &data[..count] != b"replacement HW-USB-11A-2\n" { return Err(-5); }
            control(api::UNMOUNT, fresh, 0)?;
            diagnostic(format_args!("[USB-FAT] verified replacement mount={fresh}"));
        }
    } else {
        if !matches!(mode, b"usb-write-fat" | b"usb-matrix" | b"usb-stress") {
            let error = fs::mkdir(b"/mnt/NEW", 0o755).expect_err("read-only mount admitted mutation");
            diagnostic(format_args!("[USB-FAT] mutation rejected {error:?}"));
        }
        if contender {
            // Keep the mount live until the contender finished its attempts.
            await_signal(b"/tmp/usb-contender-checked")?;
            let fd = fs::open(b"/tmp/usb-contender-result").map_err(|_| -5)?;
            let mut data = [0u8; 16];
            let count = fs::read(fd, &mut data).map_err(|_| -5)?;
            fs::close(fd).map_err(|_| -5)?;
            diagnostic(format_args!(
                "[USB-CONTENDER] result={}",
                core::str::from_utf8(&data[..count]).unwrap_or("?")
            ));
            if &data[..count] != b"PASS" { return Err(-5); }
        }
        if matches!(mode, b"usb-write-fat" | b"usb-matrix" | b"usb-stress") {
            if let Err(error) = usb_new_files(true) {
                if option_env!("SUNLIGHT_USB_VFS_FAULT_PROBES") == Some("1") {
                    usb_fault_containment(id, source)?;
                }
                return Err(error);
            }
            if mode != b"usb-write-fat" {
                usb_matrix(if mode == b"usb-stress" { 8 } else { 1 }).map_err(|error| {
                    diagnostic(format_args!("[USB-FAT] matrix error={error:?}"));
                    -5
                })?;
            }
            verify_seeds()?;
        } else if mode == b"usb-readback" {
            usb_new_files(false)?;
            verify_seeds()?;
        }
        control(api::UNMOUNT, id, 0)?;
        if fs::open(b"/mnt/README.TXT").is_ok() { return Err(-5); }
        diagnostic(format_args!("[USB-FAT] unmounted mount={id}"));
    }
    Ok(())
}

fn run(args: &[&[u8]]) -> Result<(), i64> {
    match args {
        [b"qt29-done"] if option_env!("SUNLIGHT_QT27_CASE") == Some("vm") => {
            sunlight_ipc::debug_log("[QT29] replacement exec image entered");
        }
        [mode @ (b"qt29-exec" | b"qt29-exit")] if option_env!("SUNLIGHT_QT27_CASE") == Some("vm") => {
            use api::runtime_resource as manifest;
            use sunlight_libc as libc;
            let handoff = |op, value, argument| unsafe {
                sys::syscall3(api::PROTECTED_BOOT_HANDOFF_SYSCALL, op, value, argument) as i64
            };
            let fd = libc::open(manifest::DESTINATION.as_bytes()).map_err(|_| -9)?;
            let id = handoff(2701, fd.0.into(), 0);
            assert!(id > 0);
            let base = handoff(2901, 0, id as u64);
            assert!(base > 0);
            libc::close(fd).unwrap();
            handoff(2902, 0, 0);
            while handoff(2903, 0, 0) == 0 { sunlight_ipc::process_yield(); }
            let original = *mode == b"qt29-exec";
            let input = libc::open(if original { manifest::INPUT } else { manifest::REPLACEMENT_INPUT }.as_bytes()).unwrap();
            let mut bytes = [0; 512];
            for offset in (0..manifest::SIZE).step_by(bytes.len()) {
                let count = bytes.len().min(manifest::SIZE - offset);
                assert_eq!(libc::read(input, &mut bytes[..count]), Ok(count));
                assert_eq!(unsafe { core::slice::from_raw_parts((base as usize + offset) as *const u8, count) }, &bytes[..count]);
            }
            libc::close(input).unwrap();
            if original {
                sunlight_ipc::debug_log("[QT29] exec original exact after retirement");
                libc::exec(b"/bin/storagectl", &[b"storagectl", b"qt29-done"]).unwrap();
            } else {
                sunlight_ipc::debug_log("[QT29] exit replacement exact after retirement");
            }
        }
        [b"qt27-acquire"] if option_env!("SUNLIGHT_QT27") == Some("1") => {
            let fd = sunlight_libc::open(api::runtime_resource::DESTINATION.as_bytes()).map_err(|_| -9)?;
            unsafe { sys::syscall3(api::PROTECTED_BOOT_HANDOFF_SYSCALL, 2701, fd.0.into(), 0); }
            return Err(-5);
        }
        [b"fstab"] => apply_fstab()?,
        [b"devices", b"--json"] => sunlight_utils::storage_inventory::inventory(&mut Output, true)?,
        [b"devices"] => {
            let mut record = [0u8; api::DEVICE_RECORD_SIZE];
            for index in 0..258 {
                if control(api::ENUMERATE, index, record.as_mut_ptr() as u64)? == 0 {
                    break;
                }
                let _ = writeln!(
                    Output,
                    "id={} parent={} start={} blocks={} ops={} partition={} layout={} sector={} usb={}",
                    word(&record, 0),
                    word(&record, 1),
                    word(&record, 2),
                    word(&record, 3),
                    word(&record, 4),
                    word(&record, 5),
                    word(&record, 6),
                    word(&record, 7),
                    u8::from(word(&record, 4) & 16 != 0)
                );
            }
        }
        [b"mounts"] => {
            let mut record = [0u8; api::MOUNT_RECORD_SIZE];
            for index in 0..8 {
                if control(api::LIST_MOUNTS, index, record.as_mut_ptr() as u64)? == 0 {
                    break;
                }
                let len = word(&record, 3) as usize;
                if len >= api::TARGET_MAX {
                    return Err(-5);
                }
                let path = core::str::from_utf8(&record[32..32 + len]).map_err(|_| -5)?;
                let _ = writeln!(
                    Output,
                    "mount={} device={} protected={} {}",
                    word(&record, 0),
                    word(&record, 1),
                    word(&record, 2),
                    path
                );
            }
        }
        [mode @ (b"usb-idle" | b"usb-open" | b"usb-idle-new" | b"usb-open-new" | b"usb-read" | b"usb-remove" | b"usb-closed" | b"usb-held" | b"usb-replace" | b"usb-readback" | b"usb-write-fat" | b"usb-matrix" | b"usb-stress")]
            if sunlight_ipc::block_grant::VFS_READ_PROFILE
                && (!matches!(*mode, b"usb-write-fat" | b"usb-matrix" | b"usb-stress") || sunlight_ipc::usb_storage::WRITABLE_FAT_PROFILE) => {
            if let Err(error) = usb_read_fixture(mode) {
                diagnostic(format_args!("[USB-FAT] failed errno={error}"));
                return Err(error);
            }
        }
        [b"mount", id, target] => mount(number(id)?, target)?,
        [b"unmount", id] => {
            control(api::UNMOUNT, number(id)?, 0)?;
        }
        #[cfg(feature = "storage-test")]
        [b"probe"] => probe()?,
        #[cfg(feature = "storage-test")]
        [b"denied"] => {
            // Executed via an alias without the per-binary StorageAdmin grant.
            for op in [
                api::ENUMERATE,
                api::LIST_MOUNTS,
                api::MOUNT_FAT32,
                api::UNMOUNT,
            ] {
                if control(op, 0, 0) != Err(-1) {
                    return Err(-5);
                }
            }
            let mut snapshot = [0; api::MOUNT_RECORD_SIZE];
            // These calls must succeed without the mount capability, even for no devices.
            sunlight_utils::storage_inventory::query(api::INVENTORY, 0, &mut snapshot)?;
            if !sunlight_utils::storage_inventory::query(api::INVENTORY_MOUNTS, 0, &mut snapshot)? {
                return Err(-5);
            }
            sunlight_ipc::debug_log("[STORAGE-INVENTORY] public queries and mutation denial PASS");
            let _ = writeln!(Output, "[STORAGE-RUNTIME] unauthorized PASS");
            sunlight_ipc::debug_log("[STORAGE-RUNTIME] unauthorized PASS");
        }
        _ => {
            let _ = writeln!(
                Output,
                "storagectl devices [--json] | mounts | mount ID /mnt | unmount MOUNT_ID | fstab"
            );
            return Err(-22);
        }
    }
    Ok(())
}

#[cfg(feature = "storage-test")]
fn probe() -> Result<(), i64> {
    fn check(ok: bool, step: &str) -> Result<(), i64> {
        if ok {
            Ok(())
        } else {
            let _ = writeln!(Output, "[STORAGE-RUNTIME] FAIL {}", step);
            Err(-5)
        }
    }
    let mut record = [0u8; api::MOUNT_RECORD_SIZE];
    check(
        control(api::LIST_MOUNTS, 0, record.as_mut_ptr() as u64)? == 1 && word(&record, 2) == 1,
        "root",
    )?;
    let root = word(&record, 0);
    check(control(api::UNMOUNT, root, 0) == Err(-1), "protected root")?;
    check(
        control(api::LIST_MOUNTS, 1, record.as_mut_ptr() as u64)? == 0,
        "initially unmounted",
    )?;
    let mut device = 0;
    let mut usb_disk = 0;
    for index in 0..258 {
        if control(api::ENUMERATE, index, record.as_mut_ptr() as u64)? == 0 {
            break;
        }
        let _ = writeln!(
            Output,
            "[STORAGE-RUNTIME] device={} parent={} start={} blocks={} usb={}",
            word(&record, 0),
            word(&record, 1),
            word(&record, 2),
            word(&record, 3),
            u8::from(word(&record, 4) & 16 != 0)
        );
        if word(&record, 4) & 16 != 0 && word(&record, 1) == 0 {
            usb_disk = word(&record, 0);
            sunlight_ipc::debug_log("[STORAGE-RUNTIME] USB-backed registry device observed");
        }
        if word(&record, 4) & 8 != 0 {
            device = word(&record, 0);
        }
    }
    if device == 0 && usb_disk != 0 {
        check(mount(usb_disk, b"/mnt") == Err(-95), "malformed USB mount")?;
        check(
            control(api::LIST_MOUNTS, 1, record.as_mut_ptr() as u64)? == 0,
            "malformed USB unmounted",
        )?;
        sunlight_ipc::debug_log("[STORAGE-RUNTIME] USB malformed media rejected PASS");
        return Ok(());
    }
    check(device != 0, "device enumeration")?;
    check(mount(u64::MAX, b"/mnt") == Err(-2), "unknown device")?;
    check(mount(device, b"/state") == Err(-1), "state trust")?;
    mount(device, b"/mnt")?;
    check(mount(device, b"/mnt") == Err(-17), "duplicate mount")?;
    check(
        control(api::LIST_MOUNTS, 1, record.as_mut_ptr() as u64)? == 1
            && word(&record, 1) == device,
        "mounted source",
    )?;
    let mounted = word(&record, 0);
    let fd = sunlight_libc::open(b"/mnt/HELLO.TXT").map_err(|_| -5)?;
    let mut bytes = [0u8; 64];
    let n = sunlight_libc::read(fd, &mut bytes).map_err(|_| -5)?;
    check(&bytes[..n] == b"partition fixture\n", "fixture contents")?;
    sunlight_libc::close(fd).map_err(|_| -5)?;
    let fd = sunlight_libc::open_with_flags_mode(
        b"/mnt/PROBE.TXT",
        sunlight_libc::O_RDWR | sunlight_libc::O_CREAT | sunlight_libc::O_TRUNC,
        0o600,
    )
    .map_err(|_| -5)?;
    let content = b"guest durable contents\n";
    sunlight_libc::write_all(fd, content).map_err(|_| -5)?;
    sunlight_libc::lseek(fd, 0, 0).map_err(|_| -5)?;
    let n = sunlight_libc::read(fd, &mut bytes).map_err(|_| -5)?;
    check(&bytes[..n] == content, "exact write/read contents")?;
    sunlight_libc::file_sync(fd).map_err(|_| -5)?;
    sunlight_libc::dir_sync(b"/mnt").map_err(|_| -5)?;
    check(
        control(api::UNMOUNT, mounted, 0) == Err(-16),
        "busy open file",
    )?;
    let duplicate = sunlight_libc::dup(fd).map_err(|_| -5)?;
    sunlight_libc::close(fd).map_err(|_| -5)?;
    check(
        control(api::UNMOUNT, mounted, 0) == Err(-16),
        "busy duplicate descriptor",
    )?;
    sunlight_libc::close(duplicate).map_err(|_| -5)?;
    control(api::UNMOUNT, mounted, 0)?;
    check(control(api::UNMOUNT, mounted, 0) == Err(-2), "stale mount")?;
    mount(device, b"/mnt")?;
    let fd = sunlight_libc::open(b"/mnt/PROBE.TXT").map_err(|_| -5)?;
    let n = sunlight_libc::read(fd, &mut bytes).map_err(|_| -5)?;
    check(&bytes[..n] == content, "exact remount contents")?;
    sunlight_libc::close(fd).map_err(|_| -5)?;
    control(api::LIST_MOUNTS, 1, record.as_mut_ptr() as u64)?;
    check(word(&record, 0) != mounted, "mount incarnation")?;
    control(api::UNMOUNT, word(&record, 0), 0)?;
    let _ = writeln!(
        Output,
        "[STORAGE-RUNTIME] mount write read sync busy close unmount remount exact PASS"
    );
    sunlight_ipc::debug_log(
        "[STORAGE-RUNTIME] mount write read sync busy close unmount remount exact PASS",
    );
    Ok(())
}

#[panic_handler]
fn panic(_: &core::panic::PanicInfo) -> ! {
    let _ = writeln!(Output, "storagectl: panic");
    exit(101);
}

#[no_mangle]
pub extern "C" fn _start(argc: u64, argv: *const *const u8) -> ! {
    let mut pointers = [core::ptr::null(); 9];
    let count = unsafe { crt0::collect_raw_args(argc, argv, &mut pointers) };
    let mut args = [&[][..]; 9];
    for index in 0..count {
        args[index] = unsafe {
            core::slice::from_raw_parts(pointers[index], crt0::cstr_len(pointers[index], 256))
        };
    }
    let args = if args
        .first()
        .is_some_and(|a| a.ends_with(b"storagectl") || a.ends_with(b"storage-unprivileged"))
    {
        &args[1..count]
    } else {
        &args[..count]
    };
    match run(args) {
        Ok(()) => exit(0),
        Err(errno) => {
            let _ = writeln!(Output, "storagectl: error {}", errno);
            exit(1);
        }
    }
}
