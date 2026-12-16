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
        READ_ONLY => "ReadOnly",
        UNSUPPORTED => "Unsupported",
        TRANSPORT_DISABLED => "TransportDisabled",
        INDETERMINATE => "Indeterminate (write may have reached the medium; not retried)",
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

#[cfg(feature = "usb_write_test")]
fn write_fixture(
    endpoint: CapabilityToken,
    port: &str,
    grant: &str,
    start: &str,
    count: &str,
    payload: &str,
) -> Result<(), &'static str> {
    let (port, lba, blocks) = (number(port)?, number(start)?, number(count)?);
    let supplied = if grant == "request-scoped" {
        checked(call(endpoint, IpcMsg::with_label(REQUEST_WRITE).word(0, port))?)?.words[0]
    } else {
        number(grant)?
    };
    let info = checked(call(endpoint, IpcMsg::with_label(INFO).word(0, supplied))?)?;
    let caps = checked(call(endpoint, IpcMsg::with_label(CAPABILITIES).word(0, supplied))?)?;
    if info.words[1] & 255 != port || caps.words[0] & CAN_WRITE == 0 {
        return Err("grant does not select a writable device");
    }
    let len = blocks.checked_mul(info.words[3])
        .filter(|&len| len != 0 && len <= MAX_BYTES as u64)
        .ok_or("invalid write size")? as usize;
    let mut bytes = [0; MAX_BYTES];
    if let Some(value) = payload.strip_prefix("fill:") {
        if value.len() != 2 { return Err("expected fill:HH"); }
        bytes[..len].fill(u8::from_str_radix(value, 16).map_err(|_| "invalid fill byte")?);
    } else {
        if payload.len() != len * 2 || !payload.is_ascii() {
            return Err("payload must contain exactly one hex pair per byte");
        }
        for (index, byte) in bytes[..len].iter_mut().enumerate() {
            *byte = u8::from_str_radix(&payload[index * 2..index * 2 + 2], 16)
                .map_err(|_| "invalid payload byte")?;
        }
    }
    geometry(info);
    report(format_args!("write controller={} connection={} lba={lba} blocks={blocks} requested={len}",
        caps.words[1], caps.words[2]));
    for (index, chunk) in bytes[..len].chunks_exact(WRITE_PAYLOAD_BYTES).enumerate() {
        checked(call(endpoint, IpcMsg::with_label(WRITE_PAYLOAD)
            .word(0, supplied).word(1, (index * WRITE_PAYLOAD_BYTES) as u64)
            .word(2, u64::from_le_bytes(chunk[..8].try_into().unwrap()))
            .word(3, u64::from_le_bytes(chunk[8..].try_into().unwrap())))?)?;
    }
    let accepted = call(endpoint, IpcMsg::with_label(WRITE).word(0, supplied)
        .word(1, lba).word(2, blocks)).map_err(|_| "write admission unknown; not retried")?;
    let id = checked(accepted)?.words[0];
    let terminal = retry(endpoint, IpcMsg::with_label(STATUS).word(0, id))
        .map_err(|_| "write status unavailable; not retried")?;
    report(format_args!("write request={id} completed={} sense={:#08x} possibly_submitted={} outcome={} ({})",
        terminal.words[0], terminal.words[2], terminal.words[3], terminal.label, status(terminal.label)));
    if terminal.label == OK && terminal.words[0] == len as u64 {
        checked(call(endpoint, IpcMsg::with_label(RELEASE).word(0, id))?)?;
        if call(endpoint, IpcMsg::with_label(FLUSH).word(0, supplied))?.label != DENIED {
            return Err("WRITE grant admitted FLUSH");
        }
        Ok(())
    } else {
        Err("WRITE did not establish successful completion; not retried")
    }
}

