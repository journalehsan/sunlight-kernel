#![allow(dead_code)]
#[path = "../kernel/src/arch/x86_64/shadow_clock/math.rs"]
mod math;
use math::{Epoch, Reference, Timeline};
const BASE: Epoch = Epoch {
    cycles: 0,
    ns: 0,
    hz: 1_000_000_000,
};
const SECOND: u64 = BASE.hz;
const RATE: u32 = 3_579_545;
fn read(clock: &Timeline, pm: &Reference, raw: u64) -> u64 {
    clock.guarded(BASE, pm, || raw, || panic!("unexpected PM read"))
}

#[test]
fn nested_reader_retires_during_publication() {
    let clock = Timeline::new();
    let pm = Reference::new(0, 0);
    let value = clock.guarded(
        BASE,
        &pm,
        || {
            let nested = clock.guarded(
                BASE,
                &pm,
                || {
                    clock.validate(BASE, &pm, || 0, || Some(RATE));
                    15_000_000
                },
                || None,
            );
            assert_eq!(nested, 0);
            18_000_000
        },
        || None,
    );
    assert_eq!(value, 0);
    assert_eq!(read(&clock, &pm, 0), SECOND);
}

#[test]
fn generation_bit_cannot_roll_over() {
    let clock = Timeline::new();
    let limit = u64::MAX >> 1;
    let pm = Reference::new(0, limit - 1);
    assert_eq!(read(&clock, &pm, limit), limit);
    assert!(!clock.failed());
    assert_eq!(read(&clock, &pm, limit + 1), limit);
    assert!(clock.failed());
    pm.refresh(|| Some(RATE));
    assert_eq!(read(&clock, &pm, 0), limit);
    assert!(clock.failed());
}
#[test]
fn freeze_requires_elapsed_evidence() {
    let clock = Timeline::new();
    let pm = Reference::new(0, 0);
    let frozen = 10_000_000;
    for _ in 0..100 {
        assert_eq!(read(&clock, &pm, frozen), frozen);
    }
    for index in 1..=5 {
        clock.validate(BASE, &pm, || frozen, || Some(index * RATE / 100));
        assert_eq!(clock.failed(), index >= 4);
        let value = read(&clock, &pm, frozen);
        assert_eq!(value, if index < 4 { frozen } else { pm.cached() });
    }
}
#[test]
fn backward_and_changed_rate() {
    for raw in [1, 900_000_000, 1_100_000_000] {
        let clock = Timeline::new();
        let pm = Reference::new(0, 0);
        assert_eq!(read(&clock, &pm, 10_000_000), 10_000_000);
        if raw == 1 {
            assert_eq!(read(&clock, &pm, raw), 10_000_000);
        }
        clock.validate(BASE, &pm, || raw, || Some(RATE));
        assert!(clock.failed());
        assert_eq!(read(&clock, &pm, raw), SECOND);
    }
}
#[test]
fn concurrent_forward_poison() {
    for jump in [SECOND, 3600 * SECOND, u64::MAX - SECOND] {
        let clock = Timeline::new();
        let pm = Reference::new(0, SECOND);
        assert_eq!(read(&clock, &pm, SECOND), SECOND);
        let barrier = std::sync::Barrier::new(8);
        std::thread::scope(|scope| {
            for _ in 0..8 {
                scope.spawn(|| {
                    let result = clock.guarded(
                        BASE,
                        &pm,
                        || {
                            barrier.wait();
                            SECOND + jump
                        },
                        || Some(0),
                    );
                    assert_eq!(result, SECOND);
                });
            }
        });
        assert!(clock.failed());
        assert_eq!(clock.watermark(), SECOND);
        pm.refresh(|| Some(RATE));
        assert_eq!(read(&clock, &pm, 0), 2 * SECOND);
    }
}
#[test]
fn isolated_cpu_and_handoff() {
    let clock = Timeline::new();
    let pm = Reference::new(0, 0);
    let (send, recv) = std::sync::mpsc::channel();
    std::thread::scope(|scope| {
        scope.spawn(|| send.send(read(&clock, &pm, 1_000_000)).unwrap());
        let previous = recv.recv().unwrap();
        let result = clock.guarded(BASE, &pm, || SECOND, || Some(RATE / 100));
        assert!(clock.failed() && previous <= result && result == pm.cached());
        let next = scope.spawn(|| read(&clock, &pm, 0));
        assert_eq!(next.join().unwrap(), result);
    });
}
#[test]
fn interrupt_retires_without_changing_value() {
    let clock = Timeline::new();
    let pm = Reference::new(0, 0);
    assert_eq!(read(&clock, &pm, 10000), 10000);
    let result = clock.guarded(
        BASE,
        &pm,
        || {
            clock.validate(BASE, &pm, || SECOND, || Some(0));
            assert!(clock.failed());
            19_999_999
        },
        || None,
    );
    assert_eq!(result, 10000);
    assert_eq!(clock.watermark(), 10000);
}
#[test]
fn interrupted_reference_extension() {
    let pm = Reference::new(0xfffffe, 0);
    let result = pm.refresh(|| {
        pm.refresh(|| Some(RATE - 2));
        Some(0xffffff)
    });
    assert_eq!(result, Some(SECOND));
    assert_eq!(pm.cached(), SECOND);
}
#[test]
fn interrupt_during_slow_publication() {
    let pm = Reference::new(0, 0);
    let clock = Timeline::new();
    let result = clock.guarded(
        BASE,
        &pm,
        || SECOND + 10_000_000,
        || {
            clock.validate(BASE, &pm, || 0, || Some(RATE));
            Some(RATE)
        },
    );
    assert_eq!(result, 0);
    assert!(clock.failed());
    assert_eq!(read(&clock, &pm, 0), SECOND);
}
#[test]
fn missing_reference_and_return() {
    let clock = Timeline::new();
    let pm = Reference::new(0, 0);
    assert_eq!(read(&clock, &pm, 20_000_000), 20_000_000);
    assert_eq!(clock.guarded(BASE, &pm, || 20_000_001, || None), 20_000_000);
    for _ in 0..1000 {
        clock.validate(BASE, &pm, || panic!(), || None);
        assert_eq!(read(&clock, &pm, 0), 20_000_000);
    }
    clock.validate(BASE, &pm, || panic!(), || Some(RATE));
    assert_eq!(read(&clock, &pm, 0), SECOND);
}
#[test]
fn stationary_pm_limits_speculation() {
    let clock = Timeline::new();
    let pm = Reference::new(0, 0);
    assert_eq!(clock.guarded(BASE, &pm, || SECOND, || Some(0)), 0);
    assert!(clock.failed());
    for _ in 0..10 {
        clock.validate(BASE, &pm, || 0, || Some(0));
        assert_eq!(read(&clock, &pm, 0), 0);
    }
}
#[test]
fn pause_and_long_read_gap() {
    let clock = Timeline::new();
    let pm = Reference::new(0, 0);
    assert_eq!(
        clock.guarded(BASE, &pm, || 4 * SECOND, || Some(4 * RATE)),
        4 * SECOND
    );
    for index in 5..=3600u64 {
        clock.validate(
            BASE,
            &pm,
            || index * SECOND,
            || Some((index * RATE as u64) as u32 & 0xffffff),
        );
    }
    assert_eq!(read(&clock, &pm, 3600 * SECOND), 3600 * SECOND);
    assert!(!clock.failed());
}
