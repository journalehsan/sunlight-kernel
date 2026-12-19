#![no_std]
#![no_main]

extern crate alloc;
use alloc::format;
use sunlight_ipc::*;
use sunlight_telemetry::{ProcessSnapshot, ProcessState, Telemetry};
use sunlight_tz::{TimeClient, TzClient};

const SECOND: u64 = 1_000_000_000;
const PATH: &[u8] = b"/mnt/Y2038.ELF";
const TOKEN: u64 = 0x2038;

#[global_allocator]
static ALLOC: sunlight_libc::alloc::SunlightAlloc = sunlight_libc::alloc::SunlightAlloc;

#[panic_handler]
fn panic(info: &core::panic::PanicInfo) -> ! {
    debug_log(&format!("Y2038 FAIL {info}"));
    ProcessExit::exit(1)
}

fn now() -> u64 {
    monotonic_now_ns().unwrap()
}

fn process(telemetry: &Telemetry, pid: u64) -> Option<ProcessSnapshot> {
    let snapshot = telemetry.snapshot();
    snapshot.procs[..snapshot.proc_count]
        .iter()
        .find(|proc| u64::from(proc.pid) == pid)
        .copied()
}

fn await_blocked(telemetry: &mut Telemetry, sleep: u64, timeout: u64, message: u64, until: u64) {
    loop {
        telemetry.poll();
        if [sleep, timeout, message].into_iter().all(|pid| {
            process(telemetry, pid).is_some_and(|proc| proc.state == ProcessState::Blocked)
        }) {
            return;
        }
        assert!(now() < until, "workers did not enter blocked state");
        sleep_for_ns(10_000_000).unwrap();
    }
}

fn send_word(descriptor: sunlight_libc::Fd, value: u64) {
    sunlight_libc::write_all(descriptor, &value.to_le_bytes()).unwrap();
}

fn read_word(descriptor: sunlight_libc::Fd) -> u64 {
    use sunlight_libc::{read, Errno};
    let mut bytes = [0; 8];
    let mut offset = 0;
    while offset < bytes.len() {
        match read(descriptor, &mut bytes[offset..]) {
            Ok(0) => panic!("worker closed the pipe"),
            Ok(count) => offset += count,
            Err(Errno::Again) => sleep_for_ns(10_000_000).unwrap(),
            Err(error) => panic!("{error:?}"),
        }
    }
    u64::from_le_bytes(bytes)
}

fn worker(kind: &str, deadline: u64) {
    use sunlight_libc::Fd;
    let start = now();
    match kind {
        "sleep" => {
            send_word(Fd(1), 0);
            sleep_until_ns(deadline).unwrap();
            assert!(now() >= deadline);
        }
        "timeout" | "message" => {
            let endpoint = endpoint_create();
            assert_ne!(endpoint.0, 0);
            let send = endpoint_bind(endpoint.0);
            assert_ne!(send, CapabilityToken::INVALID);
            send_word(Fd(1), send.0);
            let result = ipc_recv_until(endpoint, deadline);
            if kind == "timeout" {
                assert_eq!(result.err(), Some(IpcReceiveError::Timeout));
                assert!(now() >= deadline);
            } else {
                let message = result.unwrap();
                assert_eq!((message.label, message.words[0]), (TOKEN, deadline));
                assert!(now() < deadline);
                ipc_reply_result(IpcMsg::with_label(TOKEN).word(0, deadline)).unwrap();
            }
            assert!(ipc_try_recv(endpoint).is_none());
            assert!(endpoint_destroy(endpoint));
            assert_eq!(
                ipc_recv_until(endpoint, 0).err(),
                Some(IpcReceiveError::InvalidCapability)
            );
        }
        _ => unreachable!(),
    }
    debug_log(&format!(
        "Y2038 completion kind={kind} pid={} start={start} deadline={deadline} returned={}",
        getpid(),
        now()
    ));
}

fn arm(kind: &str, deadline: u64) -> (u64, CapabilityToken) {
    let (input, output) = sunlight_libc::pipe().unwrap();
    let tag = format!("{deadline}");
    let pid =
        sunlight_libc::spawn(PATH, &[PATH, kind.as_bytes(), tag.as_bytes()], Some(output)).unwrap();
    sunlight_libc::close(output).unwrap();
    let cap = read_word(input);
    sunlight_libc::close(input).unwrap();
    (pid, CapabilityToken(cap))
}

