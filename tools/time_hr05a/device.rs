extern crate self as x86_64;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::SeqCst};
static NOW: AtomicU64 = AtomicU64::new(0);
static COUNT: AtomicU64 = AtomicU64::new(0);
static SOURCE: AtomicBool = AtomicBool::new(false);
static READY: AtomicBool = AtomicBool::new(true);
static PM: AtomicU64 = AtomicU64::new(0);
static SENT: AtomicU64 = AtomicU64::new(0);
#[cfg(feature = "time_hr_tsc_deadline")]
static DEADLINE_MSR: AtomicU64 = AtomicU64::new(0);
#[cfg(feature = "time_hr_tsc_deadline")]
static SUPPORTED: AtomicBool = AtomicBool::new(true);
#[cfg(feature = "time_hr_tsc_deadline")]
static RETIRE_ON_WRITE: AtomicBool = AtomicBool::new(false);
mod instructions {
    pub mod interrupts {
        pub fn without_interrupts(action: impl FnOnce()) {
            action()
        }
    }
}
mod interrupts {
    use super::*;
    pub const RESCHEDULE_VECTOR: u8 = 0xf3;
    pub fn now_ns() -> u64 {
        NOW.load(SeqCst)
    }
    pub fn tsc_hz() -> u64 {
        2_500_000_000
    }
}
mod timekeeping {
    pub fn global_ticks() -> u64 {
        0
    }
}
mod sched {
    pub struct Scheduler(pub Option<u64>);
    impl Scheduler {
        pub fn first_sleep(&self) -> Option<u64> {
            self.0
        }
    }
    pub fn current_cpu_id() -> usize {
        1
    }
    #[cfg(feature = "time_hr_tsc_deadline")]
    pub mod hr_trace {
        pub fn stamp() -> u64 {
            super::super::NOW.load(super::super::SeqCst)
        }
    }
}
mod shadow_clock {
    use super::*;
    pub fn qualified() -> bool {
        SOURCE.load(SeqCst)
    }
    pub fn sample_pm() -> Option<u32> {
        Some(PM.load(SeqCst) as u32)
    }
    pub fn periodic() {}
    pub fn monotonic_now_ns() -> u64 {
        interrupts::now_ns()
    }
    #[cfg(feature = "time_hr_tsc_deadline")]
    pub fn event_epoch() -> Option<super::math::Epoch> {
        qualified().then_some(super::math::Epoch {
            cycles: 10_000_000,
            ns: 0,
            hz: 1_000_000_000,
        })
    }
    #[cfg(feature = "time_hr_tsc_deadline")]
    pub fn event_counter() -> u64 {
        10_000_000 + monotonic_now_ns()
    }
}
mod lapic {
    use super::*;
    pub fn periodic_ready() -> bool {
        READY.load(SeqCst)
    }
    pub fn timer_frequency_hz() -> u64 {
        1000000000
    }
    pub fn timer_initial_count() -> u32 {
        10000000
    }
    pub unsafe fn program_once(count: std::num::NonZeroU32, _: bool) {
        COUNT.store(count.get() as u64, SeqCst);
    }
    pub unsafe fn arm_lapic_timer() {
        COUNT.store(u64::MAX, SeqCst);
    }
    pub unsafe fn send_fixed_ipi_bounded(cpu: usize, vector: u8) -> bool {
        assert_eq!((cpu, vector), (0, 0xf3));
        SENT.fetch_add(1, SeqCst);
        true
    }
    #[cfg(feature = "time_hr_tsc_deadline")]
    pub fn deadline_supported() -> bool {
        SUPPORTED.load(SeqCst)
    }
    #[cfg(feature = "time_hr_tsc_deadline")]
    pub unsafe fn program_deadline(target: std::num::NonZeroU64, _: bool) {
        DEADLINE_MSR.store(target.get(), SeqCst);
        if RETIRE_ON_WRITE.load(SeqCst) {
            SOURCE.store(false, SeqCst);
        }
    }
    #[cfg(feature = "time_hr_tsc_deadline")]
    pub unsafe fn armed_deadline() -> u64 {
        DEADLINE_MSR.load(SeqCst)
    }
    #[cfg(feature = "time_hr_tsc_deadline")]
    pub unsafe fn disarm_deadline() {
        DEADLINE_MSR.store(0, SeqCst);
    }
}
#[cfg(feature = "time_hr_tsc_deadline")]
#[allow(dead_code)]
#[path = "../../kernel/src/arch/x86_64/shadow_clock/math.rs"]
mod math;
#[path = "../../kernel/src/arch/x86_64/clock_event/plan.rs"]
mod plan;
mod device {
    use super::plan;
    #[cfg(feature = "time_hr_tsc_deadline")]
    mod tsc {
        include!("../../kernel/src/arch/x86_64/clock_event/tsc.rs");
    }
    #[cfg(feature = "time_hr_tsc_deadline")]
    mod trace {
        pub fn add(_: usize, _: u64) {}
        pub fn programmed(_: u64, _: u64, _: u64) {}
    }
    mod owner {
        include!("../../kernel/src/arch/x86_64/clock_event/owner.rs");
        pub fn reset() {
            ACTIVE.store(false, Relaxed);
            STOP.store(false, Relaxed);
            PENDING.store(false, Relaxed);
            #[cfg(feature = "time_hr_tsc_deadline")]
            {
                DEADLINE.store(0, Relaxed);
                REQUEST.store(0, Relaxed);
                GUARDED.store(false, Relaxed);
            }
        }
    }
    pub use owner::*;
}
#[test]
fn device_interleavings() {
    use device::*;
    let mut sched = sched::Scheduler(None);
    service(&sched, true);
    assert_eq!(COUNT.load(SeqCst), 0);
    SOURCE.store(true, SeqCst);
    READY.store(false, SeqCst);
    service(&sched, true);
    assert_eq!(COUNT.load(SeqCst), 0);
    reset();
    READY.store(true, SeqCst);
    assert!(maintenance());
    service(&sched, true);
    assert_eq!(COUNT.load(SeqCst), plan::PERIOD);
    for target in [500000, 200000] {
        sched.0 = Some(target);
        inserted(&sched, target);
    }
    notify();
    doorbell(&sched);
    assert_eq!(COUNT.load(SeqCst), 200000);
    inserted(&sched, 300000);
    notify();
    assert_eq!(SENT.load(SeqCst), 1);
    sched.0 = Some(100000);
    inserted(&sched, 100000);
    notify();
    sched.0 = None;
    doorbell(&sched);
    assert_eq!(COUNT.load(SeqCst), 200000);
    NOW.store(199999, SeqCst);
    assert!(!maintenance());
    service(&sched, true);
    assert_eq!(COUNT.load(SeqCst), 9800001);
    sched.0 = Some(210000);
    inserted(&sched, 210000);
    service(&sched, true);
    doorbell(&sched);
    assert_eq!(COUNT.load(SeqCst), plan::MIN_NS);
    SOURCE.store(false, SeqCst);
    service(&sched, true);
    assert_eq!(COUNT.load(SeqCst), u64::MAX);
    reset();
    SOURCE.store(true, SeqCst);
    service(&sched, true);
    PM.store(45000, SeqCst);
    assert!(!maintenance());
    assert_eq!(COUNT.load(SeqCst), u64::MAX);
    #[cfg(feature = "time_hr_tsc_deadline")]
    deadline_interleavings();
}

