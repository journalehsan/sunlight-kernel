use super::*;
use sunlight_libc::thread::JoinHandle;

const SECOND: u64 = 1_000_000_000;
const WINDOW: u64 = 360_000_000;
const TRACE_FIELDS: [u64; 16] = [0, 1, 2, 3, 4, 5, 6, 7, 10, 11, 12, 13, 14, 15, 16, 17];
const DELIVERY: u64 = 0;
const TIMEOUT: u64 = 8;
const CLOSED: u64 = 10;
const INTERRUPTED: u64 = 11;
const LEGACY: u64 = 30;
const SLEEP: u64 = 31;
const INTERRUPT_SLEEP: u64 = 32;

static ENDPOINT: [AtomicU64; 8] = [const { AtomicU64::new(0) }; 8];
static TARGET: [AtomicU64; 8] = [const { AtomicU64::new(0) }; 8];
static EXPECT: [AtomicU64; 8] = [const { AtomicU64::new(0) }; 8];
static MESSAGE: [AtomicU64; 8] = [const { AtomicU64::new(0) }; 8];
static FINISHED: [AtomicU64; 8] = [const { AtomicU64::new(0) }; 8];

fn until(mut predicate: impl FnMut() -> bool) {
    let limit = now() + 4 * SECOND;
    while !predicate() {
        assert!(now() < limit, "fixture handshake did not complete");
        sleep_for_ns(1_000_000).unwrap();
    }
}

fn identity(tid: u64) -> [u64; 3] {
    core::array::from_fn(|field| ctl(130, tid, 24 + field as u64))
}

fn trace_row() -> [u64; TRACE_FIELDS.len()] {
    TRACE_FIELDS.map(|field| ctl(123, field, 0))
}

fn deadline_trace(id: u64, returned: u64) {
    let trace = trace_row();
    if trace[2] != 0 {
        assert!(trace[1] <= trace[3] && trace[3] <= trace[4] && trace[4] <= trace[6]);
        assert_eq!(trace[15], 1);
    }
    debug_log(&format!("HR06A1 receive {id} {returned} {trace:?}"));
    let extra = [18, 19, 20, 21, 22, 23].map(|field| ctl(123, field, 0));
    debug_log(&format!("HR06A1 extra {id} {extra:?}"));
}

extern "C" fn waiter(arg: *mut u8) -> *mut u8 {
    let index = arg as usize;
    let cpu = 1 + index as u64 % (ctl(64, 0, 0) - 1);
    assert_eq!(ctl(cpu, 0, 0), 0);
    let expected = EXPECT[index].load(SeqCst);
    let mut deadline = TARGET[index].load(SeqCst);
    if matches!(expected, SLEEP | INTERRUPT_SLEEP) {
        ENDPOINT[index].store(u64::MAX, SeqCst);
        let result = sleep_until_ns(deadline);
        assert_eq!(result.is_ok(), expected == SLEEP);
        if expected == SLEEP {
            assert!(now() >= deadline);
        }
    } else {
        let endpoint = endpoint_create();
        assert_ne!(endpoint.0, 0);
        ENDPOINT[index].store(endpoint.0, SeqCst);
        let id = MESSAGE[index].load(SeqCst);
        if expected == TIMEOUT && id >= 40_000 {
            deadline = now() + 750_000_000;
        }
        let result = if expected == LEGACY {
            Ok(ipc_recv_result(endpoint).unwrap())
        } else {
            ipc_recv_until(endpoint, deadline)
        };
        let returned = now();
        if expected != LEGACY {
            deadline_trace(id, returned);
        }
        match expected {
            DELIVERY | LEGACY => {
                let msg = result.unwrap();
                assert_eq!((msg.label, msg.words[0]), (STOP, id));
                #[cfg(feature = "transaction_receipts")]
                transaction(id, msg.words[1], "delivered");
                ipc_reply_result(IpcMsg::with_label(STOP).word(0, id)).unwrap();
            }
            TIMEOUT => {
                assert_eq!(result.err(), Some(IpcReceiveError::Timeout));
                assert!(returned >= deadline);
            }
            CLOSED => assert_eq!(result.err(), Some(IpcReceiveError::PeerClosed)),
            INTERRUPTED => assert_eq!(result.err(), Some(IpcReceiveError::Interrupted)),
            _ => unreachable!(),
        }
        if expected != CLOSED {
            assert!(ipc_try_recv(endpoint).is_none());
            assert!(endpoint_destroy(endpoint));
        }
        assert_eq!(
            ipc_recv_until(endpoint, 0).err(),
            Some(IpcReceiveError::InvalidCapability)
        );
        debug_log(&format!(
            "HR06A1 outcome {id} {expected} {deadline} {returned}"
        ));
    }
    FINISHED[index].store(1, SeqCst);
    arg
}

