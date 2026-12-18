#![allow(dead_code)]
#[path = "../kernel/src/arch/x86_64/shadow_clock/math.rs"]
mod math;
use math::*;

#[test]
fn older_winner_and_interrupted_coarse_reader() {
    let clock = Timeline::new();
    let epoch = Some(Epoch {
        cycles: 0,
        ns: 0,
        hz: 1_000_000_000,
    });
    let result = clock.read(
        epoch,
        || {
            assert_eq!(clock.read(epoch, || 10, || unreachable!()), 10);
            5000
        },
        || unreachable!(),
    );
    assert_eq!(result, 10);
    assert_eq!(clock.read(epoch, || 5001, || unreachable!()), 5001);
    assert_eq!(
        clock.read(
            None,
            || unreachable!(),
            || {
                assert_eq!(clock.read(None, || unreachable!(), || 6000), 6000);
                7000
            }
        ),
        6000
    );
    assert_eq!(clock.read(None, || unreachable!(), || 7000), 7000);
}

#[test]
fn isolated_admission_gates() {
    let hz = 2_496_000_000;
    let good = [(hz, 0); 5];
    assert!(capable(true, true));
    assert!(!capable(true, false));
    assert!(validate(hz, None, &good));
    let mut rates = good;
    rates[0].0 += hz / 100;
    assert!(!validate(hz, None, &rates));
    let mut uncertain = good;
    uncertain[0].1 = 501;
    assert!(!validate(hz, None, &uncertain));
    for (remote, width, accepted) in [(100, 200, true), (1500, 3000, false), (2000, 200, false)] {
        let mut skew = Skew::default();
        for _ in 0..64 {
            assert!(skew.observe(0, remote, width));
        }
        assert_eq!(skew.bound(hz).is_some(), accepted);
    }
}

#[test]
fn interrupt_wins_publication_without_resampling() {
    let clock = Timeline::new();
    let epoch = Some(Epoch {
        cycles: 0,
        ns: 0,
        hz: 1_000_000_000,
    });
    let mut calls = 0;
    let result = clock.read(
        epoch,
        || {
            calls += 1;
            assert_eq!(calls, 1);
            assert_eq!(clock.read(epoch, || 200, || 0), 200);
            100
        },
        || 0,
    );
    assert_eq!(result, 200);
    assert_eq!(clock.read(epoch, || 201, || 0), 201);
    assert!(!clock.failed());
}

#[test]
fn competing_demotion_preserves_order() {
    let clock = Timeline::new();
    let epoch = Some(Epoch {
        cycles: 1,
        ns: 0,
        hz: 1_000_000_000,
    });
    let value = clock.read(
        epoch,
        || {
            assert_eq!(clock.read(epoch, || 0, || 99), 99);
            1000
        },
        || 0,
    );
    assert_eq!(value, 99);
    assert!(clock.failed());
    assert_eq!(clock.read(epoch, || panic!(), || 98), 99);
    assert_eq!(clock.read(None, || panic!(), || 101), 101);
}

#[test]
fn fractional_epoch_and_exact_regression_limit() {
    let clock = Timeline::new();
    let epoch = Some(Epoch {
        cycles: 50,
        ns: 7,
        hz: 2_496_000_000,
    });
    assert_eq!(clock.read(epoch, || 5042, || 0), 2007);
    assert_eq!(clock.read(epoch, || 2546, || 0), 2007);
    assert!(!clock.failed());
    assert_eq!(clock.read(epoch, || 2545, || 0), 2007);
    assert!(clock.failed());
}

