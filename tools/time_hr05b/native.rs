use super::{
    event::{counter, pressure, series},
    *,
};

fn switch(mode: u64) -> bool {
    let handled = counter(29);
    let rejected = counter(27);
    let before = monotonic_now_ns().unwrap();
    assert_eq!(unsafe { syscall3(0x48520a, 116, mode, 0) }, 0);
    let limit = before + 500_000_000;
    loop {
        let after = now();
        assert!(
            after >= before && after < limit,
            "transition {mode} timed out"
        );
        if counter(29) > handled {
            let info = monotonic_clock_info().unwrap();
            debug_log(&format!(
                "B switch {mode} {} {before} {after} {:?} {}",
                ctl(117),
                info.mode,
                info.generation()
            ));
            assert!(ctl(117) == mode || counter(27) > rejected);
            return ctl(117) == mode;
        }
        legacy(1_000_000);
    }
}

fn snap(label: &str) {
    let counters: Vec<_> = (0..=8).chain(20..=30).map(counter).collect();
    debug_log(&format!(
        "B snap {label} {} {} {counters:?}",
        now(),
        ctl(94)
    ));
}

fn phase(us: u64, ns: u64) {
    let start = now();
    let mut end = start;
    let mut completed = 0;
    while end < start + ns {
        if us == 0 {
            legacy(500_000_000);
        } else {
            let target = end + us * 1000;
            sleep_until_ns(target).unwrap();
            assert!(now() >= target);
        }
        end = now();
        completed += 1;
    }
    debug_log(&format!("B phase {us} {start} {end} {completed}"));
    snap(&format!("phase{us}"));
}

fn measure(mode: u64) {
    debug_log(&format!("B begin {mode}"));
    snap("start");
    series(0);
    if option_env!("HR_SHORT").is_none() {
        DONE.store(0, SeqCst);
        let handle =
            unsafe { thread::spawn_with_stack(pressure, core::ptr::null_mut(), 128 * 1024, false) }
                .unwrap();
        series(1);
        DONE.store(1, SeqCst);
        while unsafe { syscall3(156, handle.tid as u64, 0, 0) } != 1 {
            legacy(1_000_000);
        }
        snap("loaded");
        for us in [0, 500, 1000, 41667, 33333, 16667] {
            phase(us, 1_000_000_000);
        }
        for (rate, scale) in [
            (24, 1),
            (25, 1),
            (30, 1),
            (60, 1),
            (24000, 1001),
            (30000, 1001),
        ] {
            let mut frames = Vec::with_capacity(120);
            let start = now();
            for index in 1..=120 {
                let target = start + index * 1_000_000_000 * scale / rate;
                sleep_until_ns(target).unwrap();
                let end = now();
                assert!(end >= target);
                frames.push(end);
            }
            for (index, end) in frames.into_iter().enumerate() {
                debug_log(&format!("E frame {rate} {scale} {index} {start} {end}"));
            }
        }
    }
    batch(8, 1_000_000, 0);
    snap("finish");
    debug_log(&format!("B end {mode}"));
}

fn demote_pending() {
    DONE.store(0, SeqCst);
    END.store(now() + 600_000_000, SeqCst);
    let handle = unsafe { thread::spawn(worker, core::ptr::null_mut()) }.unwrap();
    wait_count(1);
    assert!(switch(1));
    assert_eq!(ctl(91), 1);
    while unsafe { syscall3(156, handle.tid as u64, 0, 0) } != 1 {
        legacy(1_000_000);
    }
    assert_eq!(DONE.load(SeqCst), 1);
    assert!(switch(2));
    assert!(switch(0));
    sleep_for_ns(30_000_000).unwrap();
    assert_eq!(ctl(117), 0);
}

extern "C" fn cancelled_on_bsp(_: *mut u8) -> *mut u8 {
    assert_eq!(ctl(0), 0);
    assert_eq!(ctl(95), 0);
    interrupt(core::ptr::null_mut())
}

fn remote_cancel() {
    assert!(ctl(64) >= 2);
    assert_eq!(ctl(1), 0);
    assert_eq!(ctl(95), 1);
    DONE.store(0, SeqCst);
    let cancelled = ctl(73);
    let handle = unsafe { thread::spawn(cancelled_on_bsp, core::ptr::null_mut()) }.unwrap();
    for index in 1..=8 {
        wait_count(1);
        assert_eq!(ctl(95), 1);
        kill(handle.tid as _, 28).unwrap();
        while DONE.load(SeqCst) < index {
            legacy(1_000_000);
        }
    }
    while unsafe { syscall3(156, handle.tid as u64, 0, 0) } != 1 {
        legacy(1_000_000);
    }
    assert_eq!(DONE.load(SeqCst), 9);
    assert_eq!(ctl(73) - cancelled, 8);
    debug_log("B remote_cancel AP1 BSP0 8");
}

fn process_exit() {
    let cancelled = ctl(73);
    let child = spawn(b"/mnt/CHILD.ELF", &[], None).unwrap();
    wait_count(8);
    kill(child, 9).unwrap();
    assert_eq!(waitpid(child).unwrap(), 137);
    wait_count(0);
    assert_eq!(ctl(73) - cancelled, 8);
    assert_eq!(ctl(108), 0);
    sleep_for_ns(100_000).unwrap();
    debug_log("B process_exit 8");
}

pub(super) fn run() -> ! {
    assert!(switch(0));
    if option_env!("HR_SHORT").is_none() {
        measure(0);
        assert!(switch(1));
        measure(1);
        assert!(switch(0));
    }
    if switch(2) {
        measure(2);
        assert!(counter(25) > 0, "no deadline interrupt consumed");
        if option_env!("HR_REMOTE").is_some() {
            remote_cancel();
        }
        if option_env!("HR_EXIT").is_some() {
            process_exit();
        }
        if option_env!("HR_SOAK").is_some() {
            phase(500, 60_000_000_000);
            for _ in 0..4 {
                demote_pending();
                assert!(switch(2));
            }
        }
        if option_env!("HR_FAULT").is_some() {
            batch(
                8,
                1_000_000,
                if option_env!("HR_FAULT") == Some("freeze") {
                    69
                } else {
                    70
                },
            );
            assert_eq!(ctl(117), 0);
        } else {
            demote_pending();
        }
    } else {
        if switch(1) {
            sleep_for_ns(30_000_000).unwrap();
            assert!(switch(0));
        }
        sleep_for_ns(30_000_000).unwrap();
    }
    snap("restored");
    let stats: Vec<_> = (71..=86).map(ctl).collect();
    debug_log(&format!("E stats {stats:?} {} {}", ctl(91), ctl(108)));
    assert_eq!(stats[0], stats[1] + stats[2]);
    assert_eq!(ctl(91) + ctl(108), 0);
    debug_log("HR done");
    ProcessExit::exit(0)
}