fn start(index: usize, expected: u64, deadline: u64, id: u64) -> JoinHandle {
    ENDPOINT[index].store(0, SeqCst);
    EXPECT[index].store(expected, SeqCst);
    TARGET[index].store(deadline, SeqCst);
    MESSAGE[index].store(id, SeqCst);
    FINISHED[index].store(0, SeqCst);
    let worker = unsafe {
        sunlight_libc::thread::spawn_with_stack(waiter, index as *mut u8, 128 * 1024, false)
            .unwrap()
    };
    until(|| ENDPOINT[index].load(SeqCst) != 0);
    if expected == LEGACY {
        until(|| ctl(130, worker.tid.into(), 28) == 1);
    } else if !matches!(expected, SLEEP | INTERRUPT_SLEEP) {
        until(|| ctl(124, worker.tid.into(), 0) == 1);
    }
    worker
}

fn stop(endpoint: EndpointId, id: u64) {
    let send = endpoint_bind(endpoint.0);
    assert_ne!(send, CapabilityToken::INVALID);
    let reply = ipc_call_timeout(
        send,
        IpcMsg::with_label(STOP).word(0, id).word(1, now()),
        2000,
    )
    .unwrap();
    assert_eq!((reply.label, reply.words[0]), (STOP, id));
    debug_log(&format!(
        "HR06A1 direct {id} {:?}",
        core::array::from_fn::<_, 7, _>(|field| ctl(127, field as u64, 0))
    ));
}

fn finish(worker: JoinHandle, index: usize) {
    until(|| FINISHED[index].load(SeqCst) == 1);
    retire_worker(worker, now() + 4 * SECOND);
}

fn ownership() -> [u64; 2] {
    [ctl(91, 0, 0), ctl(131, 0, 0)]
}

fn resources() -> [u64; 7] {
    [
        ctl(101, 0, 0),
        ctl(102, 0, 0),
        ctl(103, 0, 0),
        ctl(105, 0, 0),
        ctl(134, 0, 0),
        ctl(134, 1, 0),
        ctl(134, 2, 0),
    ]
}

fn wait_ledger() -> [u64; 9] {
    core::array::from_fn(|index| ctl(133, index as u64, 0))
}

fn irq() -> Vec<u64> {
    [0, 20, 2, 6, 8, 25, 26, 32, 33]
        .into_iter()
        .chain((1..ctl(64, 0, 0)).map(|cpu| 64 + cpu))
        .map(|field| ctl(114, field, 0))
        .collect()
}

