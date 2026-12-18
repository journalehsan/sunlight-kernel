use super::*;
pub(super) fn counter(index: u64) -> u64 {
    unsafe { syscall3(0x48520a, 114, index, 0) }
}
fn snap(label: &str) {
    let data: Vec<_> = (0..=8).chain(20..=22).map(counter).collect();
    debug_log(&format!("E snap {label} {} {} {data:?}", now(), ctl(94)));
}
pub(super) fn series(load: u64) {
    for us in [
        100, 250, 500, 1000, 2000, 5000, 10000, 16667, 33333, 41667, 100000,
    ] {
        let mut rows = Vec::new();
        for index in 0..if us < 10000 { 100 } else { 10 } {
            let start = now();
            let target = start + us * 1000;
            sleep_until_ns(target).unwrap();
            let end = now();
            assert!(end >= target);
            let mut values = [
                start,
                target,
                ctl(87),
                ctl(88),
                ctl(89),
                ctl(90),
                end,
                0,
                0,
                0,
                0,
            ];
            if values[3] > 0 {
                assert!(values[3] >= target);
                for field in 0..4 {
                    values[7 + field] = counter(16 + field as u64);
                }
            }
            rows.push((index, values));
        }
        for (index, values) in rows {
            debug_log(&format!("E wait {load} {us} {index} {values:?}"));
        }
    }
}
pub(super) extern "C" fn pressure(_: *mut u8) -> *mut u8 {
    let mut value = 1u64;
    while DONE.load(SeqCst) == 0 {
        for _ in 0..50000 {
            value = core::hint::black_box(value.wrapping_mul(1664525).wrapping_add(1013904223));
        }
        unsafe {
            syscall3(159, 0, 0, 1);
        }
    }
    core::ptr::null_mut()
}
pub fn run() -> ! {
    debug_log(&format!(
        "HR start {:?}",
        monotonic_clock_info().unwrap().mode
    ));
    snap("start");
    legacy(20000000);
    assert!(matches!(
        ipc_recv_timeout_result(endpoint_create(), 5),
        Err(IpcError::DeadlineExpired)
    ));
    series(0);
    snap("idle");
    for us in [0, 500, 1000, 16667] {
        let start = now();
        let mut next = start;
        let mut total = 0;
        while next < start + 1_000_000_000 {
            if us == 0 {
                legacy(500000000);
                next = now();
            } else {
                next += us * 1000;
                sleep_until_ns(next).unwrap();
                let end = now();
                assert!(end >= next);
                next = next.max(end);
            }
            total += 1;
        }
        snap(&format!("phase{us}"));
        debug_log(&format!("E phase {us} {start} {} {total}", now()));
    }
    if option_env!("HR_SHORT").is_none() {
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
                let target = start + index * 1000000000u64 * scale / rate;
                sleep_until_ns(target).unwrap();
                let end = now();
                assert!(end >= target);
                frames.push(end);
            }
            for (index, end) in frames.into_iter().enumerate() {
                debug_log(&format!("E frame {rate} {scale} {index} {start} {end}"));
            }
        }
        let handle =
            unsafe { thread::spawn_with_stack(pressure, core::ptr::null_mut(), 128 * 1024, false) }
                .unwrap();
        series(1);
        DONE.store(1, SeqCst);
        while unsafe { syscall3(156, handle.tid as _, 0, 0) } != 1 {
            legacy(1000000);
        }
    }
    batch(8, 1000000, 0);
    snap("finish");
    let stats: Vec<_> = (71..=86).map(ctl).collect();
    debug_log(&format!("E stats {stats:?} {} {}", ctl(91), ctl(108)));
    assert_eq!(stats[0], stats[1] + stats[2]);
    assert_eq!(ctl(91) + ctl(108), 0);
    if ctl(115) == 0 {
        legacy(60000000);
        snap("restored");
        sleep_for_ns(30000000).unwrap();
        snap("after");
    }
    debug_log("HR done");
    ProcessExit::exit(0)
}