fn run_command(args: &[&str]) -> Result<(), &'static str> {
    let endpoint = nameserver_lookup(ENDPOINT)
        .filter(|&token| endpoint_is_owner(token))
        .ok_or("authenticated USB storage endpoint unavailable")?;
    #[cfg(feature = "usb_write_test")]
    if let [mode @ ("reconnect" | "reconnect-flush" | "reconnect-watch" | "lease-contender"
        | "vfs-contender" | "vfs-contender-wait" | "vfs-contender-quarantine"
        | "vfs-contender-quarantine-wait")] = args {
        use core::fmt::Write;
        let issue = |label| checked(call(endpoint, IpcMsg::with_label(label).word(0, 3))?);
        let identity = |grant| checked(call(endpoint, IpcMsg::with_label(CAPABILITIES).word(0, grant))?);
        let spawn = |arg: &[u8]| sunlight_libc::spawn(b"/bin/sunlightctl", &[b"sunlightctl", b"usb", arg], None)
            .map_err(|_| "reconnect child launch failed");
        let join = |pid| if sunlight_libc::waitpid(pid) == Ok(0) { Ok(()) } else { Err("reconnect child failed") };
        let signal = |path: &[u8]| sunlight_libc::create(path).and_then(sunlight_libc::close).map_err(|_| "signal failed");
        let await_signal = |path: &[u8]| {
            let deadline = monotonic_millis() + 45000;
            while sunlight_libc::stat(path).is_err() {
                if monotonic_millis() >= deadline { return Err("reconnect signal timeout"); }
                pause();
            }
            Ok(())
        };
        let changed = b"/tmp/usb-replacement";
        let stale_flush = b"/tmp/usb-old-flush";
        let written = b"/tmp/usb-new-write";
        let lease_call = |op, id| call(endpoint, IpcMsg::with_label(op).word(0, id));
        if *mode == "vfs-contender" {
            // Detach the contender so the shell can start the legitimate
            // attachment while the grants remain in flight.
            spawn(b"vfs-contender-wait")?;
            return Ok(());
        }
        if *mode == "vfs-contender-quarantine" {
            spawn(b"vfs-contender-quarantine-wait")?;
            return Ok(());
        }
        if *mode == "vfs-contender-wait" {
            // Obtain independent raw grants before the VFS commits its
            // attachment-bound exclusive lease.
            let write = issue(REQUEST_WRITE)?.words[0];
            let flush = issue(REQUEST_FLUSH)?.words[0];
            signal(b"/tmp/usb-contender-ready")?;
            await_signal(b"/tmp/usb-vfs-bound")?;
            let rejected = lease_call(ACQUIRE_EXCLUSIVE, write)?.label == BUSY
                && call(endpoint, IpcMsg::with_label(WRITE).word(0, write).word(1, 2).word(2, 1))?.label == DENIED
                && call(endpoint, IpcMsg::with_label(FLUSH).word(0, flush))?.label == DENIED;
            let result = |path: &[u8], value: &[u8]| -> Result<(), &'static str> {
                let fd = sunlight_libc::open_with_flags_mode(
                    path,
                    sunlight_libc::O_WRONLY | sunlight_libc::O_CREAT | sunlight_libc::O_TRUNC,
                    0o644,
                ).map_err(|_| "contender result open")?;
                sunlight_libc::write(fd, value).map_err(|_| "contender result write")?;
                sunlight_libc::close(fd).map_err(|_| "contender result close")?;
                Ok(())
            };
            result(b"/tmp/usb-contender-result", if rejected { b"PASS" } else { b"FAIL" })?;
            report(format_args!("VFS contender rejected write={write} flush={flush}"));
            signal(b"/tmp/usb-contender-checked")?;
            if !rejected { return Err("VFS exclusive attachment admitted competing mutation"); }
            return Ok(());
        }
        if *mode == "vfs-contender-quarantine-wait" {
            let write = issue(REQUEST_WRITE)?.words[0];
            let flush = issue(REQUEST_FLUSH)?.words[0];
            signal(b"/tmp/usb-contender-ready")?;
            await_signal(b"/tmp/usb-vfs-bound")?;
            let rejected = lease_call(ACQUIRE_EXCLUSIVE, write)?.label == BUSY
                && call(endpoint, IpcMsg::with_label(WRITE).word(0, write).word(1, 2).word(2, 1))?.label == DENIED
                && call(endpoint, IpcMsg::with_label(FLUSH).word(0, flush))?.label == DENIED;
            let result = |path: &[u8], value: &[u8]| -> Result<(), &'static str> {
                let fd = sunlight_libc::open_with_flags_mode(
                    path,
                    sunlight_libc::O_WRONLY | sunlight_libc::O_CREAT | sunlight_libc::O_TRUNC,
                    0o644,
                ).map_err(|_| "contender result open")?;
                sunlight_libc::write(fd, value).map_err(|_| "contender result write")?;
                sunlight_libc::close(fd).map_err(|_| "contender result close")?;
                Ok(())
            };
            result(b"/tmp/usb-contender-result", if rejected { b"PASS" } else { b"FAIL" })?;
            report(format_args!("VFS contender rejected write={write} flush={flush}"));
            signal(b"/tmp/usb-contender-checked")?;
            if !rejected { return Err("VFS exclusive attachment admitted competing mutation"); }
            await_signal(b"/tmp/usb-quarantine-check")?;
            let lease = lease_call(ACQUIRE_EXCLUSIVE, write)?.label;
            let write_result = call(endpoint, IpcMsg::with_label(WRITE)
                .word(0, write).word(1, 2).word(2, 1))?.label;
            let flush_result = call(endpoint, IpcMsg::with_label(FLUSH).word(0, flush))?.label;
            let rejected = lease == DENIED && write_result == DENIED && flush_result == DENIED;
            result(b"/tmp/usb-quarantine-result", if rejected { b"PASS" } else { b"FAIL" })?;
            report(format_args!(
                "quarantine contender lease={lease} write={write_result} flush={flush_result} result={}",
                if rejected { "PASS" } else { "FAIL" }
            ));
            signal(b"/tmp/usb-quarantine-checked")?;
            if !rejected { return Err("quarantine admitted writable reacquisition"); }
            // Keep the original independent credentials through shutdown.
            // Only the disposable fault profile exercises denied IPC here.
            if option_env!("SUNLIGHT_USB_VFS_FAULT_PROBES") == Some("1") {
                let deadline = monotonic_millis() + 30000;
                while monotonic_millis() < deadline {
                    pause();
                    let lease = lease_call(ACQUIRE_EXCLUSIVE, write)?;
                    if lease.label != DENIED { return Err("exclusive lease protection lost"); }
                    if lease.word_count != 1 || lease.words[0] != 1 { continue; }
                    for msg in [
                        IpcMsg::with_label(WRITE).word(0, write).word(1, 2).word(2, 1),
                        IpcMsg::with_label(FLUSH).word(0, flush),
                        IpcMsg::with_label(REQUEST_WRITE).word(0, 3),
                        IpcMsg::with_label(REQUEST_FLUSH).word(0, 3),
                    ] {
                        if call(endpoint, msg)?.label != DENIED {
                            return Err("post-retirement protection lost");
                        }
                    }
                    break;
                }
            }
            return Ok(());
        }
        if *mode == "lease-contender" {
            let grant = issue(REQUEST_WRITE)?.words[0];
            signal(b"/tmp/lease-granted")?;
            await_signal(b"/tmp/lease-active")?;
            if lease_call(ACQUIRE_EXCLUSIVE, grant)?.label != BUSY
                || call(endpoint, IpcMsg::with_label(WRITE).word(0, grant).word(1, 2).word(2, 1))?.label != DENIED
            {
                return Err("exclusive lease admitted competing writer");
            }
            let barrier = issue(REQUEST_FLUSH)?.words[0];
            if lease_call(FLUSH, barrier)?.label != DENIED {
                return Err("exclusive lease admitted competing barrier");
            }
            report(format_args!("exclusive contender rejected write={grant} flush={barrier}"));
            return Ok(());
        }
        if *mode == "reconnect-watch" {
            let old = identity(issue(LIST)?.words[0])?.words;
            report(format_args!("reconnect ready controller={} connection={}", old[1], old[2]));
            let deadline = monotonic_millis() + 30000;
            loop {
                if let Ok(reply) = issue(LIST) {
                    if let Ok(caps) = identity(reply.words[0]) {
                        if caps.words[1] == old[1] && caps.words[2] != old[2] {
                            report(format_args!("reconnect observed connection={}", caps.words[2]));
                            return signal(changed);
                        }
                    }
                }
                if monotonic_millis() >= deadline { return Err("replacement timeout"); }
                pause();
            }
        }
        let writing = *mode == "reconnect";
        let label = if writing { REQUEST_WRITE } else { REQUEST_FLUSH };
        let op = if writing { WRITE } else { FLUSH };
        let mutate = |grant, fill| {
            if writing {
                let mut token = heapless::String::<24>::new();
                write!(&mut token, "{grant}").map_err(|_| "grant format")?;
                return write_fixture(endpoint, "3", &token, "2", "1", fill);
            }
            let id = checked(call(endpoint, IpcMsg::with_label(FLUSH).word(0, grant))?)?.words[0];
            checked(retry(endpoint, IpcMsg::with_label(STATUS).word(0, id))?)?;
            checked(call(endpoint, IpcMsg::with_label(RELEASE).word(0, id))?)?;
            Ok(())
        };
        let old = issue(label)?.words[0];
        let before = identity(old)?.words;
        let lease = if writing {
            let contender = spawn(b"lease-contender")?;
            await_signal(b"/tmp/lease-granted")?;
            let lease = checked(lease_call(ACQUIRE_EXCLUSIVE, old)?)?.words[0];
            signal(b"/tmp/lease-active")?;
            join(contender)?;
            Some(lease)
        } else { None };
        mutate(old, "fill:a5")?;
        if let Some(lease) = lease {
            checked(lease_call(RELEASE_EXCLUSIVE, lease)?)?;
            if lease_call(RELEASE_EXCLUSIVE, lease)?.label != STALE {
                return Err("duplicate lease release succeeded");
            }
        }
        let old = if writing { issue(label)?.words[0] } else { old };
        let child = spawn(if writing { b"reconnect-flush" } else { b"reconnect-watch" })?;
        await_signal(changed)?;
        let msg = IpcMsg::with_label(op).word(0, old);
        let rejected = call(endpoint, if writing { msg.word(1, 2).word(2, 1) } else { msg })?;
        report(format_args!("reconnect op={op} old={old} connection={} status={}", before[2], rejected.label));
        if rejected.label != OFFLINE { return Err("old device grant did not return Offline"); }
        if writing { await_signal(stale_flush)?; } else { signal(stale_flush)?; await_signal(written)?; }
        let fresh = issue(label)?.words[0];
        let after = identity(fresh)?.words;
        if fresh == old || before[1] != after[1] || before[2] == after[2] { return Err("replacement identity mismatch"); }
        let replacement = if writing { Some(checked(lease_call(ACQUIRE_EXCLUSIVE, fresh)?)?.words[0]) } else { None };
        if let Some(old_lease) = lease {
            if lease_call(RELEASE_EXCLUSIVE, old_lease)?.label != STALE {
                return Err("replacement accepted stale release");
            }
        }
        mutate(fresh, "fill:5a")?;
        if let Some(lease) = replacement { checked(lease_call(RELEASE_EXCLUSIVE, lease)?)?; }
        report(format_args!("reconnect op={op} fresh={fresh} connection={}", after[2]));
        if writing { signal(written)?; }
        join(child)?;
        if writing { report(format_args!("reconnect PASS connection={}", after[2])); }
        return Ok(());
    }
    #[cfg(feature = "usb_write_test")]
    if let ["write", port, grant, lba, count, payload] = args {
        return write_fixture(endpoint, port, grant, lba, count, payload);
    }
    #[cfg(feature = "usb_write_test")]
    if let ["flush", port] = args {
        let grant = checked(call(endpoint, IpcMsg::with_label(REQUEST_FLUSH)
            .word(0, number(port)?))?)?.words[0];
        if call(endpoint, IpcMsg::with_label(WRITE).word(0, grant)
            .word(1, 2).word(2, 1))?.label != DENIED {
            return Err("FLUSH grant admitted WRITE");
        }
        if checked(call(endpoint, IpcMsg::with_label(CAPABILITIES).word(0, grant))?)?
            .words[0] & CAN_FLUSH != 0
            && call(endpoint, IpcMsg::with_label(FLUSH).word(0, grant)
                .word(1, 2).word(2, 1))?.label != INVALID {
            return Err("device FLUSH accepted a range");
        }
        let id = checked(call(endpoint, IpcMsg::with_label(FLUSH).word(0, grant))
            .map_err(|_| "flush admission unknown; not retried")?)?.words[0];
        let terminal = retry(endpoint, IpcMsg::with_label(STATUS).word(0, id))
            .map_err(|_| "flush status unavailable; not retried")?;
        report(format_args!("flush request={id} grant={grant} sense={:#08x} possibly_submitted={} outcome={} ({})",
            terminal.words[2], terminal.words[3], terminal.label, status(terminal.label)));
        checked(terminal)?;
        checked(call(endpoint, IpcMsg::with_label(RELEASE).word(0, id))?)?;
        return Ok(());
    }
    if option_env!("SUNLIGHT_USB_RUNTIME") == Some("1") {
        match args {
            ["future", test] => {
                let issue = |label| retry(endpoint, IpcMsg::with_label(label).word(0,3));
                let write_without_payload = if cfg!(feature = "usb_write_test")
                    && option_env!("SUNLIGHT_USB_PROVISION") == Some("1")
                {
                    INVALID
                } else {
                    TRANSPORT_DISABLED
                };
                if *test == "restart" {
                    let old = checked(issue(REQUEST_WRITE)?)?.words[0];
                    let write = |id| call(endpoint,IpcMsg::with_label(WRITE).word(0,id).word(1,2).word(2,1));
                    if write(old)?.label != write_without_payload { return Err("missing authorized boundary"); }
                    let cap = nameserver_lookup("sunlightd").ok_or("supervisor unavailable")?;
                    super::cmd_stop(cap,"sunlight-sm");
                    if write(old)?.label != DENIED ||
                        issue(REQUEST_WRITE)?.label != DENIED { return Err("issuer loss admitted write"); }
                    super::cmd_start(cap,"sunlight-sm");
                    let deadline = monotonic_millis()+5000;
                    let fresh = loop {
                        let reply=issue(REQUEST_WRITE)?;
                        if reply.label == OK { break reply.words[0]; }
                        if reply.label != DENIED { return Err("unexpected restart response"); }
                        if monotonic_millis()>=deadline { return Err("issuer restart timeout"); }
                        pause();
                    };
                    if write(old)?.label != STALE { return Err("issuer restart resurrected grant"); }
                    if fresh == old || write(fresh)?.label != write_without_payload { return Err("fresh grant failed"); }
                    report(format_args!("future restart PASS old={old} fresh={fresh}"));
                    return Ok(());
                }
                if *test == "quarantine" {
                    let mut statuses = [0u64; 2];
                    for (index, label) in [REQUEST_WRITE, REQUEST_FLUSH].into_iter().enumerate() {
                        statuses[index] = issue(label)?.label;
                        if !matches!(statuses[index], DENIED | OFFLINE) {
                            return Err("quarantined medium admitted a fresh grant");
                        }
                    }
                    report(format_args!(
                        "quarantine fresh grants write={} flush={}",
                        statuses[0], statuses[1]
                    ));
                    return Ok(());
                }
                if *test == "denied" || *test == "protected" {
                    let expected = if *test == "protected" { READ_ONLY } else { DENIED };
                    for label in [REQUEST_WRITE, REQUEST_FLUSH] {
                        if issue(label)?.label != expected { return Err("medium exclusion failed"); }
                    }
                } else if *test == "allow" || *test == "detach" {
                    let read = checked(issue(LIST)?)?.words[0];
                    if call(endpoint, IpcMsg::with_label(WRITE).word(0, read).word(1, 2).word(2, 1))?.label != DENIED {
                        return Err("read grant admitted write");
                    }
                    for (issue_op, op, other) in [(REQUEST_FLUSH,FLUSH,WRITE),(REQUEST_WRITE,WRITE,FLUSH)] {
                        let grant = checked(issue(issue_op)?)?.words[0];
                        let request = |label, lba| {
                            let msg = IpcMsg::with_label(label).word(0,grant);
                            if label == WRITE { msg.word(1,lba).word(2,1) } else { msg }
                        };
                        let unavailable = if op == WRITE { write_without_payload } else { TRANSPORT_DISABLED };
                        if call(endpoint,request(op,2))?.label != unavailable ||
                            call(endpoint,request(other,2))?.label != DENIED { return Err("rights boundary failed"); }
                        if op == WRITE {
                            if call(endpoint,request(op,1))?.label != INVALID { return Err("write range accepted"); }
                            if call(endpoint, request(op, 8192))?.label != INVALID
                                || call(endpoint, request(op, 2).word(2, 9))?.label != INVALID
                            {
                                return Err("write bounds accepted");
                            }
                            use core::fmt::Write;
                            let mut id = heapless::String::<24>::new();
                            write!(&mut id, "{grant}").map_err(|_| "grant format")?;
                            let child = sunlight_libc::spawn(b"/bin/sunlightctl", &[b"sunlightctl", b"usb", b"reuse", id.as_bytes()], None)
                                .map_err(|_| "child launch failed")?;
                            if sunlight_libc::waitpid(child) != Ok(0) { return Err("foreign grant check failed"); }
                            if *test == "detach" {
                                report(format_args!("holding write grant={grant} for detach"));
                                let deadline = monotonic_millis()+20000;
                                while call(endpoint,request(op,2))?.label == unavailable {
                                    if monotonic_millis()>deadline { return Err("detach timeout"); }
                                    pause();
                                }
                                if call(endpoint,request(op,2))?.label != OFFLINE { return Err("old device admitted"); }
                                break;
                            }
                        }
                        if call(endpoint,request(REVOKE_GRANT,0))?.label != OK ||
                            call(endpoint,request(op,2))?.label != DENIED { return Err("revocation failed"); }
                    }
                } else { return Err("unknown future operation"); }
                report(format_args!("future {test} PASS"));
                return Ok(());
            }
            ["reuse", grant] => {
                if call(endpoint,IpcMsg::with_label(WRITE).word(0,number(grant)?).word(1,2).word(2,1))?.label != STALE {
                    return Err("foreign write grant accepted");
                }
                let reply = call(endpoint, IpcMsg::with_label(READ).word(0, number(grant)?).word(1, 0).word(2, 1))?;
                if reply.label != STALE { return Err("foreign grant accepted or unexpected rejection"); }
                report(format_args!("foreign grant rejected Stale"));
                return Ok(());
            }
            ["isolate", port] => {
                let grant = checked(retry(endpoint, IpcMsg::with_label(LIST).word(0, number(port)?))?)?.words[0];
                use core::fmt::Write;
                let mut id = heapless::String::<24>::new();
                write!(&mut id, "{grant}").map_err(|_| "grant format")?;
                let child = sunlight_libc::spawn(b"/bin/sunlightctl", &[b"sunlightctl", b"usb", b"reuse", id.as_bytes()], None)
                    .map_err(|_| "child launch failed")?;
                if sunlight_libc::waitpid(child) != Ok(0) { return Err("foreign grant check failed"); }
                report(format_args!("exit with grant={grant}"));
                return Ok(());
            }
            ["probe", port] => return probe(endpoint, number(port)?),
            ["abandon", port] => return abandon(endpoint, number(port)?),
            ["watch", port] => return watch(endpoint, number(port)?),
            ["retain", port] => return retained(endpoint, number(port)?),
            [action @ ("armed" | "unplug" | "leave" | "queued" | "revoke" | "issuer"), port]
                if option_env!("SUNLIGHT_USB_ACTIVE_TEST") == Some("1") =>
                return active_probe(endpoint, number(port)?, action),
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
            let caps = checked(retry(endpoint, IpcMsg::with_label(CAPABILITIES).word(0, grant.words[0]))?)?;
            let [rights, controller, connection, max_bytes, ..] = caps.words;
            report(format_args!(
                "controller_generation={controller} connection_generation={connection} read_only={} flush_supported={} max_bytes={max_bytes}",
                rights & CAN_WRITE == 0, rights & CAN_FLUSH != 0
            ));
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

fn active_probe(endpoint: CapabilityToken, port: u64, action: &str) -> Result<(), &'static str> {
    let list = IpcMsg::with_label(LIST).word(0, port);
    let old = checked(retry(endpoint, list)?)?.words[0];
    if action == "queued" {
        let read = IpcMsg::with_label(READ).word(0, old).word(1, 7).word(2, 1);
        let id = checked(call(endpoint, read)?)?.words[0];
        let op = |label| call(endpoint, IpcMsg::with_label(label).word(0, id));
        checked(call(endpoint, IpcMsg::with_label(REVOKE_GRANT).word(0, old))?)?;
        if call(endpoint, read)?.label != DENIED || op(STATUS)?.label != PENDING {
            return Err("pre-submit revocation contract");
        }
        checked(op(CANCEL)?)?;
        if op(STATUS)?.label != CANCELLED { return Err("queued cancellation lost"); }
        checked(op(RELEASE)?)?;
        if op(STATUS)?.label != STALE { return Err("queued slot not retired"); }
        report(format_args!("queued request={id} revoked cancelled retired"));
        return Ok(());
    }
    let read = IpcMsg::with_label(READ).word(0, old).word(1, 1).word(2, 2);
    let id = checked(call(endpoint, read)?)?.words[0];
    let op = |label| call(endpoint, IpcMsg::with_label(label).word(0, id));
    let deadline = monotonic_millis() + 6000;
    loop {
        let status = op(STATUS)?;
        if action == "unplug" && status.label == OFFLINE { break; }
        if status.label != PENDING || monotonic_millis() >= deadline {
            return Err("active action precondition lost");
        }
        if action != "unplug" && status.words[0] == 1 {
            if matches!(action, "revoke" | "issuer") {
                if action == "issuer" {
                    let cap = nameserver_lookup("sunlightd").ok_or("supervisor unavailable")?;
                    super::cmd_stop(cap, "sunlight-sm");
                    if nameserver_lookup("sm").is_some() { return Err("issuer still live"); }
                } else if call(endpoint, IpcMsg::with_label(REVOKE_GRANT).word(0, old))?.label != BUSY {
                    return Err("unexpected active revoke");
                }
                report(format_args!("request={id} {action} observed pending"));
                let original = read_result(endpoint, id, 1, 2, 1024, false)?;
                if original.is_none() { return Err("admitted read lost"); }
                if action == "revoke" {
                    checked(call(endpoint, IpcMsg::with_label(REVOKE_GRANT).word(0, old))?)?;
                }
                if call(endpoint, read)?.label != DENIED
                    || read_result(endpoint, id, 1, 2, 1024, false)? != original
                { return Err("authority loss changed retention or allowed read"); }
                checked(op(RELEASE)?)?;
                report(format_args!("request={id} {action} retained and denied"));
                return Ok(());
            }
            if action == "leave" {
                report(format_args!("request={id} exiting on host edge"));
                return Ok(());
            }
            checked(op(CANCEL)?)?;
            if op(RELEASE)?.label != BUSY { return Err("premature release"); }
            report(format_args!("request={id} premature release denied"));
            if retry(endpoint, IpcMsg::with_label(STATUS).word(0, id))?.label != CANCELLED {
                return Err("lost cancelled outcome");
            }
            for _ in 0..2 {
                checked(op(CANCEL)?)?;
                if op(STATUS)?.label != CANCELLED { return Err("retention changed"); }
            }
            checked(op(RELEASE)?)?;
            if op(RELEASE)?.label != STALE { return Err("duplicate release"); }
            report(format_args!("request={id} retained cancellation verified"));
            return Ok(());
        }
        pause();
    }
    if call(endpoint, read)?.label != OFFLINE { return Err("removed generation accepted read"); }
    checked(op(RELEASE)?)?;
    report(format_args!("request={id} Offline ready for reconnect"));
    replacement(endpoint, list, old, read)
}

fn retained(endpoint: CapabilityToken, port: u64) -> Result<(), &'static str> {
    let list = IpcMsg::with_label(LIST).word(0, port);
    let old = checked(retry(endpoint, list)?)?.words[0];
    let read = IpcMsg::with_label(READ).word(0, old).word(1, 0).word(2, 2);
    let id = checked(call(endpoint, read)?)?.words[0];
    let expected = Some(0x339f9cbf8622f125);
    if read_result(endpoint, id, 0, 2, 1024, false)? != expected {
        return Err("incorrect original payload");
    }
    report(format_args!("retained request={id} grant={old} ready for detach"));
    let deadline = monotonic_millis().saturating_add(6000);
    while call(endpoint, IpcMsg::with_label(INFO).word(0, old))?.label != OFFLINE {
        if monotonic_millis() >= deadline {
            return Err("detach not observed");
        }
        pause();
    }
    if call(endpoint, read)?.label != OFFLINE {
        return Err("removed generation accepted read");
    }
    for _ in 0..2 {
        if call(endpoint, IpcMsg::with_label(CANCEL).word(0, id))?.label != STALE
            || read_result(endpoint, id, 0, 2, 1024, false)? != expected
        {
            return Err("retained outcome changed");
        }
    }
    checked(call(endpoint, IpcMsg::with_label(RELEASE).word(0, id))?)?;
    for op in [STATUS, CANCEL, RELEASE] {
        if call(endpoint, IpcMsg::with_label(op).word(0, id))?.label != STALE {
            return Err("retired identity not stale");
        }
    }
    report(format_args!("retired request={id} ready for reconnect"));
    replacement(endpoint, list, old, read)
}

fn replacement(endpoint: CapabilityToken, list: IpcMsg, old: u64, read: IpcMsg) -> Result<(), &'static str> {
    let expected = Some(0x339f9cbf8622f125);
    let deadline = monotonic_millis().saturating_add(6000);
    loop {
        let reply = call(endpoint, list)?;
        if reply.label == OK {
            if reply.words[0] == old || call(endpoint, read)?.label != STALE {
                return Err("replacement accepted old capability");
            }
            if transact(endpoint, reply.words[0], 0, 2, 1024, false)? != expected {
                return Err("replacement read mismatch");
            }
            return Ok(());
        }
        if monotonic_millis() >= deadline {
            return Err("replacement not observed");
        }
        pause();
    }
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