fn idle() {
    for scenario in 0..7 {
        let baseline = ownership();
        let deadline = now() + 750_000_000;
        let recipe: &[(u64, u64)] = match scenario {
            0 => &[],
            1 => &[(DELIVERY, 0)],
            2 => &[(DELIVERY, 0), (DELIVERY, 0), (DELIVERY, 0)],
            3 => &[(DELIVERY, 0)],
            4 => &[(TIMEOUT, 1)],
            5 => &[(LEGACY, 0)],
            6 => &[(DELIVERY, 0), (SLEEP, 0), (INTERRUPT_SLEEP, 0)],
            _ => unreachable!(),
        };
        let mut workers = Vec::new();
        for (index, &(mode, periodic)) in recipe.iter().enumerate() {
            let target = if periodic == 1 {
                now() + 110_000_000
            } else {
                deadline
            };
            workers.push(start(
                index,
                mode,
                target,
                30_000 + scenario * 16 + index as u64,
            ));
        }
        let before_dispatch: Vec<_> = workers
            .iter()
            .map(|worker| ctl(130, worker.tid.into(), 23))
            .collect();
        let before = irq();
        let begin = now();
        if matches!(scenario, 3 | 4) {
            for repeat in 0..3 {
                if scenario == 3 {
                    sleep_until_ns(begin + 85_000_000 * (repeat + 1)).unwrap();
                    stop(
                        EndpointId(ENDPOINT[0].load(SeqCst)),
                        30_000 + scenario * 16 + repeat,
                    );
                }
                finish(workers.pop().unwrap(), 0);
                if repeat < 2 {
                    let mode = if scenario == 3 { DELIVERY } else { TIMEOUT };
                    let target = if scenario == 3 {
                        deadline
                    } else {
                        begin + 110_000_000 * (repeat + 2)
                    };
                    workers.push(start(0, mode, target, 30_000 + scenario * 16 + repeat + 1));
                }
            }
        }
        sleep_until_ns(begin + WINDOW).unwrap();
        let end = now();
        let after = irq();
        let after_dispatch: Vec<_> = workers
            .iter()
            .map(|worker| ctl(130, worker.tid.into(), 23))
            .collect();
        if !matches!(scenario, 3 | 4) {
            assert_eq!(
                before_dispatch, after_dispatch,
                "parked task dispatched during idle window"
            );
        }
        let root_before = ctl(132, 0, 0);
        if scenario == 6 {
            sunlight_libc::kill(workers[2].tid.into(), 28).unwrap();
        }
        for (index, worker) in workers.into_iter().enumerate() {
            match recipe[index].0 {
                DELIVERY | LEGACY => stop(
                    EndpointId(ENDPOINT[index].load(SeqCst)),
                    30_000 + scenario * 16 + index as u64,
                ),
                _ => (),
            }
            finish(worker, index);
        }
        assert_eq!(ownership(), baseline);
        let root_after = ctl(132, 0, 0);
        let prior = irq();
        sleep_until_ns(deadline + 35_000_000).unwrap();
        let later = irq();
        assert_eq!(ownership(), baseline);
        debug_log(&format!("HR06A1 idle {scenario} {begin} {end} {deadline} {root_before} {root_after} {before_dispatch:?} {after_dispatch:?}"));
        for (label, counters) in [
            ("before", before),
            ("after", after),
            ("prior", prior),
            ("later", later),
        ] {
            debug_log(&format!("HR06A1 irq {scenario} {label} {counters:?}"));
        }
    }
}

fn fifo() {
    for depth in [1, 4, 8] {
        for release in [false, true] {
            let endpoint = endpoint_create();
            let peers: Vec<_> = (0..depth).map(|_| Peer::start(endpoint)).collect();
            for (index, peer) in peers.iter().enumerate() {
                peer.submit(400 + index as u64, 0, 1);
                until(|| ctl(129, endpoint.0, 1) == index as u64 + 1);
            }
            if !release {
                for (index, peer) in peers.iter().enumerate() {
                    let msg = ipc_recv_until(endpoint, 0).unwrap();
                    let row = trace_row();
                    assert_eq!(row[13], (depth - index) as u64);
                    debug_log(&format!("HR06A1 fifo {depth} {index} {row:?}"));
                    peer.accept(msg, 400 + index as u64, MSG);
                }
            }
            assert!(endpoint_destroy(endpoint));
            let costs = core::array::from_fn::<_, 5, _>(|field| ctl(128, field as u64, 0));
            assert_eq!(costs[0], if release { depth as u64 } else { 0 });
            debug_log(&format!(
                "HR06A1 close {depth} {} {costs:?}",
                u64::from(release)
            ));
            for peer in peers {
                assert_eq!(read_u64(peer.ack), Some(if release { 2 } else { 1 }));
                peer.settle(0);
            }
        }
    }
}

fn worker(index: usize) -> JoinHandle {
    unsafe {
        sunlight_libc::thread::spawn_with_stack(compute_worker, index as *mut u8, 128 * 1024, false)
            .unwrap()
    }
}