fn qualify() {
    let mut telemetry = Telemetry::init().unwrap();
    let client = TimeClient::connect().unwrap();
    let before = client.get_utc().unwrap();
    let tz = TzClient::connect().unwrap();
    let initial = tz.get_local_time().unwrap();
    debug_log(&format!(
        "Y2038 begin utc={before} local_year={}",
        initial.year
    ));
    for case in 0..6 {
        let start = now();
        let deadline = start + 16 * SECOND;
        let (sleeper, _) = arm("sleep", deadline);
        let (timeout, _) = arm("timeout", deadline);
        let (receiver, send) = arm("message", deadline);
        await_blocked(
            &mut telemetry,
            sleeper,
            timeout,
            receiver,
            deadline - 3 * SECOND,
        );
        let waiting = now();
        assert!(waiting >= start);
        let sample = telemetry.snapshot();
        let sampled_mono = sample.time_diagnostics.monotonic_ns;
        let own = process(&telemetry, getpid()).unwrap();
        let current_wall = client.get_utc().unwrap();
        debug_log(&format!("Y2038 armed case={case} monotonic={waiting} deadline={deadline} utc={current_wall} version={} seq={} pid={} uptime={} sleeper={sleeper} timeout={timeout} receiver={receiver}",
                           sample.accounting_version, sample.sequence, own.pid, own.uptime_secs));
        assert_eq!(sample.accounting_version, 6);
        let flags = if matches!(case, 2..=5) {
            TimeMsg::SYNC_FLAG_FORCE
        } else {
            0
        };
        let status = client.sync_now_with_flags(flags).unwrap();
        let stepped = now();
        assert!(stepped >= waiting && stepped < deadline);
        assert!(status.ntp_synced);
        assert_ne!(status.last_sync_unix, 0);
        let mut ts = sunlight_libc::time::Timespec {
            tv_sec: 0,
            tv_nsec: 0,
        };
        assert_eq!(
            unsafe {
                sunlight_libc::time::clock_gettime(sunlight_libc::time::CLOCK_REALTIME, &mut ts)
            },
            0
        );
        assert!(ts.tv_sec.abs_diff(status.last_sync_unix as i64) <= 1);
        let ack =
            ipc_call_timeout(send, IpcMsg::with_label(TOKEN).word(0, deadline), 1000).unwrap();
        assert_eq!((ack.label, ack.words[0]), (TOKEN, deadline));
        let mut previous = now();
        let mut observations = 0;
        while previous < deadline {
            let current = now();
            assert!(current >= previous);
            previous = current;
            observations += 1;
            if current < deadline {
                sleep_until_ns(current.saturating_add(20_000_000).min(deadline)).unwrap();
            }
        }
        for pid in [receiver, timeout, sleeper] {
            assert_eq!(sunlight_libc::waitpid(pid).unwrap(), 0);
        }
        assert!(ipc_call_timeout(send, IpcMsg::with_label(TOKEN), 100).is_err());
        telemetry.poll();
        let new = telemetry.snapshot();
        let after = process(&telemetry, getpid()).unwrap();
        assert!(after.cpu_ticks >= own.cpu_ticks);
        assert!(after.uptime_secs >= own.uptime_secs);
        assert!(new.time_diagnostics.monotonic_ns >= sampled_mono);
        debug_log(&format!("Y2038 cycle case={case} step_observed={stepped} deadline={deadline} observations={observations} utc={} nanos={} status={} new_seq={} scheduler_ticks_before={} scheduler_ticks_after={}",
                           ts.tv_sec, ts.tv_nsec, status.state_label(), new.sequence,
                           own.cpu_ticks, after.cpu_ticks));
    }
    debug_log("Y2038 PASS");
}

#[no_mangle]
extern "C" fn _start(argc: u64, argv: *const *const u8) -> ! {
    let mut args = [""; 3];
    unsafe { sunlight_libc::crt0::collect_utf8_args(argc, argv, &mut args, 128) };
    if args[1].is_empty() {
        qualify();
    } else {
        worker(args[1], args[2].parse().unwrap());
    }
    ProcessExit::exit(0)
}
