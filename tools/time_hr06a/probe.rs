#![no_std]
#![no_main]

extern crate alloc;
mod settlement;
use alloc::{format, vec::Vec};
use core::sync::atomic::{AtomicU64, Ordering::SeqCst};
use sunlight_ipc::monotonic::ClockMode;
use sunlight_ipc::*;
use sunlight_libc::{close, pipe, read, spawn_with_stdio, write_all, Fd};

#[global_allocator]
static ALLOC: sunlight_libc::alloc::SunlightAlloc = sunlight_libc::alloc::SunlightAlloc;

#[panic_handler]
fn panic(info: &core::panic::PanicInfo) -> ! {
    debug_log(&format!("HR06A FAIL {info}"));
    ProcessExit::exit(1)
}

const PATH: &[u8] = b"/mnt/HR06.ELF";
const DEADLINES_US: [u64; 11] = [
    100, 250, 500, 1000, 2000, 5000, 10000, 16667, 33333, 41667, 100000,
];
const MSG: u64 = 0x4852_0600;
const STOP: u64 = MSG + 1;

#[cfg(feature = "transaction_receipts")]
fn transaction(id: u64, stamp: u64, stage: &str) {
    if matches!(id, 555 | 556 | 30016 | u64::MAX) {
        debug_log(&format!("HR06-TX v=1 id={id} stamp={stamp} stage={stage}"));
    }
}

#[cfg(feature = "transaction_receipts")]
fn outcome(id: u64, stamp: u64, result: &Result<IpcMsg, IpcCallError>) {
    transaction(id, stamp, match result {
        Ok(reply) if reply.words[0] == id => "reply-complete",
        Err(IpcCallError::Timeout) => "timeout",
        Err(IpcCallError::Cancelled) => "cancelled",
        Err(IpcCallError::PeerClosed) => "peer-closed",
        _ => "other-result",
    });
}

fn now() -> u64 {
    monotonic_now_ns().unwrap()
}

fn read_u64(fd: Fd) -> Option<u64> {
    let mut bytes = [0; 8];
    let mut at = 0;
    while at < bytes.len() {
        let n = match read(fd, &mut bytes[at..]) {
            Ok(n) => n,
            Err(sunlight_libc::Errno::Again) => continue,
            Err(e) => panic!("{e:?}"),
        };
        if n == 0 {
            assert_eq!(at, 0);
            return None;
        }
        at += n;
    }
    Some(u64::from_le_bytes(bytes))
}

fn put(fd: Fd, value: u64) {
    write_all(fd, &value.to_le_bytes()).unwrap();
}

fn producer(send: CapabilityToken, owner: EndpointId, traced: bool) {
    assert_eq!(
        ipc_recv_until(owner, 0).err(),
        Some(IpcReceiveError::InvalidCapability)
    );
    assert_eq!(
        ipc_recv_until(EndpointId(send.0), 0).err(),
        Some(IpcReceiveError::InvalidCapability)
    );
    put(Fd(1), 1);
    while let Some(id) = read_u64(Fd(0)) {
        let dispatch = read_u64(Fd(0)).unwrap();
        let count = read_u64(Fd(0)).unwrap();
        sleep_until_ns(dispatch).unwrap();
        let mut stamps = Vec::new();
        for index in 0..count {
            let stamp = now();
            let label = if id == u64::MAX { STOP } else { MSG };
            #[cfg(feature = "transaction_receipts")]
            transaction(id.wrapping_add(index), stamp, "submit");
            let status = ipc_call_timeout(
                send,
                IpcMsg::with_label(label)
                    .word(0, id.wrapping_add(index))
                    .word(1, stamp)
                    .with_cap(0, send),
                1500,
            );
            #[cfg(feature = "transaction_receipts")]
            outcome(id.wrapping_add(index), stamp, &status);
            match status {
                Ok(reply) => assert_eq!(reply.words[0], id.wrapping_add(index)),
                Err(IpcCallError::PeerClosed) => {
                    put(Fd(1), 2);
                    return;
                }
                Err(e) => panic!("producer IPC {e:?}, message {id}/{index}"),
            }
            if traced {
                stamps.push((
                    id.wrapping_add(index),
                    stamp,
                    core::array::from_fn::<_, 7, _>(|field| ctl(127, field as u64, 0)),
                ));
            }
        }
        put(Fd(1), 1);
        for (id, request, trace) in stamps {
            debug_log(&format!("HR06A1 send {id} {request} {trace:?}"));
        }
    }
}