#[cfg(feature = "time_hr_tsc_deadline")]
fn deadline_interleavings() {
    use device::*;
    reset();
    NOW.store(0, SeqCst);
    PM.store(0, SeqCst);
    let mut sched = sched::Scheduler(None);
    service(&sched, true);
    assert_eq!(mode(), 1);

    SUPPORTED.store(false, SeqCst);
    assert_eq!(request(2), 0);
    service(&sched, true);
    assert_eq!(mode(), 1);
    assert_eq!(DEADLINE_MSR.load(SeqCst), 0);
    SUPPORTED.store(true, SeqCst);
    assert_eq!(request(2), 0);
    service(&sched, true);
    assert_eq!(mode(), 2);
    assert_eq!(DEADLINE_MSR.load(SeqCst), 20_000_000);

    sched.0 = Some(500_000);
    inserted(&sched, 500_000);
    notify();
    doorbell(&sched);
    assert_eq!(DEADLINE_MSR.load(SeqCst), 10_500_000);
    sched.0 = None;
    service(&sched, true);
    assert_eq!(DEADLINE_MSR.load(SeqCst), 10_500_000);

    NOW.store(1_000_000, SeqCst);
    DEADLINE_MSR.store(0, SeqCst);
    sched.0 = Some(980_000);
    service(&sched, true);
    assert_eq!(DEADLINE_MSR.load(SeqCst), 11_050_000);
    assert!(!maintenance());

    assert_eq!(request(0), 0);
    notify();
    doorbell(&sched);
    assert_eq!(mode(), 2);
    assert_eq!(DEADLINE_MSR.load(SeqCst), 11_050_000);
    service(&sched, true);
    assert_eq!(mode(), 0);
    assert_eq!(DEADLINE_MSR.load(SeqCst), 0);
    assert_eq!(COUNT.load(SeqCst), u64::MAX);

    RETIRE_ON_WRITE.store(true, SeqCst);
    assert_eq!(request(2), 0);
    service(&sched, true);
    assert_eq!(mode(), 0);
    assert_eq!(DEADLINE_MSR.load(SeqCst), 0);
    assert_eq!(COUNT.load(SeqCst), u64::MAX);
    deadline_mixed();
}