fn contention_replay(endpoint: EndpointId, count: usize) {
    LOAD_STOP.store(0, SeqCst);
    let workers: Vec<_> = (0..count).map(worker).collect();
    let peers = [Peer::new(endpoint, true), Peer::new(endpoint, true)];
    let target = now() + 50_000_000;
    let requests = if count == 4 { 80 } else { 24 };
    let base = 100_000 + count as u64 * 1000;
    for (index, peer) in peers.iter().enumerate() {
        peer.submit(base + index as u64 * 100, target, requests);
    }
    let mut received = [0, 0];
    let mut traces = Vec::new();
    for _ in 0..requests * 2 {
        let msg = ipc_recv_until(endpoint, now() + 4 * SECOND).unwrap();
        let returned = now();
        let trace = trace_row();
        let index = peers.iter().position(|peer| peer.pid == msg.badge).unwrap();
        let id = base + index as u64 * 100 + received[index];
        peers[index].accept(msg, id, MSG);
        received[index] += 1;
        traces.push((id, returned, trace));
    }
    LOAD_STOP.store(1, SeqCst);
    assert_eq!(received, [requests; 2]);
    assert!(ipc_try_recv(endpoint).is_none());
    for peer in peers {
        assert_eq!(read_u64(peer.ack), Some(1));
        peer.settle(0);
    }
    for handle in workers {
        retire_worker(handle, now() + 4 * SECOND);
    }
    debug_log(&format!("HR06A1 contention {count} {target} {requests}"));
    for (id, returned, trace) in traces {
        debug_log(&format!("HR06A1 receive {id} {returned} {trace:?}"));
    }
}

fn replacement(cycles: usize) {
    let baseline = ownership();
    LOAD_STOP.store(0, SeqCst);
    let compute = worker(0);
    let mut previous = None;
    let mut last_endpoint_id = None;
    let mut reused = 0;
    for cycle in 0..cycles {
        let expected = [DELIVERY, TIMEOUT, INTERRUPTED, CLOSED][cycle % 4];
        let id = 40_000 + cycle as u64;
        let deadline = now()
            + if expected == TIMEOUT {
                200_000_000
            } else {
                2 * SECOND
            };
        let handle = start(0, expected, deadline, id);
        let tid = u64::from(handle.tid);
        let endpoint = EndpointId(ENDPOINT[0].load(SeqCst));
        let endpoint_id = ctl(129, endpoint.0, 0);
        let endpoint_row = ctl(129, endpoint.0, 3);
        assert_ne!(endpoint_row, u64::MAX);
        let send = endpoint_bind(endpoint.0);
        assert_ne!(send, CapabilityToken::INVALID);
        let coordinates = identity(tid);
        let generation = ctl(130, tid, 2);
        let registered = ctl(130, tid, 19);
        if let Some((old_tid, old, old_endpoint, old_generation, old_send)) = previous {
            assert!(old_generation < generation);
            assert_eq!(ctl(129, old_endpoint, 0), u64::MAX);
            assert_ne!(coordinates[1], old);
            assert_eq!(
                ipc_call_timeout(old_send, IpcMsg::with_label(MSG).word(0, id), 1500).err(),
                Some(IpcCallError::InvalidCapability),
            );
            assert_eq!(ctl(124, tid, 0), 1);
            if tid == old_tid {
                reused += 1;
            }
        }
        if let Some(old) = last_endpoint_id {
            assert!(endpoint_id > old);
        }
        assert_ne!(endpoint_id, u64::MAX);
        match expected {
            DELIVERY => stop(endpoint, id),
            INTERRUPTED => sunlight_libc::kill(tid, 28).unwrap(),
            CLOSED => assert_eq!(ctl(125, tid, endpoint.0), 0),
            _ => (),
        }
        finish(handle, 0);
        assert_eq!(ownership(), baseline);
        assert_eq!(ctl(124, tid, 0), 0);
        assert_eq!(ctl(129, endpoint.0, 0), u64::MAX);
        debug_log(&format!(
            "HR06A1 replace {id} {tid} {coordinates:?} {endpoint_id} {endpoint_row} {generation} {registered}"
        ));
        previous = Some((tid, coordinates[1], endpoint.0, generation, send));
        last_endpoint_id = Some(endpoint_id);
    }
    LOAD_STOP.store(1, SeqCst);
    retire_worker(compute, now() + 4 * SECOND);
    debug_log(&format!("HR06A1 reuse-tid {reused}"));
}