struct Peer {
    pid: u64,
    control: Fd,
    ack: Fd,
    send: CapabilityToken,
}

impl Peer {
    fn start(owner: EndpointId) -> Self {
        Self::new(owner, false)
    }

    fn new(owner: EndpointId, traced: bool) -> Self {
        let send = endpoint_bind(owner.0);
        assert_ne!(send, CapabilityToken::INVALID);
        let (input, control) = pipe().unwrap();
        let (ack, output) = pipe().unwrap();
        let send_str = format!("{}", send.0);
        let owner_str = format!("{}", owner.0);
        let pid = spawn_with_stdio(
            PATH,
            &[
                PATH,
                if traced { b"tracesend" } else { b"producer" },
                send_str.as_bytes(),
                owner_str.as_bytes(),
            ],
            Some(input),
            Some(output),
            None,
        )
        .unwrap();
        close(input).unwrap();
        close(output).unwrap();
        assert_eq!(read_u64(ack), Some(1));
        Self {
            pid,
            control,
            ack,
            send,
        }
    }

    fn submit(&self, id: u64, dispatch: u64, count: u64) {
        put(self.control, id);
        put(self.control, dispatch);
        put(self.control, count);
    }

    fn settle(self, expected: u64) {
        close(self.control).unwrap();
        close(self.ack).unwrap();
        assert_eq!(sunlight_libc::waitpid(self.pid).unwrap(), expected);
    }

    fn accept(&self, msg: IpcMsg, id: u64, label: u64) {
        assert_eq!((msg.label, msg.words[0], msg.badge), (label, id, self.pid));
        assert_eq!(msg.cap_count, 1);
        assert_eq!(msg.caps[0], self.send);
        #[cfg(feature = "transaction_receipts")]
        transaction(id, msg.words[1], "delivered");
        ipc_reply_result(IpcMsg::with_label(MSG).word(0, id)).unwrap();
    }
}

fn timeouts(ep: EndpointId) {
    let mut rows = Vec::new();
    for trial in 0..8 {
        for us in DEADLINES_US {
            let start = now();
            let deadline = start + us * 1000;
            assert_eq!(
                ipc_recv_until(ep, deadline).err(),
                Some(IpcReceiveError::Timeout)
            );
            let returned = now();
            assert!(returned >= deadline);
            rows.push(("absolute", trial, us, start, deadline, returned));
            let start = now();
            let ms = us.div_ceil(1000);
            let encoded_ms = monotonic_millis() + ms;
            assert_eq!(
                ipc_recv_timeout_result(ep, ms).err(),
                Some(IpcError::DeadlineExpired)
            );
            rows.push(("legacy", trial, us, start, encoded_ms, now()));
        }
    }
    for (mode, trial, us, start, deadline, returned) in rows {
        debug_log(&format!(
            "HR06A timeout {mode} {trial} {us} {start} {deadline} {returned}"
        ));
    }
}

fn races(ep: EndpointId, peer: &Peer, diagnostics: bool) {
    for id in 1..=36 {
        let start = now();
        let target = start + 20_000_000;
        let (deadline, dispatch) = match id % 4 {
            0 => (0, 0),
            1 => (target, start + 1_000_000),
            2 => (target, target + 20_000_000),
            _ => (target, target),
        };
        peer.submit(id, dispatch, 1);
        if id % 4 == 0 {
            sleep_until_ns(target + 10_000_000).unwrap();
        }
        let entry = now();
        let result = ipc_recv_until(ep, deadline);
        let first_return = now();
        if diagnostics {
            trace(id);
        }
        let (message, outcome) = match result {
            Ok(msg) => (msg, "delivery"),
            Err(IpcReceiveError::Timeout) => {
                assert!(first_return >= deadline);
                (
                    ipc_recv_until(ep, first_return + 800_000_000).unwrap(),
                    "timeout",
                )
            }
            Err(e) => panic!("race result {e:?}"),
        };
        let delivery = now();
        peer.accept(message, id, MSG);
        assert_eq!(read_u64(peer.ack), Some(1));
        assert!(ipc_try_recv(ep).is_none());
        debug_log(&format!(
            "HR06A race {id} {outcome} {entry} {deadline} {dispatch} {} {first_return} {delivery}",
            message.words[1]
        ));
    }
}

