//! Native elapsed time. Ordered reads may tie, including across migration
//! and retirement. Never subtract UTC or legacy clock values from these.
use super::{raw_syscall, SunlightSyscall};
use core::time::Duration;

pub const SYSCALL: u64 = SunlightSyscall::MonotonicClock as u64;
pub const SLEEP_SYSCALL: u64 = SunlightSyscall::MonotonicSleep as u64;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SleepError {
    Interrupted,
    Overflow,
    Capacity,
    Unavailable,
}

fn sleep(value: u64, relative: u64) -> Result<(), SleepError> {
    match unsafe {
        raw_syscall(
            SunlightSyscall::MonotonicSleep,
            value,
            relative,
            0,
            0,
            0,
            0,
            0,
        )
        .0
    } {
        0 => Ok(()),
        1 => Err(SleepError::Interrupted),
        2 => Err(SleepError::Overflow),
        3 => Err(SleepError::Capacity),
        _ => Err(SleepError::Unavailable),
    }
}

/// Wait until a monotonic_now_ns timestamp. Retry interruptions with the same target.
pub fn sleep_until_ns(deadline_ns: u64) -> Result<(), SleepError> {
    sleep(deadline_ns, 0)
}

/// Count from kernel registration. The sum must fit in 63 bits.
pub fn sleep_for_ns(duration_ns: u64) -> Result<(), SleepError> {
    sleep(duration_ns, 1)
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ClockUnavailable;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(u8)]
pub enum ClockMode {
    Coarse = 0,
    HighResolution = 1,
    Degraded = 2,
}

impl ClockMode {
    #[doc(hidden)]
    pub const fn encode_v1(self, resolution_ns: u32) -> u64 {
        (1 << 40) | ((self as u64) << 32) | resolution_ns as u64
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ClockInfo {
    pub version: u8,
    pub mode: ClockMode,
    pub resolution_ns: u32,
}

impl ClockInfo {
    pub fn generation(self) -> u8 {
        u8::from(self.mode == ClockMode::Degraded)
    }
}

fn decode_info(word: u64) -> Result<ClockInfo, ClockUnavailable> {
    let resolution_ns = word as u32;
    if word >> 40 != 1 || resolution_ns == 0 {
        return Err(ClockUnavailable);
    }
    let mode = match (word >> 32) as u8 {
        0 => ClockMode::Coarse,
        1 => ClockMode::HighResolution,
        2 => ClockMode::Degraded,
        _ => return Err(ClockUnavailable),
    };
    Ok(ClockInfo {
        version: 1,
        mode,
        resolution_ns,
    })
}

fn call(op: u64) -> u64 {
    unsafe { raw_syscall(SunlightSyscall::MonotonicClock, op, 0, 0, 0, 0, 0, 0).0 }
}

fn timestamp(word: u64) -> Result<u64, ClockUnavailable> {
    (word <= i64::MAX as u64)
        .then_some(word)
        .ok_or(ClockUnavailable)
}

/// Boot-relative nanoseconds, saturating at i64::MAX. Resolution may
/// degrade to nominal 10 ms. No suspend/resume accuracy guarantee.
pub fn monotonic_now_ns() -> Result<u64, ClockUnavailable> {
    timestamp(call(0))
}

pub fn monotonic_now_us() -> Result<u64, ClockUnavailable> {
    Ok(monotonic_now_ns()? / 1_000)
}

/// Advisory snapshot; retirement can occur immediately after sampling.
pub fn monotonic_clock_info() -> Result<ClockInfo, ClockUnavailable> {
    decode_info(call(1))
}

pub fn monotonic_resolution_ns() -> Result<u32, ClockUnavailable> {
    Ok(monotonic_clock_info()?.resolution_ns)
}

pub fn checked_duration_ns(duration: Duration) -> Option<u64> {
    duration.as_nanos().try_into().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn signed_boundary() {
        assert_eq!(SYSCALL, 194);
        assert_eq!(timestamp(0), Ok(0));
        assert_eq!(timestamp(i64::MAX as u64), Ok(i64::MAX as u64));
        assert!(timestamp(1 << 63).is_err());
        assert!(timestamp(u64::MAX).is_err());
    }

    #[test]
    fn snapshot_layout() {
        for (mode, bits, generation) in [
            (ClockMode::Coarse, 0x100_0098_9680, 0),
            (ClockMode::HighResolution, 0x101_0000_0001, 0),
            (ClockMode::Degraded, 0x102_0098_9680, 1),
        ] {
            let info = decode_info(bits).unwrap();
            assert_eq!(info.mode, mode);
            assert_eq!(info.generation(), generation);
            assert_eq!(mode.encode_v1(info.resolution_ns), bits);
        }
        for bad in [0, u64::MAX, 1 << 40, 0x200_0000_0001, 0x103_0000_0001] {
            assert!(decode_info(bad).is_err());
        }
    }

    #[test]
    fn checked_units() {
        assert_eq!(
            checked_duration_ns(Duration::from_micros(1001)),
            Some(1_001_000)
        );
        assert_eq!(
            checked_duration_ns(Duration::from_millis(2)),
            Some(2_000_000)
        );
        let limit = Duration::from_nanos(u64::MAX);
        assert_eq!(checked_duration_ns(limit), Some(u64::MAX));
        assert_eq!(checked_duration_ns(limit + Duration::from_nanos(1)), None);
        let end = timestamp(i64::MAX as u64).unwrap();
        assert_eq!(end.checked_sub(end), Some(0));
        assert_eq!((end - 1).checked_sub(end), None);
    }
}