pub(super) fn child() {
    assert_eq!(ctl(1, 0, 0), 0);
    let endpoint = endpoint_create();
    put(Fd(1), endpoint.0);
    let deadline = now() + 3 * SECOND;
    let msg = ipc_recv_until(endpoint, deadline).unwrap();
    deadline_trace(msg.words[0], now());
    ipc_reply_result(IpcMsg::with_label(STOP).word(0, msg.words[0])).unwrap();
    assert!(endpoint_destroy(endpoint));
}

fn processes(count: u64) {
    let baseline = ownership();
    for cycle in 0..count {
        let (input, output) = pipe().unwrap();
        let pid = spawn_with_stdio(PATH, &[PATH, b"repchild"], None, Some(output), None).unwrap();
        close(output).unwrap();
        let ep = EndpointId(read_u64(input).unwrap());
        close(input).unwrap();
        until(|| ctl(124, pid, 0) == 1);
        let id = 50_000 + cycle;
        let coordinates = identity(pid);
        let generation = ctl(130, pid, 2);
        let endpoint_id = ctl(129, ep.0, 0);
        let status = if cycle % 2 == 0 {
            stop(ep, id);
            0
        } else {
            sunlight_libc::kill(pid, 9).unwrap();
            assert_eq!(ctl(130, pid, 7), 137);
            assert_eq!(ctl(130, pid, 17), 0);
            137
        };
        assert_eq!(sunlight_libc::waitpid(pid).unwrap(), status);
        assert_eq!(ownership(), baseline);
        assert_eq!(ctl(129, ep.0, 0), u64::MAX);
        debug_log(&format!(
            "HR06A1 process {id} {pid} {coordinates:?} {endpoint_id} {generation} {status}"
        ));
    }
}

extern "C" fn repeats(arg: *mut u8) -> *mut u8 {
    assert_eq!(ctl(1, 0, 0), 0);
    let endpoint = endpoint_create();
    ENDPOINT[0].store(endpoint.0, SeqCst);
    let mut previous: u64 = 0;
    for attempt in 0..8 {
        let target = (now() + 520_000_000).max(previous + 200_000_000);
        TARGET[0].store(target, SeqCst);
        let message = ipc_recv_until(endpoint, target).unwrap();
        let stamp = now();
        let id = 60_000 + attempt;
        assert!(stamp < target);
        assert_eq!((message.label, message.words[0]), (STOP, id));
        deadline_trace(id, stamp);
        ipc_reply_result(IpcMsg::with_label(STOP).word(0, id)).unwrap();
        previous = target;
    }
    assert!(ipc_try_recv(endpoint).is_none());
    assert!(endpoint_destroy(endpoint));
    FINISHED[0].store(1, SeqCst);
    arg
}

extern "C" fn crossing_receiver(arg: *mut u8) -> *mut u8 {
    assert_eq!(ctl(1, 0, 0), 0);
    let ep = endpoint_create();
    ENDPOINT[0].store(ep.0, SeqCst);
    until(|| TARGET[0].load(SeqCst) != 0);
    let target = now() + 110_000_000;
    assert_eq!(
        ipc_recv_until(ep, target).err(),
        Some(IpcReceiveError::Timeout)
    );
    let first = trace_row();
    assert!(first[3] >= target && first[15] == 1);
    deadline_trace(61000, now());
    FINISHED[0].store(1, SeqCst);
    until(|| ctl(129, ep.0, 1) == 2);
    for id in [61001, 61002] {
        let msg = ipc_recv_until(ep, now() + SECOND).unwrap();
        assert_eq!(msg.words[0], id);
        assert_eq!(trace_row()[2], 0);
        deadline_trace(id, now());
        ipc_reply_result(IpcMsg::with_label(MSG).word(0, id)).unwrap();
    }
    let cancel = now() + 400_000_000;
    assert_eq!(
        ipc_recv_until(ep, cancel).err(),
        Some(IpcReceiveError::Interrupted)
    );
    deadline_trace(61003, now());
    assert!(ipc_try_recv(ep).is_none());
    assert!(endpoint_destroy(ep));
    let next = endpoint_create();
    ENDPOINT[0].store(next.0, SeqCst);
    let msg = ipc_recv_until(next, cancel + SECOND).unwrap();
    assert_eq!(msg.words[0], 61004);
    deadline_trace(61004, now());
    ipc_reply_result(IpcMsg::with_label(STOP).word(0, 61004)).unwrap();
    assert!(ipc_try_recv(next).is_none());
    assert!(endpoint_destroy(next));
    FINISHED[0].store(2, SeqCst);
    arg
}