fn ctl(op: u64, second: u64, third: u64) -> u64 {
    unsafe { sunlight_libc::sys::syscall3(0x48520a, op, second, third) }
}

fn trace(id: u64) {
    let fields: [u64; 10] = core::array::from_fn(|i| ctl(123, i as u64, 0));
    assert_ne!(fields[0], u64::MAX);
    if fields[2] != 0 {
        assert!(fields[1] <= fields[3] && fields[3] <= fields[4] && fields[4] <= fields[6]);
    }
    debug_log(&format!("HR06A trace {id} {fields:?}"));
}

fn boundary(ep: EndpointId, peer: &Peer) {
    for i in 0..80 {
        let id = 20_000 + i;
        let start = now();
        let deadline = start + 3_000_000;
        let dispatch = deadline - 200_000 + (i % 17) * 25_000;
        peer.submit(id, dispatch, 1);
        let entry = now();
        let first = ipc_recv_until(ep, deadline);
        let returned = now();
        trace(id);
        let (msg, outcome) = match first {
            Ok(msg) => (msg, "delivery"),
            Err(IpcReceiveError::Timeout) => {
                assert!(returned >= deadline);
                (
                    ipc_recv_until(ep, now() + 1_000_000_000).unwrap(),
                    "timeout",
                )
            }
            Err(error) => panic!("boundary receive {error:?}"),
        };
        let received = now();
        peer.accept(msg, id, MSG);
        assert_eq!(read_u64(peer.ack), Some(1));
        assert!(ipc_try_recv(ep).is_none());
        debug_log(&format!(
            "HR06A race {id} {outcome} {entry} {deadline} {dispatch} {} {returned} {received}",
            msg.words[1]
        ));
    }
}

extern "C" fn group_receiver(_arg: *mut u8) -> *mut u8 {
    let ep = endpoint_create();
    assert_ne!(ep.0, 0);
    assert_eq!(ctl(1, 0, 0), 0);
    let deadline = END.load(SeqCst);
    panic!(
        "group worker escaped pending wait: {:?}",
        ipc_recv_until(ep, deadline).err()
    );
}

static LOAD_STOP: AtomicU64 = AtomicU64::new(0);
static LOAD_WORK: [AtomicU64; 4] = [const { AtomicU64::new(0) }; 4];

extern "C" fn compute_worker(arg: *mut u8) -> *mut u8 {
    let index = arg as usize;
    let mut value = index as u64 + 1;
    while LOAD_STOP.load(SeqCst) == 0 {
        for _ in 0..4096 {
            value ^= value << 13;
            value ^= value >> 7;
            value ^= value << 17;
        }
        core::hint::black_box(value);
        LOAD_WORK[index].fetch_add(1, SeqCst);
    }
    arg
}

fn retire_worker(worker: sunlight_libc::thread::JoinHandle, limit: u64) {
    while unsafe { sunlight_libc::sys::syscall3(156, worker.tid.into(), 0, 0) } != 1 {
        assert!(now() < limit, "worker {} was not reaped", worker.tid);
        sleep_for_ns(1_000_000).unwrap();
    }
    sunlight_libc::mman::munmap(worker.stack_base, worker.stack_size).unwrap();
    sunlight_libc::mman::munmap(worker.tls_base, worker.tls_size).unwrap();
}

