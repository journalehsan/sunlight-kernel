use super::{
    event::{counter, series},
    *,
};

fn op(code: u64, value: u64) -> u64 {
    unsafe { syscall3(0x48520a, code, value, 0) }
}

fn stat(index: u64) -> u64 {
    op(118, index)
}

fn snapshot(label: &str) {
    let stats: Vec<_> = (0..=35).map(stat).collect();
    let refs: Vec<_> = [0, 1, 5, 6, 8, 20, 25, 27, 29]
        .into_iter()
        .map(counter)
        .collect();
    debug_log(&format!(
        "C snap {label} {} {} {} {} {stats:?} {refs:?}",
        now(),
        ctl(117),
        ctl(66),
        ctl(91)
    ));
}

fn switch(mode: u64) -> bool {
    let before = counter(29);
    assert_eq!(op(116, mode), 0);
    let limit = now() + 2_000_000_000;
    while counter(29) == before {
        assert!(now() < limit);
        legacy(1_000_000);
    }
    ctl(117) == mode
}

fn join(tid: u32) {
    let limit = now() + 5_000_000_000;
    while unsafe { syscall3(156, tid as u64, 0, 0) } != 1 {
        assert!(now() < limit, "join");
        legacy(1_000_000);
    }
}

fn soak(us: u64, seconds: u64) {
    let start = now();
    let mut last = start;
    let mut completed = 0;
    while last - start < seconds * 1_000_000_000 {
        if us == 0 {
            legacy(500_000_000);
        } else {
            let target = last + us * 1000;
            sleep_until_ns(target).unwrap();
            assert!(now() >= target);
        }
        last = now();
        completed += 1;
    }
    debug_log(&format!("C phase {us} {start} {last} {completed}"));
}

fn ipc_load() {
    let endpoint = endpoint_create();
    let started = now();
    let mut pairs = 0;
    while now() - started < 10_000_000_000 {
        assert!(matches!(
            ipc_recv_timeout_result(endpoint, 1),
            Err(IpcError::DeadlineExpired)
        ));
        let target = now() + 100_000;
        sleep_until_ns(target).unwrap();
        assert!(now() >= target);
        pairs += 1;
    }
    debug_log(&format!("C ipc pairs {pairs}"));
}

fn settled() {
    let totals: Vec<_> = (71..=86).map(ctl).collect();
    let resources: Vec<_> = (101..=108).map(ctl).collect();
    debug_log(&format!("C settle {totals:?} {resources:?} {}", ctl(91)));
    assert_eq!(totals[0], totals[1] + totals[2]);
    assert_eq!(ctl(91) + ctl(108), 0);
}

pub(super) fn run() -> ! {
    let profile = option_env!("HR_SUPERVISION").unwrap_or("");
    let kind: u64 = option_env!("HR_C_KIND").unwrap_or("1").parse().unwrap();
    let population: u64 = option_env!("HR_C_COUNT").unwrap_or("0").parse().unwrap();
    debug_log(&format!(
        "C start {profile} {kind} {population} {}",
        ctl(64)
    ));
    assert!(switch(0));
    if profile == "compare" {
        assert!(switch(1));
        series(10);
        assert!(switch(0));
    }
    if !switch(2) {
        snapshot("rejected");
        sleep_for_ns(30_000_000).unwrap();
        settled();
        debug_log("HR done unsupported");
        ProcessExit::exit(0);
    }
    assert!(counter(25) > 0 || ctl(117) == 2);
    snapshot("admitted");
    if profile == "compare" || profile == "baseline" {
        series(20);
    }
    if profile == "ipc" {
        ipc_load();
        snapshot("soak");
        assert_eq!(ctl(117), 2);
        assert_eq!(stat(3), 0);
    }
    if profile == "idle" || profile == "soak" || profile == "contention" {
        let pressure = if profile == "contention" {
            Some(unsafe { thread::spawn(event::pressure, core::ptr::null_mut()) }.unwrap())
        } else {
            None
        };
        soak(
            if profile == "idle" { 0 } else { 500 },
            if profile == "contention" { 10 } else { 60 },
        );
        if let Some(handle) = pressure {
            DONE.store(1, SeqCst);
            join(handle.tid);
        }
        snapshot("soak");
        assert_eq!(ctl(117), 2);
        assert_eq!(stat(3), 0);
    }
    if profile == "baseline" {
        assert!(switch(0));
        settled();
        debug_log("HR done");
        ProcessExit::exit(0);
    }
    if profile == "combined" || profile == "remote" {
        assert_eq!(ctl(1), 0);
        assert_eq!(ctl(95), 1);
    }
    DONE.store(0, SeqCst);
    END.store(now() + 2_000_000_000, SeqCst);
    let mut tids = Vec::new();
    for index in 0..population {
        let handle = unsafe { thread::spawn(worker, (index * 100_000) as *mut u8) }.unwrap();
        tids.push(handle.tid);
    }
    wait_count(population);
    let child = if profile == "lifecycle" {
        let pid = spawn(b"/mnt/CHILD.ELF", &[], None).unwrap();
        wait_count(population + 8);
        Some(pid)
    } else {
        None
    };
    snapshot("pre");
    assert_eq!(op(119, kind), 0);
    if profile == "remote" {
        let limit = now() + 300_000_000;
        while stat(16) == 0 {
            assert!(now() < limit);
            let target = now() + 100_000;
            sleep_until_ns(target).unwrap();
            assert!(now() >= target);
        }
        assert_eq!(stat(34), 1);
    }
    if profile == "combined" {
        let limit = now() + 100_000_000;
        while stat(16) == 0 {
            assert!(now() < limit);
            core::hint::spin_loop();
        }
        assert_ne!(ctl(69), u64::MAX);
    }
    if let Some(pid) = child {
        let limit = now() + 100_000_000;
        while stat(16) == 0 {
            assert!(now() < limit);
            core::hint::spin_loop();
        }
        kill(pid, 9).unwrap();
        assert_eq!(waitpid(pid).unwrap(), 137);
        debug_log("C killed pending child");
    }
    if kind == 4 {
        legacy(500_000_000);
        panic!("blackhole unexpectedly progressed");
    }
    legacy(180_000_000);
    snapshot("post");
    if kind == 3 {
        assert_eq!(ctl(117), 2);
        assert_eq!(stat(3), 0);
    } else {
        assert_eq!(stat(16), kind);
        assert_eq!(stat(4), 1);
        assert_eq!(stat(5), 0);
        assert_ne!(stat(8), 0);
        assert_ne!(stat(9), 0);
        assert_ne!(stat(10), 0);
        assert_eq!(ctl(117), 0);
        assert_eq!(ctl(66), u64::from(profile == "combined"));
        if profile == "stale" {
            let arrivals = counter(0);
            assert_eq!(op(119, 6), 0);
            legacy(20_000_000);
            assert!(counter(0) > arrivals);
            assert_eq!(ctl(117), 0);
            assert_eq!(stat(26) >> 63, 1);
        }
        assert!(!switch(2));
    }
    for tid in tids {
        join(tid);
    }
    assert_eq!(DONE.load(SeqCst), population);
    if profile == "lifecycle" {
        let next = spawn(b"/mnt/CHILD.ELF", &[], None).unwrap();
        wait_count(8);
        kill(next, 9).unwrap();
        assert_eq!(waitpid(next).unwrap(), 137);
        debug_log("C killed post-recovery child");
    }
    if profile == "compare" {
        series(30);
    }
    snapshot("final");
    settled();
    debug_log("HR done");
    ProcessExit::exit(0)
}