fn cross() {
    let worker = unsafe {
        sunlight_libc::thread::spawn_with_stack(
            crossing_receiver,
            core::ptr::null_mut(),
            128 * 1024,
            false,
        )
        .unwrap()
    };
    let tid = worker.tid.into();
    until(|| ENDPOINT[0].load(SeqCst) != 0);
    let ep = EndpointId(ENDPOINT[0].load(SeqCst));
    let first = Peer::new(ep, true);
    let second = Peer::new(ep, true);
    TARGET[0].store(1, SeqCst);
    until(|| FINISHED[0].load(SeqCst) == 1);
    first.submit(61001, 0, 1);
    until(|| ctl(129, ep.0, 1) == 1);
    second.submit(61002, 0, 1);
    for peer in [first, second] {
        assert_eq!(read_u64(peer.ack), Some(1));
        peer.settle(0);
    }
    pending(tid);
    let old = ctl(130, tid, 2);
    let deadline = ctl(130, tid, 10);
    sunlight_libc::kill(tid, 28).unwrap();
    until(|| ctl(124, tid, 0) == 1 && ctl(130, tid, 2) > old);
    let generation = ctl(130, tid, 2);
    let dispatch = ctl(130, tid, 23);
    assert!(now() < deadline);
    let before = irq();
    sleep_until_ns(deadline + 5_000_000).unwrap();
    let after = irq();
    assert_eq!(ctl(124, tid, 0), 1);
    assert_eq!(ctl(130, tid, 2), generation);
    assert_eq!(ctl(130, tid, 23), dispatch);
    assert_eq!(ctl(129, ep.0, 0), u64::MAX);
    debug_log(&format!(
        "HR06A2 cross {tid} {:?} {old} {deadline} {generation} {dispatch} {before:?} {after:?}",
        identity(tid)
    ));
    stop(EndpointId(ENDPOINT[0].load(SeqCst)), 61004);
    until(|| FINISHED[0].load(SeqCst) == 2);
    retire_worker(worker, now() + 4 * SECOND);
}

fn events() {
    let ep = endpoint_create();
    let peer = Peer::start(ep);
    for (rate, scale) in [(24, 1), (30, 1), (60, 1), (24000, 1001)] {
        let mut ticks = Vec::with_capacity(120);
        let epoch = now();
        let target = |index: u64| epoch + index * SECOND * scale / rate;
        let before = wait_ledger();
        let mut seen = 0;
        let mut frame = 1;
        let mut calls = 0;
        for (count, dispatch) in [
            (1, target(10) + 2_000_000),
            (1, target(20) - 100_000),
            (256, target(40) - 500_000),
            (0, target(120) + 150_000_000),
        ] {
            let stop = count == 0;
            peer.submit(
                if stop { u64::MAX } else { seen + 1 },
                dispatch,
                count.max(1),
            );
            for _ in 0..count.max(1) {
                loop {
                    let stamp = now();
                    while frame <= 120 && stamp >= target(frame) {
                        ticks.push((frame, stamp - target(frame), seen));
                        frame += 1;
                    }
                    let deadline = if frame <= 120 {
                        target(frame)
                    } else {
                        target(120) + SECOND
                    };
                    calls += 1;
                    match ipc_recv_until(ep, deadline) {
                        Ok(msg) => {
                            if stop {
                                let trace = trace_row();
                                debug_log(&format!("HR06A2 stop {rate} {trace:?}"));
                                assert!(trace[2] > 0 && trace[15] == 1);
                                peer.accept(msg, u64::MAX, STOP);
                            } else {
                                seen += 1;
                                if seen <= 3 {
                                    debug_log(&format!(
                                        "HR06A2 arrival {rate} {seen} {deadline} {} {}",
                                        msg.words[1],
                                        now()
                                    ));
                                }
                                peer.accept(msg, seen, MSG);
                            }
                            break;
                        }
                        Err(IpcReceiveError::Timeout) => assert!(now() >= deadline && frame <= 120),
                        other => panic!("cadence {:?}", other.err()),
                    }
                }
            }
            assert_eq!(read_u64(peer.ack), Some(1));
        }
        let duration = now() - epoch;
        assert_eq!((ticks.len(), seen), (120, 258));
        let after = wait_ledger();
        let delta: [u64; 9] = core::array::from_fn(|index| after[index] - before[index]);
        debug_log(&format!(
            "HR06A2 events {rate} {scale} {epoch} {duration} {calls} {seen} {delta:?}"
        ));
        for (index, late, messages) in ticks {
            debug_log(&format!("HR06A2 tick {rate} {index} {late} {messages}"));
        }
    }
    peer.settle(0);
    assert!(ipc_try_recv(ep).is_none());
    assert!(endpoint_destroy(ep));
}