fn contention(ep: EndpointId) {
    let workers: Vec<_> = (0..4)
        .map(|index| unsafe {
            sunlight_libc::thread::spawn_with_stack(
                compute_worker,
                index as *mut u8,
                128 * 1024,
                false,
            )
            .unwrap()
        })
        .collect();
    timeouts(ep);
    let peers = [Peer::start(ep), Peer::start(ep)];
    let target = now() + 25_000_000;
    const COUNT: u64 = 80;
    for (index, peer) in peers.iter().enumerate() {
        peer.submit(1000 * (index as u64 + 1), target, COUNT);
    }
    let mut received = [0, 0];
    let mut latencies = Vec::new();
    for _ in 0..COUNT * 2 {
        let message = ipc_recv_until(ep, now() + 800_000_000).unwrap();
        let latency = now() - message.words[1];
        let index = peers
            .iter()
            .position(|peer| peer.pid == message.badge)
            .unwrap();
        let id = 1000 * (index as u64 + 1) + received[index];
        peers[index].accept(message, id, MSG);
        received[index] += 1;
        latencies.push((index, id, latency));
    }
    assert_eq!(received, [COUNT, COUNT]);
    assert_eq!(ipc_recv_until(ep, 0).err(), Some(IpcReceiveError::Timeout));
    for peer in peers {
        assert_eq!(read_u64(peer.ack), Some(1));
        peer.settle(0);
    }
    LOAD_STOP.store(1, SeqCst);
    for worker in workers {
        retire_worker(worker, now() + 800_000_000);
    }
    let work = LOAD_WORK.each_ref().map(|counter| counter.load(SeqCst));
    assert!(work.into_iter().all(|count| count > 0));
    for (sender, id, latency) in latencies {
        debug_log(&format!("HR06A contention {sender} {id} {latency}"));
    }
    debug_log(&format!("HR06A load {work:?}"));
}

fn pending(tid: u64) {
    let end = now() + 200_000_000;
    while ctl(124, tid, 0) != 1 {
        assert!(now() < end, "receiver {tid} did not register");
        sleep_for_ns(1_000_000).unwrap();
    }
}

static END: AtomicU64 = AtomicU64::new(0);
static ENDPOINTS: [AtomicU64; 8] = [const { AtomicU64::new(0) }; 8];
static SETTLED: [AtomicU64; 8] = [const { AtomicU64::new(0) }; 8];

extern "C" fn diagnostic_worker(arg: *mut u8) -> *mut u8 {
    let id = arg as usize;
    assert_eq!(ctl(1 + (id as u64 % (ctl(64, 0, 0) - 1)), 0, 0), 0);
    let deadline = END.load(SeqCst);
    if id >= 6 {
        sleep_until_ns(deadline).unwrap();
        assert!(now() >= deadline);
    } else {
        let ep = endpoint_create();
        assert_ne!(ep.0, 0);
        ENDPOINTS[id].store(ep.0, SeqCst);
        let result = ipc_recv_until(ep, deadline);
        let returned = now();
        trace(100 + id as u64);
        match id {
            0 => {
                assert_eq!(result.err(), Some(IpcReceiveError::PeerClosed));
                assert_eq!(
                    ipc_recv_until(ep, 0).err(),
                    Some(IpcReceiveError::InvalidCapability)
                );
            }
            1 => {
                assert_eq!(result.err(), Some(IpcReceiveError::Interrupted));
                assert!(!matches!(ipc_recv_until(ep, 0), Ok(_)));
                let second = now() + 250_000;
                assert_eq!(
                    ipc_recv_until(ep, second).err(),
                    Some(IpcReceiveError::Timeout)
                );
                assert!(now() >= second);
                assert!(endpoint_destroy(ep));
            }
            2 => {
                let msg = result.unwrap();
                assert_eq!((msg.label, msg.words[0]), (MSG, 600));
                ipc_reply_result(IpcMsg::with_label(MSG).word(0, 600)).unwrap();
            }
            _ => {
                assert_eq!(result.err(), Some(IpcReceiveError::Timeout));
                assert!(returned >= deadline);
                let replacement = now() + 500_000;
                assert_eq!(
                    ipc_recv_until(ep, replacement).err(),
                    Some(IpcReceiveError::Timeout)
                );
                assert!(now() >= replacement);
                assert!(endpoint_destroy(ep));
            }
        }
        debug_log(&format!("HR06A worker {id} {deadline} {returned}"));
    }
    SETTLED[id].store(1, SeqCst);
    arg
}