#[cfg(feature = "time_hr_tsc_deadline")]
fn deadline_mixed() {
    use device::*;
    use std::collections::BTreeSet;
    reset();
    NOW.store(0, SeqCst);
    SOURCE.store(true, SeqCst);
    RETIRE_ON_WRITE.store(false, SeqCst);
    assert_eq!(request(2), 0);
    let mut scheduler = sched::Scheduler(None);
    service(&scheduler, true);
    assert_eq!(mode(), 2);

    let mut queue = BTreeSet::new();
    let mut slots = [None; 512];
    let (mut registrations, mut cancelled, mut expired) = (0, 0, 0);
    let mut random = 5930u64;
    for _ in 0..120_000 {
        random ^= random << 13;
        random ^= random >> 7;
        random ^= random << 17;
        let slot = (random >> 16) as usize % slots.len();
        match random % 5 {
            0 | 1 if slots[slot].is_none() => {
                let deadline = NOW.load(SeqCst) + random % 3_000_000 + 1;
                assert!(queue.insert((deadline, slot)));
                slots[slot] = Some(deadline);
                registrations += 1;
                scheduler.0 = queue.first().map(|entry| entry.0);
                if scheduler.0 == Some(deadline) {
                    inserted(&scheduler, deadline);
                    notify();
                }
            }
            2 => {
                if let Some(deadline) = slots[slot].take() {
                    assert!(queue.remove(&(deadline, slot)));
                    cancelled += 1;
                    scheduler.0 = queue.first().map(|entry| entry.0);
                }
            }
            3 => doorbell(&scheduler),
            _ => {
                let armed = DEADLINE_MSR.load(SeqCst);
                assert_ne!(armed, 0);
                let now = NOW.load(SeqCst) + random % 200_000;
                NOW.store(now, SeqCst);
                if shadow_clock::event_counter() >= armed {
                    DEADLINE_MSR.store(0, SeqCst);
                    for _ in 0..32 {
                        let Some(&(deadline, owner)) = queue.first() else {
                            break;
                        };
                        if deadline > now {
                            break;
                        }
                        assert_eq!(slots[owner].take(), Some(deadline));
                        assert_eq!(queue.pop_first(), Some((deadline, owner)));
                        expired += 1;
                    }
                    scheduler.0 = queue.first().map(|entry| entry.0);
                    service(&scheduler, true);
                }
            }
        }
        assert_eq!(mode(), 2);
        assert_eq!(registrations, cancelled + expired + queue.len());
    }
    assert!(cancelled > 0 && expired > 0);
}