#[test]
fn independent_seconds_and_remainder() {
    for hz in [
        100_000_000u64,
        1_000_000_000,
        1_500_000_000,
        2_400_000_000,
        2_500_000_000,
        3_000_000_000,
        4_000_000_000,
        5_000_000_000,
        2_495_337_123,
        10_000_000_000,
    ] {
        let epoch = Epoch {
            cycles: 0,
            ns: 0,
            hz,
        };
        for seconds in [0, 3600, 86400, 604800, 31536000, 315360000, u64::MAX / hz] {
            for delta in [0, 1, 2, 999, hz / 3, hz - 1, hz, u64::MAX] {
                let cycles = seconds.saturating_mul(hz).saturating_add(delta);
                let reference = |scale: u64| {
                    (cycles / hz)
                        .checked_mul(scale)?
                        .checked_add((cycles % hz) * scale / hz)
                };
                assert_eq!(epoch.at(cycles), reference(1_000_000_000));
                if let Some(ns) = epoch.at(cycles) {
                    assert_eq!(Some(ns / 1000), reference(1_000_000))
                }
            }
        }
    }
}

#[test]
fn epoch_limits() {
    let base = Epoch {
        cycles: 42,
        ns: u64::MAX - 1,
        hz: 1_000_000_000,
    };
    assert_eq!(base.at(41), None);
    assert_eq!(base.at(42), Some(u64::MAX - 1));
    assert_eq!(base.at(43), Some(u64::MAX));
    assert_eq!(base.at(44), None);
    for hz in [0, 1, 99_999_999, 10_000_000_001, u64::MAX] {
        assert_eq!(Epoch { hz, ..base }.at(42), None)
    }
}

#[test]
fn calibration() {
    let hz = 2_500_000_000;
    let mut values = [(hz, 100); 5];
    assert!(validate(hz, None, &values));
    assert!(!validate(0, None, &values));
    assert!(!validate(hz, Some(hz + 2_000_000), &values));
    values[4] = (hz - 1_000_000, 100);
    assert!(validate(hz, None, &values));
    values[4].1 += 1;
    assert!(!validate(hz, None, &values));
    values[4] = (0, 0);
    assert!(!validate(hz, None, &values));
}

#[test]
fn skew_and_uncertainty() {
    for (remote, width, ok) in [(1100, 200, true), (1900, 200, false), (1600, 1200, false)] {
        let mut samples = Skew::default();
        assert!(samples.bound(1_000_000_000).is_none());
        for _ in 0..64 {
            assert!(samples.observe(1000, remote, 1000 + width))
        }
        assert_eq!(samples.bound(1_000_000_000).is_some(), ok);
        assert!(!samples.observe(1, 10000, 2));
        assert!(samples.bound(1_000_000_000).is_none());
    }
}

#[test]
fn continuity() {
    let time = Timeline::new();
    let epoch = Some(Epoch {
        cycles: 20,
        ns: 100,
        hz: 1_000_000_000,
    });
    assert_eq!(time.read(None, || panic!(), || 100), 100);
    assert_eq!(time.read(epoch, || 3020, || 100), 3100);
    assert_eq!(time.read(epoch, || 3010, || 100), 3100);
    assert!(!time.failed());
    assert_eq!(time.read(epoch, || 21, || 150), 3100);
    assert!(time.failed());
    assert_eq!(time.read(epoch, || panic!(), || 4000), 4000)
}

#[test]
fn concurrent_publication() {
    use std::sync::{
        atomic::{AtomicU64, Ordering},
        OnceLock,
    };
    let clock = Timeline::new();
    let epoch = OnceLock::new();
    let cycles = AtomicU64::new(0);
    std::thread::scope(|scope| {
        for _ in 0..8 {
            scope.spawn(|| {
                let mut previous = 0;
                for _ in 0..20000 {
                    let now = clock.read(
                        epoch.get().copied(),
                        || cycles.fetch_add(1, Ordering::SeqCst),
                        || 0,
                    );
                    assert!(now >= previous);
                    previous = now;
                }
            });
        }
        epoch
            .set(Epoch {
                cycles: 0,
                ns: 0,
                hz: 1_000_000_000,
            })
            .unwrap();
    });
    assert!(!clock.failed())
}
