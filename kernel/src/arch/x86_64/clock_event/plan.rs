use core::num::NonZeroU32;

pub const PERIOD: u64 = 10_000_000;
pub const MIN_NS: u64 = 50_000;

pub fn boundary(tick: u64) -> Option<u64> {
    tick.checked_add(1)?.checked_mul(PERIOD)
}

pub fn count(hz: u64, ns: u64) -> Option<NonZeroU32> {
    let ticks = (hz as u128 * ns.max(MIN_NS) as u128).div_ceil(1_000_000_000);
    NonZeroU32::new(ticks.min(u32::MAX as u128) as u32)
}

pub fn calibrated(hz: u64, reload: u32) -> bool {
    reload != 0 && hz == reload as u64 * 100 && reload != u32::MAX
}

#[cfg(any(time_hr_production, feature = "time_hr_auto_qualification"))]
pub fn candidate_rate(hz: u64) -> bool {
    (61_875_000..=63_125_000).contains(&hz)
}

#[cfg(any(time_hr_production, feature = "time_hr_auto_qualification"))]
pub fn candidate_count(hz: u64, ns: u64) -> Option<NonZeroU32> {
    let ticks = (hz as u128 * ns.max(MIN_NS) as u128).div_ceil(1_000_000_000);
    NonZeroU32::new(u32::try_from(ticks).ok()?)
}

pub fn select(tick: u64, legacy: u64, now: u64, first: Option<u64>) -> Option<u64> {
    let remaining = boundary(tick)?.saturating_sub(legacy).min(PERIOD);
    Some(now.checked_add(remaining)?.min(first.unwrap_or(u64::MAX)))
}
