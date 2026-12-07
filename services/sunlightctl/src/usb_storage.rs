use sunlight_ipc::usb_storage::*;
use sunlight_ipc::{
    ipc_call_timeout, monotonic_millis, nameserver_lookup, CapabilityToken, IpcMsg,
};

const CALL_MS: u64 = 4000;

fn report(args: core::fmt::Arguments<'_>) {
    use core::fmt::Write;
    let mut line = heapless::String::<384>::new();
    let _ = writeln!(line, "[USB-BLK-CLIENT] {args}");
    super::stdout_write(&line);
    if option_env!("SUNLIGHT_USB_RUNTIME") == Some("1") {
        sunlight_ipc::debug_log(&line);
    }
}

fn call(endpoint: CapabilityToken, message: IpcMsg) -> Result<IpcMsg, &'static str> {
    ipc_call_timeout(endpoint, message, CALL_MS).map_err(|error| {
        report(format_args!("ipc_op={} error={error:?}", message.label));
        "IPC call failed"
    })
}

fn pause() {
    let delay = sunlight_libc::time::Timespec {
        tv_sec: 0,
        tv_nsec: 20_000_000,
    };
    unsafe { sunlight_libc::time::nanosleep(&delay, core::ptr::null_mut()) };
}

fn retry(endpoint: CapabilityToken, message: IpcMsg) -> Result<IpcMsg, &'static str> {
    let deadline = monotonic_millis().saturating_add(6000);
    for _ in 0..300 {
        let reply = call(endpoint, message)?;
        if !matches!(reply.label, PENDING | BUSY) || monotonic_millis() >= deadline {
            return Ok(reply);
        }
        pause();
    }
    Err("request remained busy")
}

fn status(label: u64) -> &'static str {
    match label {
        OK => "OK",
        DENIED => "Denied",
        INVALID => "Invalid",
        OFFLINE => "Offline",
        STALE => "Stale",
        BUSY => "Busy",
        PENDING => "Pending",
        CANCELLED => "Cancelled",
        TIMEOUT => "Timeout",
        TRANSPORT => "Transport",
        SCSI => "SCSI",
        FENCED => "Fenced",
        _ => "Invalid reply",
    }
}

fn checked(message: IpcMsg) -> Result<IpcMsg, &'static str> {
    if message.label == OK {
        Ok(message)
    } else {
        Err(status(message.label))
    }
}

fn geometry(message: IpcMsg) {
    let [grant, identity, blocks, size, ..] = message.words;
    report(format_args!(
        "port={} usb={:04x}:{:04x} blocks={blocks} block_size={size} grant={grant}",
        identity & 255,
        (identity >> 8) & 0xffff,
        (identity >> 24) & 0xffff
    ));
}

pub fn run(args: &[&str]) -> u64 {
    match run_command(args) {
        Ok(()) => 0,
        Err(error) => {
            report(format_args!("error={error}"));
            1
        }
    }
}

fn number(value: &str) -> Result<u64, &'static str> {
    value
        .parse()
        .map_err(|_| "expected unsigned decimal integer")
}

