use super::*;
use sunlight_libc::mman::munmap;

fn control(op: u64, arg: u64) -> u64 {
    unsafe { syscall3(0x48520a, op, arg, 0) }
}
fn resources(label: &str) {
    let stats: Vec<_> = (100..=108).map(ctl).collect();
    let waits: Vec<_> = (71..=83).map(ctl).collect();
    debug_log(&format!(
        "A resources {label} {stats:?} {waits:?} {}",
        ctl(91)
    ));
}
fn join(handle: thread::JoinHandle) {
    let end = now() + 5000000000;
    while unsafe { syscall3(156, handle.tid as _, 0, 0) } != 1 {
        assert!(now() < end);
        legacy(1000000)
    }
    munmap(handle.stack_base, handle.stack_size).unwrap();
    munmap(handle.tls_base, handle.tls_size).unwrap();
}
fn spawn_worker(entry: extern "C" fn(*mut u8) -> *mut u8, id: u64) -> thread::JoinHandle {
    unsafe { thread::spawn_with_stack(entry, id as _, 128 * 1024, false) }.unwrap()
}
fn dump(first: u64) {
    let end = ctl(92);
    assert!(end - first < 450);
    // Older diagnostic kernels reject the event count operation.
    let width = if ctl(110) == u64::MAX { 18 } else { 25 };
    for tick in first..end {
        let row: Vec<_> = (0..width)
            .map(|field| control(93, tick * width + field))
            .collect();
        if width == 25 {
            debug_log(&format!("B irq {tick} {:?}", &row[18..]));
            debug_log(&format!("A irq {tick} {:?}", &row[..18]));
        } else {
            debug_log(&format!("A irq {tick} {row:?}"));
        }
    }
    assert!(ctl(92) - first < 512);
}
extern "C" fn sleeper(id: *mut u8) -> *mut u8 {
    let slot = ctl(106);
    let generation = ctl(107);
    control(98, 1);
    while ctl(97) == 0 {
        legacy(1000000)
    }
    let target = ctl(97);
    let start = now();
    sleep_until_ns(target).unwrap();
    let returned = now();
    assert!(returned >= target);
    let trace: Vec<_> = (87..=90).map(ctl).collect();
    debug_log(&format!(
        "A wake {target} {slot} {generation} {start} {trace:?} {returned}"
    ));
    id
}
fn population(count: u64, fault: u64) {
    control(96, 0);
    ctl(99);
    let mut handles = Vec::new();
    let before = ctl(71);
    for index in 0..count {
        match unsafe { thread::spawn_with_stack(sleeper, index as _, 128 * 1024, false) } {
            Ok(handle) => handles.push(handle),
            Err(error) => {
                debug_log(&format!("A rejected {count} {index} {error:?}"));
                break;
            }
        }
    }
    let admitted = handles.len() as u64;
    let limit = now() + 5000000000;
    while ctl(98) != admitted {
        assert!(now() < limit);
        legacy(1000000)
    }
    let first = ctl(92);
    let target = now() + 500000000;
    control(96, target);
    wait_count(admitted);
    let depth = ctl(91);
    assert!(now() < target);
    debug_log(&format!(
        "A batch {count} {admitted} {depth} {target} {} {fault}",
        ctl(71) - before
    ));
    if fault != 0 {
        assert_ne!(ctl(fault), u64::MAX);
    }
    for handle in handles {
        join(handle)
    }
    wait_count(0);
    dump(first);
    resources("batch");
}
fn child() -> ! {
    if ctl(64) > 1 {
        ctl(1);
    }
    if option_env!("HR_B").is_some() {
        for _ in 0..10 {
            if ctl(95) == 1 {
                break;
            }
            legacy(1000000);
        }
    }
    let cpu = ctl(95);
    debug_log(&format!("A child {cpu} {} {}", ctl(106), ctl(107)));
    control(98, 1);
    while ctl(97) == 0 {
        legacy(1000000)
    }
    if option_env!("HR_GROUP").is_some() {
        let _first = spawn_worker(group_wait, 0);
        let _second = spawn_worker(group_wait, 1);
    }
    sleep_until_ns(ctl(97)).unwrap();
    if option_env!("HR_B").is_some() {
        control(98, 1);
        sleep_for_ns(20000000).unwrap();
        sleep_for_ns(5000000000).unwrap();
    }
    ProcessExit::exit(3)
}
fn races() {
    ctl(0);
    for cycle in 0..100 {
        control(96, 0);
        ctl(99);
        let pid = spawn(b"/mnt/CHILD.ELF", &[], None).unwrap();
        let limit = now() + 5000000000;
        while ctl(98) == 0 {
            assert!(now() < limit);
            legacy(1000000)
        }
        if cycle % 2 == 1 {
            control(96, now() + 3000000000);
            wait_count(1);
        }
        let cpu = ctl(95);
        kill(pid, 9).unwrap();
        assert_eq!(waitpid(pid).unwrap(), 137);
        wait_count(0);
        debug_log(&format!(
            "A kill {cycle} {pid} {cpu} {} {} {}",
            ctl(71),
            ctl(72),
            ctl(73)
        ));
    }
}
extern "C" fn stress(id: *mut u8) -> *mut u8 {
    for _ in 0..320 {
        sleep_until_ns(0).unwrap();
        let end = now() + 1000000;
        sleep_until_ns(end).unwrap();
        assert!(now() >= end);
    }
    DONE.fetch_add(1, SeqCst);
    id
}
static STOP: AtomicU64 = AtomicU64::new(0);
static VICTIM: AtomicU64 = AtomicU64::new(0);
extern "C" fn background(arg: *mut u8) -> *mut u8 {
    let kind = arg as u64;
    let mut ops = 0u64;
    let endpoint = if kind == 3 {
        Some(endpoint_create())
    } else {
        None
    };
    DONE.fetch_add(1, SeqCst);
    while STOP.load(SeqCst) == 0 {
        match kind {
            0 => legacy(500000000),
            1 => {
                core::hint::black_box(ops.wrapping_mul(997));
            }
            2 => {
                core::hint::black_box(now());
            }
            3 => assert!(matches!(
                ipc_recv_timeout_result(endpoint.unwrap(), 5),
                Err(IpcError::DeadlineExpired)
            )),
            4 => sleep_for_ns(1000000).unwrap(),
            5 => {
                let _ = sleep_for_ns(50000000);
            }
            6 => {
                legacy(1000000);
                let _ = kill(VICTIM.load(SeqCst) as _, 28);
            }
            _ => legacy(1000000),
        }
        ops += 1;
    }
    debug_log(&format!("A load {kind} {ops}"));
    arg
}
fn contention() {
    for (phase, kinds) in [
        ("idle", &[][..]),
        ("cpu", &[1]),
        ("sys", &[2]),
        ("ipc", &[3]),
        ("wait", &[4]),
        ("cancel", &[5, 6]),
        ("mixed", &[1, 2, 3, 4, 7]),
        ("legacy", &[7]),
    ] {
        STOP.store(0, SeqCst);
        DONE.store(0, SeqCst);
        let mut handles = Vec::new();
        for &kind in kinds {
            let handle = spawn_worker(background, kind);
            if kind == 5 {
                VICTIM.store(handle.tid as _, SeqCst);
            }
            handles.push(handle);
        }
        if option_env!("HR_MATCH").is_some() {
            while handles.len() < 5 {
                handles.push(spawn_worker(background, 0));
            }
        }
        while DONE.load(SeqCst) < handles.len() as u64 {
            legacy(1000000)
        }
        let first = ctl(92);
        let mut samples = Vec::with_capacity(40);
        for _ in 0..40 {
            let start = now();
            let target = start + 5000000;
            sleep_until_ns(target).unwrap();
            let returned = now();
            assert!(returned >= target);
            samples.push([start, target, ctl(87), ctl(88), ctl(89), ctl(90), returned]);
        }
        let last = ctl(92);
        STOP.store(1, SeqCst);
        for handle in handles {
            join(handle)
        }
        debug_log(&format!("A phase {phase} {first} {last}"));
        for sample in samples {
            debug_log(&format!("A sample {phase} {sample:?}"));
        }
        dump(first);
        resources(phase);
    }
}
pub fn run() -> ! {
    if option_env!("HR_CHILD").is_some() {
        child()
    }
    debug_log(&format!(
        "HR start {:?} {}",
        monotonic_clock_info().unwrap().mode,
        ctl(94)
    ));
    resources("start");
    if option_env!("HR_GROUP").is_some() {
        ctl(0);
        ctl(109);
        for _ in 0..8 {
            let pid = launch();
            control(96, now() + 5000000000);
            wait_count(3);
            kill(pid, 9).unwrap();
            assert_eq!(waitpid(pid).unwrap(), 137);
            wait_count(0);
            debug_log(&format!("B group {pid}"));
        }
        legacy(100000000);
        events("group");
        assert_eq!(ctl(71), 24);
        assert_eq!(ctl(73), 24);
    } else if option_env!("HR_IRQ").is_some() {
        for _ in 0..3 {
            let first = ctl(92);
            for _ in 0..40 {
                legacy(5000000);
            }
            dump(first);
            for count in [1, 8, 16, 28] {
                population(count, 0);
            }
        }
    } else if option_env!("HR_B").is_some() && option_env!("HR_LOAD").is_some() {
        let mut parked = Vec::new();
        if option_env!("HR_MATCH").is_some() {
            for _ in 0..5 {
                parked.push(spawn_worker(background, 0));
            }
            while DONE.load(SeqCst) < 5 {
                legacy(1000000)
            }
        }
        let first = ctl(92);
        for _ in 0..40 {
            legacy(5000000)
        }
        debug_log(&format!("A phase empty {first} {}", ctl(92)));
        dump(first);
        STOP.store(1, SeqCst);
        for worker in parked {
            join(worker)
        }
        contention();
        for count in [1, 8, 16, 27] {
            population(count, 0)
        }
    } else if option_env!("HR_B").is_some() {
        boundary();
        overlap(0);
        overlap(if option_env!("HR_JUMP").is_some() {
            113
        } else {
            112
        });
    } else if option_env!("HR_LOAD").is_some() {
        contention();
    } else {
        for count in [1, 8, 16, 31, 32, 33] {
            population(count, 0);
        }
        if ctl(66) == 0 {
            population(
                16,
                if option_env!("HR_JUMP").is_some() {
                    70
                } else {
                    69
                },
            );
        }
        if option_env!("HR_FULL").is_some() {
            DONE.store(0, SeqCst);
            let workers: Vec<_> = (0..16).map(|id| spawn_worker(stress, id)).collect();
            for handle in workers {
                join(handle)
            }
            assert_eq!(DONE.load(SeqCst), 16);
            resources("stress");
            races();
            resources("races");
            drift();
        }
    }
    resources("end");
    assert_eq!(ctl(71), ctl(72) + ctl(73));
    assert_eq!(ctl(108), 0);
    debug_log(&format!(
        "HR done {:?}",
        monotonic_clock_info().unwrap().mode
    ));
    ProcessExit::exit(0)
}

