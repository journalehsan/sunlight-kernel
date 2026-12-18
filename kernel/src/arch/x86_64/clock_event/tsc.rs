use super::plan::MIN_NS;
use core::num::NonZeroU64;

pub(super) fn target(
    origin_cycles: u64,
    origin_ns: u64,
    hz: u64,
    now_ns: u64,
    deadline_ns: u64,
    raw: u64,
) -> Option<NonZeroU64> {
    if !(100_000_000..=10_000_000_000).contains(&hz) || raw < origin_cycles {
        return None;
    }
    let to_cycles = |ns: u64| {
        u64::try_from(
            u128::from(ns)
                .checked_mul(u128::from(hz))?
                .div_ceil(1_000_000_000),
        )
        .ok()
    };
    let elapsed = deadline_ns.max(now_ns).checked_sub(origin_ns)?;
    let absolute = origin_cycles.checked_add(to_cycles(elapsed)?)?;
    let minimum = raw.checked_add(to_cycles(MIN_NS)?)?;
    NonZeroU64::new(absolute.max(minimum))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn anchored_fractional_ceiling() {
        let hz = 2_496_000_001;
        let raw = 4_000_000;
        let expected = raw + 249_601;
        assert_eq!(
            target(raw, 7000, hz, 7000, 107_000, raw).unwrap().get(),
            expected
        );
    }

    #[test]
    fn due_and_watermark_ahead() {
        assert_eq!(target(0, 0, 1_000_000_000, 0, 0, 0).unwrap().get(), MIN_NS);
        assert_eq!(
            target(5, 0, 1_000_000_000, 100_000, 20, 5).unwrap().get(),
            100_005
        );
    }

    #[test]
    fn rejects_invalid_mapping_and_overflow() {
        assert!(target(1, 0, 0, 50, 100, 5).is_none());
        assert!(target(10, 0, 1_000_000_000, 50, 100, 5).is_none());
        assert!(target(1, 1000, 1_000_000_000, 50, 100, 5).is_none());
        assert!(target(1, 0, 10_000_000_000, 50, u64::MAX, 5).is_none());
        assert!(target(1, 0, 1_000_000_000, 50, 100, u64::MAX).is_none());
    }
}
