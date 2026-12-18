#[cfg(any(time_hr_production, feature = "time_hr_oneshot"))]
mod owner;
#[cfg(any(time_hr_production, feature = "time_hr_oneshot"))]
mod plan;
mod selection;
pub(crate) use selection::configure;
pub(crate) use selection::boot_policy;

pub(crate) fn backend() -> Option<&'static str> {
    boot_policy()?;
    #[cfg(any(time_hr_production, feature = "time_hr_oneshot"))]
    return Some(owner::observed_backend());
    #[cfg(not(any(time_hr_production, feature = "time_hr_oneshot")))]
    Some("lapic-periodic")
}
#[cfg(any(time_hr_production, feature = "time_hr_auto_qualification"))]
pub(crate) use selection::candidate::{activate, stale_first_arrival};
#[cfg(feature = "time_hr_tsc_deadline")]
mod tsc;
#[cfg(feature = "time_hr_supervision")]
mod supervision;
#[cfg(feature = "time_hr_supervision")]
mod supervision_state;
#[cfg(feature = "time_hr_supervision")]
pub(super) use supervision::{ap_tick, complete_maintenance, recovery_irq, stat, RECOVERY_VECTOR};
#[cfg(feature = "time_hr_supervision_inject")]
pub(super) use supervision::inject;
#[cfg(any(time_hr_production, feature = "time_hr_oneshot"))]
pub(crate) use owner::*;

#[cfg(feature = "time_hr_smp_test")]
pub(crate) mod trace {
    use super::super::{lapic, shadow_clock};
    use crate::sched::hr_trace::stamp;
    use core::sync::atomic::{AtomicU64, Ordering::Relaxed};

    static DATA: [AtomicU64; 32] = [const { AtomicU64::new(0) }; 32];
    static LAST: [AtomicU64; 4] = [const { AtomicU64::new(0) }; 4];
    static AP: [AtomicU64; 64] = [const { AtomicU64::new(0) }; 64];
    static ROWS: [[AtomicU64; 4]; 512] = [const { [const { AtomicU64::new(0) }; 4] }; 512];

    pub fn read(index: u64, slot: usize) -> u64 {
        match index {
            0..=15 => DATA[index as usize].load(Relaxed),
            16..=19 => ROWS[slot][index as usize - 16].load(Relaxed),
            20 => crate::timekeeping::global_ticks(),
            21 => lapic::timer_frequency_hz(),
            22 => lapic::timer_initial_count() as u64,
            23..=31 => DATA[index as usize].load(Relaxed),
            32 => LAST[0].load(Relaxed),
            33 => LAST[3].load(Relaxed),
            64..=127 => AP[index as usize - 64].load(Relaxed),
            _ => u64::MAX,
        }
    }
    pub fn add(index: usize, value: u64) {
        DATA[index].fetch_add(value, Relaxed);
    }
    pub fn arrival() {
        let now = shadow_clock::monotonic_now_ns();
        LAST[3].store(now, Relaxed);
        add(0, 1);
    }
    pub fn ap_arrival(cpu: usize) {
        if let Some(counter) = AP.get(cpu) {
            counter.fetch_add(1, Relaxed);
        }
    }
    pub fn periodic() {
        add(1, 1);
        let remaining = lapic::current_count() as u64;
        let ns = remaining * 1_000_000_000 / lapic::timer_frequency_hz().max(1);
        LAST[0].store(shadow_clock::monotonic_now_ns().saturating_add(ns), Relaxed);
        LAST[1].store(lapic::timer_initial_count() as u64, Relaxed);
        LAST[2].store(0, Relaxed);
    }
    pub fn capture(slot: usize) {
        for (dst, src) in ROWS[slot].iter().zip(&LAST) {
            dst.store(src.load(Relaxed), Relaxed);
        }
    }
    #[cfg(any(time_hr_production, feature = "time_hr_oneshot"))]
    pub fn programmed(target: u64, count: u64, start: u64) {
        let elapsed = stamp() - start;
        LAST[0].store(target, Relaxed);
        LAST[1].store(count, Relaxed);
        LAST[2].store(elapsed, Relaxed);
        add(2, 1);
        add(3, elapsed);
    }
    pub struct Cost(pub u64);
    impl Drop for Cost {
        fn drop(&mut self) {
            add(4, stamp() - self.0);
        }
    }
}