fn diagnostic(fault: u64) {
    use sunlight_libc::thread;
    assert!(ctl(64, 0, 0) >= 2);
    assert_eq!(ctl(0, 0, 0), 0);
    let baseline = ctl(91, 0, 0);
    let deadline = now() + 500_000_000;
    END.store(deadline, SeqCst);
    let workers: Vec<_> = (0..8)
        .map(|id| unsafe {
            thread::spawn_with_stack(diagnostic_worker, id as *mut u8, 128 * 1024, false).unwrap()
        })
        .collect();
    for worker in &workers[..6] {
        pending(worker.tid.into());
    }
    let limit = now() + 200_000_000;
    while ctl(91, 0, 0) != baseline + 8 {
        assert!(now() < limit);
        sleep_for_ns(1_000_000).unwrap();
    }
    let sender = Peer::start(EndpointId(ENDPOINTS[2].load(SeqCst)));
    let before = monotonic_clock_info().unwrap();
    assert_eq!(
        ctl(125, workers[0].tid.into(), ENDPOINTS[0].load(SeqCst)),
        0
    );
    assert_eq!(ctl(124, workers[0].tid.into(), 0), 0);
    let start = now();
    sender.submit(600, start + 1_000_000, 1);
    if fault != 0 && before.generation() == 0 && before.mode == ClockMode::HighResolution {
        assert_ne!(ctl(fault, 0, 0), u64::MAX);
    }
    sunlight_libc::kill(workers[1].tid.into(), 28).unwrap();
    assert_eq!(ctl(124, workers[1].tid.into(), 0), 0);
    assert_eq!(read_u64(sender.ack), Some(1));
    sender.settle(0);
    for (id, worker) in workers.into_iter().enumerate() {
        let end = deadline + 800_000_000;
        while SETTLED[id].load(SeqCst) == 0 {
            assert!(now() < end, "worker {id} remained blocked");
            sleep_for_ns(1_000_000).unwrap();
        }
        retire_worker(worker, end);
    }
    assert_eq!(ctl(91, 0, 0), baseline);
    let after = monotonic_clock_info().unwrap();
    if fault != 0 && before.mode == ClockMode::HighResolution {
        assert_eq!(after.generation(), 1);
    }
    debug_log(&format!("HR06A settle fault={fault} before={before:?} after={after:?} baseline={baseline} final={} deadline={deadline}", ctl(91, 0, 0)));
}

fn frames(ep: EndpointId, peer: &Peer) {
    for (rate, scale) in [(24, 1), (30, 1), (60, 1), (24_000, 1001)] {
        let epoch = now();
        let timing = |frame: u64| epoch + frame * 1_000_000_000 * scale / rate;
        let mut frame = 1;
        let mut calls = 0;
        let mut messages = 0;
        let mut ticks = Vec::new();
        let mut delivery = Vec::new();
        let mut outcome = (0, 0);
        peer.submit(10_000, timing(3), 128);
        while frame <= 12 || messages < 128 {
            let stamp = now();
            while frame <= 12 && stamp >= timing(frame) {
                ticks.push((frame, timing(frame), stamp, messages));
                frame += 1;
            }
            if frame > 12 && messages == 128 {
                break;
            }
            let deadline = if frame <= 12 {
                timing(frame)
            } else {
                stamp + 800_000_000
            };
            calls += 1;
            match ipc_recv_until(ep, deadline) {
                Ok(msg) => {
                    delivery.push(now() - msg.words[1]);
                    peer.accept(msg, 10_000 + messages, MSG);
                    messages += 1;
                }
                Err(IpcReceiveError::Timeout) if frame <= 12 => outcome.0 += 1,
                _ => panic!("event loop missed a message"),
            }
        }
        assert_eq!(read_u64(peer.ack), Some(1));
        peer.submit(u64::MAX, 0, 1);
        let stop = ipc_recv_until(ep, now() + 800_000_000).unwrap();
        peer.accept(stop, u64::MAX, STOP);
        assert_eq!(read_u64(peer.ack), Some(1));
        outcome.1 = delivery.iter().max().copied().unwrap();
        for (frame, deadline, stamp, seen) in ticks {
            debug_log(&format!(
                "HR06A frame {rate} {scale} {frame} {deadline} {stamp} {seen}"
            ));
        }
        for (id, ns) in delivery.into_iter().enumerate() {
            debug_log(&format!("HR06A event {rate} {scale} {id} {ns}"));
        }
        debug_log(&format!(
            "HR06A loop {rate} {scale} {} {messages} {} {}",
            calls + 1,
            outcome.0,
            outcome.1
        ));
    }
}