fn early() {
    let baseline = ownership();
    let receiver = unsafe {
        sunlight_libc::thread::spawn_with_stack(repeats, core::ptr::null_mut(), 128 * 1024, false)
            .unwrap()
    };
    let tid = u64::from(receiver.tid);
    let mut old_generation = 0;
    let mut old_target = 0;
    for attempt in 0..8 {
        let id = 60_000 + attempt;
        until(|| ctl(124, tid, 0) == 1 && ctl(130, tid, 2) > old_generation);
        let generation = ctl(130, tid, 2);
        let target = ctl(130, tid, 10);
        let dispatch_before = ctl(130, tid, 23);
        let before = irq();
        let crossing = old_target > now();
        if crossing {
            sleep_until_ns(old_target + 5_000_000).unwrap();
        }
        let after = irq();
        assert_eq!(ctl(124, tid, 0), 1);
        assert_eq!(ctl(130, tid, 2), generation);
        assert_eq!(ctl(130, tid, 23), dispatch_before);
        assert!(now() < target);
        stop(EndpointId(ENDPOINT[0].load(SeqCst)), id);
        debug_log(&format!(
            "HR06A1 crossing {id} {old_generation} {old_target} {generation} {target} {} {} {dispatch_before} {} {} {} {}",
            u64::from(crossing),
            after[0] - before[0],
            after[1] - before[1],
            after[3] - before[3],
            before[7],
            after[7],
        ));
        old_generation = generation;
        old_target = target;
    }
    finish(receiver, 0);
    sleep_until_ns(old_target + 10_000_000).unwrap();
    assert_eq!(ownership(), baseline);
    timeouts_with_phase();
}

fn timeouts_with_phase() {
    let endpoint = endpoint_create();
    for repeat in 0..12 {
        for phase_ms in [1, 4, 7] {
            let start = now();
            sleep_until_ns(start + phase_ms * 1_000_000).unwrap();
            let start = now();
            let start_ms = monotonic_millis();
            assert_eq!(
                ipc_recv_timeout_result(endpoint, 10).err(),
                Some(IpcError::DeadlineExpired)
            );
            let end = now();
            let end_ms = monotonic_millis();
            let absolute = end + 10_000_000;
            assert_eq!(
                ipc_recv_until(endpoint, absolute).err(),
                Some(IpcReceiveError::Timeout)
            );
            let absolute_end = now();
            assert!(absolute_end >= absolute);
            debug_log(&format!(
                "HR06A1 legacy {repeat} {phase_ms} {start} {start_ms} {end} {end_ms} {absolute} {absolute_end}"
            ));
        }
    }
    assert!(endpoint_destroy(endpoint));
}