fn run_command(args: &[&str]) -> Result<(), &'static str> {
    let endpoint = nameserver_lookup(ENDPOINT)
        .filter(|&token| endpoint_is_owner(token))
        .ok_or("authenticated USB storage endpoint unavailable")?;
    if option_env!("SUNLIGHT_USB_RUNTIME") == Some("1") {
        match args {
            ["probe", port] => return probe(endpoint, number(port)?),
            ["abandon", port] => return abandon(endpoint, number(port)?),
            ["watch", port] => return watch(endpoint, number(port)?),
            ["parallel", port, iterations] => return parallel(port, iterations),
            _ => {}
        }
    }
    let (command, port, lba, count, extra) = match args {
        ["list"] => {
            let mut found = false;
            for port in 1..=3 {
                let reply = retry(endpoint, IpcMsg::with_label(LIST).word(0, port))?;
                if reply.label != OFFLINE {
                    geometry(checked(reply)?);
                    found = true;
                }
            }
            if !found {
                report(format_args!("no connected read-only devices"));
            }
            return Ok(());
        }
        ["info", port] => {
            let grant = checked(call(endpoint, IpcMsg::with_label(LIST).word(0, number(port)?))?)?;
            geometry(checked(call(endpoint, IpcMsg::with_label(INFO).word(0, grant.words[0]))?)?);
            return Ok(());
        }
        [command @ ("read" | "cancel"), port, lba, count] => (*command, *port, *lba, *count, ""),
        [command @ ("verify" | "stress"), port, lba, count, extra] => (*command, *port, *lba, *count, *extra),
        _ => return Err("usage: usb list | info PORT | read/cancel PORT LBA COUNT | verify PORT LBA COUNT HEX_FNV | stress PORT LBA COUNT ITERATIONS"),
    };

    let lba = number(lba)?;
    let count = number(count)?;
    let grant = checked(retry(
        endpoint,
        IpcMsg::with_label(LIST).word(0, number(port)?),
    )?)?;
    let requested = count
        .checked_mul(grant.words[3])
        .ok_or("byte count overflow")?;
    let iterations = if command == "stress" {
        number(extra)?
    } else {
        1
    };
    if !(1..=1000).contains(&iterations) {
        return Err("iterations must be in 1..=1000");
    }
    let expected = if command == "verify" {
        Some(u64::from_str_radix(extra, 16).map_err(|_| "invalid hexadecimal checksum")?)
    } else {
        None
    };
    let mut previous = expected;
    let start = monotonic_millis();
    if command == "cancel" {
        // The first read primes the same transport on rate-limited fixtures.
        transact(endpoint, grant.words[0], lba, count, requested, false)?;
    }
    for _ in 0..iterations {
        let hash = transact(
            endpoint,
            grant.words[0],
            lba,
            count,
            requested,
            command == "cancel",
        )?;
        if let Some(hash) = hash {
            if previous.is_some_and(|value| value != hash) {
                return Err("checksum mismatch");
            }
            previous = Some(hash);
        }
    }
    if iterations > 1 {
        let ms = monotonic_millis().saturating_sub(start);
        report(format_args!(
            "completed={iterations} bytes={} elapsed_ms={ms}",
            iterations * requested
        ));
    }
    Ok(())
}

fn probe(endpoint: CapabilityToken, port: u64) -> Result<(), &'static str> {
    let grant = checked(retry(endpoint, IpcMsg::with_label(LIST).word(0, port))?)?.words[0];
    for (message, expected) in [
        (IpcMsg::with_label(READ).word(0, grant).word(1, 0), INVALID),
        (
            IpcMsg::with_label(READ)
                .word(0, !grant)
                .word(1, 0)
                .word(2, 1),
            STALE,
        ),
        (
            IpcMsg::with_label(READ)
                .word(0, grant)
                .word(1, 0)
                .word(2, u64::MAX),
            INVALID,
        ),
        (
            IpcMsg::with_label(READ)
                .word(0, grant)
                .word(1, u64::MAX)
                .word(2, 1),
            INVALID,
        ),
        (
            IpcMsg::with_label(READ)
                .word(0, grant)
                .word(1, 0)
                .word(2, 9),
            INVALID,
        ),
    ] {
        if call(endpoint, message)?.label != expected {
            return Err("protocol rejection mismatch");
        }
    }
    // Existing native setuid ABI. This process irreversibly drops its own UID.
    let result: u64;
    unsafe {
        core::arch::asm!(
            "syscall",
            inlateout("rax") 37_u64 => result,
            in("rdi") 65534_u64,
            lateout("rcx") _, lateout("r11") _,
            options(nostack)
        );
    }
    if result != 0 || call(endpoint, IpcMsg::with_label(INFO).word(0, grant))?.label != DENIED {
        return Err("caller privilege withdrawal was not enforced");
    }
    report(format_args!(
        "rejected=6 malformed=1 capability=1 length_overflow=1 lba_overflow=1 oversize=1 unauthorized=1"
    ));
    Ok(())
}

fn abandon(endpoint: CapabilityToken, port: u64) -> Result<(), &'static str> {
    let reply = checked(retry(endpoint, IpcMsg::with_label(LIST).word(0, port))?)?;
    let grant = reply.words[0];
    transact(endpoint, grant, 0, 2, 2 * reply.words[3], false)?;
    let id = checked(call(
        endpoint,
        IpcMsg::with_label(READ)
            .word(0, grant)
            .word(1, 1)
            .word(2, 2),
    )?)?
    .words[0];
    pause();
    if call(endpoint, IpcMsg::with_label(STATUS).word(0, id))?.label != PENDING {
        return Err("no pending request at client exit");
    }
    report(format_args!("id={id} exiting with pending request"));
    Ok(())
}