fn lifecycle(diagnostics: bool) {
    let ep = endpoint_create();
    let peer = Peer::start(ep);
    peer.submit(555, 0, 1);
    sleep_for_ns(30_000_000).unwrap();
    assert!(endpoint_destroy(ep));
    assert_eq!(read_u64(peer.ack), Some(2));
    peer.settle(0);
    assert_eq!(
        ipc_recv_until(ep, 0).err(),
        Some(IpcReceiveError::InvalidCapability)
    );

    let ep = endpoint_create();
    let peer = Peer::start(ep);
    peer.submit(556, 0, 1);
    sleep_for_ns(30_000_000).unwrap();
    sunlight_libc::kill(peer.pid, 9).unwrap();
    peer.settle(137);
    assert_eq!(ipc_recv_until(ep, 0).err(), Some(IpcReceiveError::Timeout));
    #[cfg(feature = "transaction_receipts")]
    debug_log("HR06-TX v=1 id=556 stamp=na stage=killed-reaped-empty");
    assert!(endpoint_destroy(ep));

    let (ack, output) = pipe().unwrap();
    for id in 0..4 {
        let pid = spawn_with_stdio(
            PATH,
            &[
                PATH,
                b"receiver",
                if diagnostics { b"1" } else { b"0" },
                b"0",
            ],
            None,
            Some(output),
            None,
        )
        .unwrap();
        let deadline = read_u64(ack).unwrap();
        if diagnostics {
            pending(pid);
        } else {
            sleep_for_ns(25_000_000).unwrap();
        }
        assert!(now() < deadline);
        sunlight_libc::kill(pid, 9).unwrap();
        assert_eq!(sunlight_libc::waitpid(pid).unwrap(), 137);
        if diagnostics {
            assert_eq!(ctl(124, pid, 0), 0);
        }
        debug_log(&format!("HR06A reaped {id} {pid} {deadline}"));
    }
    if diagnostics {
        let baseline = ctl(91, 0, 0);
        let pid = spawn_with_stdio(
            PATH,
            &[PATH, b"group", b"0", b"0"],
            None,
            Some(output),
            None,
        )
        .unwrap();
        let [a, b] = core::array::from_fn(|_| read_u64(ack).unwrap());
        for tid in [pid, a, b] {
            pending(tid);
        }
        assert_eq!(ctl(91, 0, 0), baseline + 3);
        sunlight_libc::kill(pid, 9).unwrap();
        assert_eq!(sunlight_libc::waitpid(pid).unwrap(), 137);
        for tid in [pid, a, b] {
            assert_eq!(ctl(124, tid, 0), 0);
        }
        assert_eq!(ctl(91, 0, 0), baseline);
        debug_log(&format!("HR06A group-reap {pid} {a} {b} {baseline}"));

        let pid =
            spawn_with_stdio(PATH, &[PATH, b"cut", b"0", b"0"], None, Some(output), None).unwrap();
        let endpoint = EndpointId(read_u64(ack).unwrap());
        pending(pid);
        assert_eq!(ctl(126, pid, endpoint.0), 0);
        let peer = Peer::start(endpoint);
        peer.submit(557, 0, 1);
        assert_eq!(read_u64(peer.ack), Some(2));
        peer.settle(0);
        assert_eq!(sunlight_libc::waitpid(pid).unwrap(), 137);
        assert_eq!(ctl(124, pid, 0), 0);
        assert_eq!(ctl(91, 0, 0), baseline);
        debug_log(&format!("HR06A delivery-reap {pid} {baseline}"));
    }
    close(ack).unwrap();
    close(output).unwrap();
}

