use super::*;

const SECOND: u64 = 1_000_000_000;
static PROGRESS: [AtomicU64; 5] = [const { AtomicU64::new(0) }; 5];

fn snapshot(label: &str) {
    let counters: Vec<_> = (0..=8).chain(20..=22).map(event::counter).collect();
    debug_log(&format!(
        "D snapshot {label} {} {counters:?} {} {} {} {} {}",
        now(),
        ctl(71),
        ctl(72),
        ctl(73),
        ctl(91),
        ctl(108)
    ));
}

extern "C" fn worker(index: *mut u8) -> *mut u8 {
    let index = index as usize;
    assert_eq!(ctl(0), 0);
    let mut value = 1u64;
    while DONE.load(SeqCst) == 0 {
        for _ in 0..2000 {
            value = core::hint::black_box(value.wrapping_mul(1664525).wrapping_add(1013904223));
        }
        PROGRESS[index].fetch_add(1, SeqCst);
        if index == 4 {
            sleep_for_ns(500_000).unwrap();
        }
    }
    core::ptr::null_mut()
}

fn fairness() {
    let mut threads = Vec::new();
    for (index, nice) in [0, 0, -5, 5, 0].into_iter().enumerate() {
        let handle = unsafe { thread::spawn(worker, index as *mut u8) }.unwrap();
        assert_eq!(
            unsafe { syscall3(83, u64::from(handle.tid), nice as i64 as u64, 0) } as i64,
            nice as i64
        );
        threads.push(handle);
    }
    for round in 0..5 {
        legacy(800_000_000);
        let progress: Vec<_> = PROGRESS.iter().map(|item| item.load(SeqCst)).collect();
        let metrics = |op| -> Vec<_> {
            threads
                .iter()
                .map(|handle| unsafe { syscall3(0x48520a, op, u64::from(handle.tid), 0) })
                .collect()
        };
        debug_log(&format!(
            "D fairness {round} {progress:?} {:?} {:?} {}",
            metrics(120),
            metrics(121),
            ctl(122)
        ));
        snapshot("fairness");
    }
    DONE.store(1, SeqCst);
    for handle in threads {
        while unsafe { syscall3(156, handle.tid as _, 0, 0) } != 1 {
            legacy(1_000_000);
        }
    }
}

pub fn run() -> ! {
    let profile = option_env!("HR_AUTO_EVENT").unwrap_or("");
    debug_log(&format!(
        "D profile {profile} {:?}",
        monotonic_clock_info().unwrap()
    ));
    match profile {
        "soak" => {
            assert_eq!(ctl(66), 0);
            let end = now() + 300 * SECOND;
            for minute in 0..5 {
                let part = end - (4 - minute) * 60 * SECOND;
                let mut checks = 0;
                snapshot("minute-start");
                while now() < part {
                    let request = if minute % 2 == 0 { 500_000 } else { 33_333_333 };
                    let deadline = now() + request;
                    sleep_until_ns(deadline).unwrap();
                    assert!(now() >= deadline);
                    checks += 1;
                }
                debug_log(&format!("D minute {minute} {checks}"));
                snapshot("minute-end");
                assert_eq!(ctl(66), 0);
            }
        }
        "recovery" => {
            assert_eq!(ctl(66), 0);
            snapshot("before-fault");
            batch(8, 0, 69);
            assert_eq!(ctl(66), 1);
            legacy(100_000_000);
            snapshot("after-fault");
        }
        "fairness" => fairness(),
        "shutdown" => {
            debug_log("D requesting guest S5");
            sunlight_libc::power::shutdown();
        }
        _ => panic!("unknown automatic event profile"),
    }
    snapshot("exit");
    assert_eq!(ctl(71), ctl(72) + ctl(73));
    assert_eq!(ctl(91) + ctl(108), 0);
    debug_log("HR done");
    ProcessExit::exit(0)
}