fn events(label: &str) {
    let n = ctl(110);
    assert!(n <= 512);
    for index in 0..n {
        let row: Vec<_> = (0..11)
            .map(|field| control(111, index * 11 + field))
            .collect();
        debug_log(&format!("B event {label} {index} {row:?}"));
    }
}
fn launch() -> u64 {
    control(96, 0);
    ctl(99);
    let pid = spawn(b"/mnt/CHILD.ELF", &[], None).unwrap();
    let limit = now() + 5000000000;
    while ctl(98) == 0 {
        assert!(now() < limit);
        legacy(1000000);
    }
    pid
}
fn boundary() {
    ctl(0);
    ctl(109);
    for i in 0..32 {
        let pid = launch();
        let kind = i % 4;
        if kind != 0 {
            let target = now() + if kind == 1 { 1000000000 } else { 60000000 };
            let registered = ctl(71);
            let expired = ctl(72);
            control(96, target);
            wait_count(1);
            if kind >= 2 {
                let limit = target + 2000000000;
                while ctl(72) == expired || (kind == 3 && ctl(71) < registered + 2) {
                    assert!(now() < limit);
                }
            }
        }
        let cpu = ctl(95);
        kill(pid as _, 9).unwrap();
        assert_eq!(waitpid(pid as _).unwrap(), 137);
        wait_count(0);
        debug_log(&format!(
            "B kill {kind} {pid} {cpu} {} {} {}",
            ctl(71),
            ctl(72),
            ctl(73)
        ));
    }
    legacy(100000000);
    events("race");
    resources("race");
}
extern "C" fn pending(arg: *mut u8) -> *mut u8 {
    let target = ctl(97);
    let result = sleep_until_ns(target);
    let returned = now();
    if (arg as usize) < 2 {
        assert_eq!(result, Err(SleepError::Interrupted));
    } else {
        result.unwrap();
        assert!(returned >= target);
    }
    debug_log(&format!(
        "B return {} {target} {returned} {result:?}",
        arg as usize
    ));
    arg
}
fn overlap(fault: u64) {
    ctl(109);
    let pid = launch();
    let target = now() + 1200000000;
    control(96, target);
    let workers: Vec<_> = (0..6).map(|id| spawn_worker(pending, id)).collect();
    wait_count(7);
    let before = ctl(66);
    let cut = if fault != 0 && before == 0 {
        let cut = control(fault, workers[0].tid as _);
        for _ in 0..500 {
            if ctl(66) == 1 {
                break;
            }
            legacy(1000000);
        }
        assert_eq!(ctl(66), 1);
        cut
    } else {
        kill(workers[0].tid as _, 28).unwrap();
        before
    };
    let after = ctl(66);
    kill(workers[1].tid as _, 28).unwrap();
    kill(pid as _, 9).unwrap();
    assert_eq!(waitpid(pid as _).unwrap(), 137);
    debug_log(&format!(
        "B recovery {pid} {fault} {before} {cut} {after} {}",
        ctl(91)
    ));
    for worker in workers {
        join(worker)
    }
    wait_count(0);
    legacy(50000000);
    events("clock");
    resources("clock");
}

extern "C" fn group_wait(_: *mut u8) -> *mut u8 {
    ctl(1);
    legacy(1000000);
    sleep_until_ns(ctl(97)).unwrap();
    panic!("group borrower unexpectedly resumed")
}