#[no_mangle]
extern "C" fn _start(argc: u64, argv: *const *const u8) -> ! {
    let mut args = [""; 4];
    unsafe { sunlight_libc::crt0::collect_utf8_args(argc, argv, &mut args, 128) };
    match args[1] {
        "producer" | "tracesend" => {
            producer(
                CapabilityToken(args[2].parse().unwrap()),
                EndpointId(args[3].parse().unwrap()),
                args[1] == "tracesend",
            );
        }
        "receiver" => {
            if args[2] == "1" {
                assert_eq!(ctl(1, 0, 0), 0);
            }
            let ep = endpoint_create();
            let deadline = now() + 1_000_000_000;
            put(Fd(1), deadline);
            panic!(
                "receiver was not terminated: {:?}",
                ipc_recv_until(ep, deadline).err()
            );
        }
        "group" => {
            assert_eq!(ctl(1, 0, 0), 0);
            let deadline = now() + 2_000_000_000;
            END.store(deadline, SeqCst);
            for _ in 0..2 {
                let worker = unsafe {
                    sunlight_libc::thread::spawn_with_stack(
                        group_receiver,
                        core::ptr::null_mut(),
                        128 * 1024,
                        false,
                    )
                    .unwrap()
                };
                put(Fd(1), worker.tid.into());
            }
            let endpoint = endpoint_create();
            assert_ne!(endpoint.0, 0);
            panic!(
                "group owner escaped pending wait: {:?}",
                ipc_recv_until(endpoint, deadline).err()
            );
        }
        "cut" => {
            assert_eq!(ctl(1, 0, 0), 0);
            let endpoint = endpoint_create();
            assert_ne!(endpoint.0, 0);
            put(Fd(1), endpoint.0);
            let deadline = now() + 2_000_000_000;
            panic!(
                "delivery-cut receiver escaped pending wait: {:?}",
                ipc_recv_until(endpoint, deadline).err()
            );
        }
        "load" => {
            let ep = endpoint_create();
            assert_ne!(ep.0, 0);
            contention(ep);
            assert!(endpoint_destroy(ep));
            debug_log("HR06A done");
        }
        "settle" | "processes" | "fifo" | "stress" | "cadence" | "early" | "sender" | "reuse"
        | "cross" | "events" | "control" | "matched" | "reap" | "compare" | "retire" | "extended" => {
            settlement::run(args[1])
        }
        "repchild" => settlement::child(),
        _ => {
            let fault = match args[1] {
                "freeze" => 69,
                "jump" => 70,
                _ => 0,
            };
            let diagnostics = matches!(args[1], "diag" | "freeze" | "jump");
            if diagnostics {
                assert_eq!(ctl(0, 0, 0), 0);
            }
            debug_log(&format!(
                "HR06A start {:?}",
                monotonic_clock_info().unwrap()
            ));
            let ep = endpoint_create();
            assert_ne!(ep.0, 0);
            assert_eq!(
                ipc_recv_until(ep, u64::MAX).err(),
                Some(IpcReceiveError::InvalidArgument)
            );
            assert_eq!(ipc_recv_until(ep, 0).err(), Some(IpcReceiveError::Timeout));
            assert_eq!(
                ipc_recv_until(EndpointId(0), 0).err(),
                Some(IpcReceiveError::InvalidCapability)
            );
            timeouts(ep);
            let peer = Peer::start(ep);
            races(ep, &peer, diagnostics);
            if diagnostics {
                boundary(ep, &peer);
            }
            frames(ep, &peer);
            peer.settle(0);
            assert!(endpoint_destroy(ep));
            lifecycle(diagnostics);
            if diagnostics {
                diagnostic(fault);
            }
            debug_log("HR06A done");
        }
    }
    ProcessExit::exit(0)
}