fn watch(endpoint: CapabilityToken, port: u64) -> Result<(), &'static str> {
    let list = IpcMsg::with_label(LIST).word(0, port);
    let old = checked(retry(endpoint, list)?)?.words[0];
    report(format_args!("watching grant={old} port={port}"));
    let deadline = monotonic_millis().saturating_add(6000);
    for _ in 0..300 {
        let reply = call(endpoint, list)?;
        if reply.label == OK && reply.words[0] != old {
            let stale = call(
                endpoint,
                IpcMsg::with_label(READ).word(0, old).word(1, 0).word(2, 1),
            )?;
            if stale.label != STALE {
                return Err("old connection capability was accepted");
            }
            report(format_args!("old grant rejected after reconnect"));
            return Ok(());
        }
        if monotonic_millis() >= deadline {
            break;
        }
        pause();
    }
    Err("no new device generation within watch deadline")
}

fn parallel(port: &str, iterations: &str) -> Result<(), &'static str> {
    let path = b"/bin/sunlightctl";
    let args = [
        b"sunlightctl".as_slice(),
        b"usb",
        b"stress",
        port.as_bytes(),
        b"0",
        b"1",
        iterations.as_bytes(),
    ];
    let first =
        sunlight_libc::spawn(path, &args, None).map_err(|_| "first client launch failed")?;
    let args = [
        b"sunlightctl".as_slice(),
        b"usb",
        b"stress",
        port.as_bytes(),
        b"1",
        b"2",
        iterations.as_bytes(),
    ];
    let second = sunlight_libc::spawn(path, &args, None);
    let first_result = sunlight_libc::waitpid(first);
    let second = second.map_err(|_| "second client launch failed")?;
    let second_result = sunlight_libc::waitpid(second);
    if first_result != Ok(0) || second_result != Ok(0) {
        return Err("parallel client failed");
    }
    report(format_args!(
        "parallel clients completed pid={first} pid={second}"
    ));
    Ok(())
}

fn transact(
    endpoint: CapabilityToken,
    grant: u64,
    lba: u64,
    count: u64,
    requested: u64,
    cancel: bool,
) -> Result<Option<u64>, &'static str> {
    let id = checked(call(
        endpoint,
        IpcMsg::with_label(READ)
            .word(0, grant)
            .word(1, lba)
            .word(2, count),
    )?)?
    .words[0];
    let result = read_result(endpoint, id, lba, count, requested, cancel);
    let released = call(endpoint, IpcMsg::with_label(RELEASE).word(0, id));
    let hash = result?;
    checked(released?)?;
    Ok(hash)
}

fn read_result(
    endpoint: CapabilityToken,
    id: u64,
    lba: u64,
    count: u64,
    requested: u64,
    cancel: bool,
) -> Result<Option<u64>, &'static str> {
    if cancel {
        checked(call(endpoint, IpcMsg::with_label(CANCEL).word(0, id))?)?;
    }
    let deadline = monotonic_millis().saturating_add(9000);
    let response = loop {
        let response = call(endpoint, IpcMsg::with_label(STATUS).word(0, id))?;
        if response.label != PENDING {
            break response;
        }
        if monotonic_millis() >= deadline {
            return Err("request deadline exceeded");
        }
        pause();
    };
    let [returned, elapsed, sense, ..] = response.words;
    if response.label != OK {
        report(format_args!("id={id} lba={lba} blocks={count} requested={requested} returned={returned} duration_ms={elapsed} status={} sense={sense:06x}",
            status(response.label)));
        return if cancel && response.label == CANCELLED {
            Ok(None)
        } else {
            Err(status(response.label))
        };
    }
    if returned != requested
        || returned == 0
        || returned > MAX_BYTES as u64
        || returned % CHUNK_BYTES as u64 != 0
    {
        return Err("invalid copied response length");
    }
    let mut hash = 0xcbf29ce484222325u64;
    for offset in (0..returned).step_by(CHUNK_BYTES) {
        let chunk = checked(retry(
            endpoint,
            IpcMsg::with_label(CHUNK).word(0, id).word(1, offset),
        )?)?;
        if chunk.word_count != 4 || chunk.cap_count != 0 {
            return Err("invalid copied response shape");
        }
        for word in &chunk.words[..4] {
            for byte in word.to_le_bytes() {
                hash = (hash ^ u64::from(byte)).wrapping_mul(0x100000001b3);
            }
        }
    }
    report(format_args!("id={id} lba={lba} blocks={count} requested={requested} returned={returned} duration_ms={elapsed} fnv1a64={hash:016x} status=OK"));
    Ok(Some(hash))
}