pub(super) fn run(mode: &str) {
    assert_eq!(ctl(0, 0, 0), 0);
    let baseline = ownership();
    debug_log(&format!(
        "HR06A1 start {:?} cycles_hz={} baseline={baseline:?}",
        monotonic_clock_info().unwrap(),
        ctl(94, 0, 0)
    ));
    let before = wait_ledger();
    let resources_before = resources();
    match mode {
        "events" => events(),
        "cross" => cross(),
        "settle" => {
            idle();
            replacement(104);
        }
        "reuse" => replacement(12),
        "extended" => replacement(104),
        "retire" => replacement(4),
        "compare" => {
            let ep = endpoint_create();
            for delay in [0, 360_000_000, 110_000_000] {
                let before = irq();
                let start = now();
                if delay == 0 {
                    sleep_until_ns(start + WINDOW).unwrap();
                } else {
                    for index in 1..=WINDOW / delay {
                        let deadline = start + delay * index;
                        assert_eq!(
                            ipc_recv_until(ep, deadline).err(),
                            Some(IpcReceiveError::Timeout)
                        );
                        let trace = trace_row();
                        assert!(trace[3] >= deadline && trace[15] == 1);
                        debug_log(&format!(
                            "HR06A2 expiry {delay} {index} {trace:?} {}",
                            ctl(123, 18, 0)
                        ));
                    }
                    if now() < start + WINDOW {
                        sleep_until_ns(start + WINDOW).unwrap();
                    }
                }
                debug_log(&format!(
                    "HR06A2 compare {delay} {start} {} {before:?} {:?}",
                    now(),
                    irq()
                ));
            }
            assert!(endpoint_destroy(ep));
        }
        "sender" | "control" | "matched" => {
            if mode == "matched" {
                let before = irq();
                sleep_for_ns(WINDOW).unwrap();
                let after = irq();
                sleep_for_ns(430_000_000).unwrap();
                debug_log(&format!("HR06A2 baseline {before:?} {after:?} {:?}", irq()));
            }
            let index = usize::from(mode == "control");
            let worker = start(index, DELIVERY, now() + 750_000_000, 30016);
            let tid = u64::from(worker.tid);
            let ep = EndpointId(ENDPOINT[index].load(SeqCst));
            let send = endpoint_bind(ep.0);
            let inspect = || {
                let receiver =
                    core::array::from_fn::<_, 29, _>(|field| ctl(130, tid, field as u64));
                debug_log(&format!(
                    "HR06A2 receiver {tid} {receiver:?} irq={:?}",
                    irq()
                ));
            };
            inspect();
            sleep_for_ns(WINDOW).unwrap();
            let sleep = [87, 88, 89, 90].map(|op| ctl(op, 0, 0));
            debug_log(&format!(
                "HR06A2 sender-dispatch {} {:?} {sleep:?}",
                sunlight_libc::getpid(),
                identity(sunlight_libc::getpid())
            ));
            inspect();
            let stamp = now();
            #[cfg(feature = "transaction_receipts")]
            transaction(30016, stamp, "submit");
            let reply = ipc_call_timeout(
                send,
                IpcMsg::with_label(STOP).word(0, 30016).word(1, stamp),
                2000,
            );
            let end = now();
            #[cfg(feature = "transaction_receipts")]
            outcome(30016, stamp, &reply);
            let trace = core::array::from_fn::<_, 7, _>(|field| ctl(127, field as u64, 0));
            debug_log(&format!(
                "HR06A2 sender {stamp} {end} {trace:?} {:?} {:?}",
                reply.as_ref().err(),
                wait_ledger()
            ));
            inspect();
            assert_eq!(reply.unwrap().words[0], 30016);
            finish(worker, index);
        }
        "fifo" => fifo(),
        "stress" => {
            let endpoint = endpoint_create();
            for count in [0, 1, 2, 4] {
                contention_replay(endpoint, count);
            }
            assert!(endpoint_destroy(endpoint));
        }
        "cadence" => {
            let endpoint = endpoint_create();
            let peer = Peer::start(endpoint);
            frames(endpoint, &peer);
            peer.settle(0);
            assert!(endpoint_destroy(endpoint));
        }
        "processes" => processes(16),
        "reap" => processes(4),
        "early" => early(),
        _ => unreachable!(),
    }
    assert_eq!(ownership(), baseline);
    let after = wait_ledger();
    let delta: [u64; 9] = core::array::from_fn(|index| after[index] - before[index]);
    assert_eq!(delta[0], delta[1..=5].iter().sum::<u64>() + delta[8]);
    assert_eq!(delta[0] - delta[5], delta[6] + delta[7]);
    debug_log(&format!("HR06A1 ledger {delta:?}"));
    debug_log(&format!("HR06A1 resources before {resources_before:?}"));
    debug_log(&format!("HR06A1 resources after {:?}", resources()));
    debug_log(&format!("HR06A1 settled {baseline:?}"));
    debug_log("HR06A done");
}
