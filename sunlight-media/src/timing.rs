//! Integer media times. A time base is seconds per tick.

use core::cmp::Ordering;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TimeError {
    InvalidTimeBase,
    Overflow,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Rounding {
    TowardZero,
    Floor,
    Ceil,
    /// Round to the nearest tick, with half ticks away from zero.
    Nearest,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct TimeBase {
    numerator: u32,
    denominator: u32,
}

impl TimeBase {
    pub const MILLIS: Self = Self {
        numerator: 1,
        denominator: 1_000,
    };
    pub const NANOS: Self = Self {
        numerator: 1,
        denominator: 1_000_000_000,
    };

    pub const fn new(numerator: u32, denominator: u32) -> Result<Self, TimeError> {
        if numerator == 0 || denominator == 0 {
            return Err(TimeError::InvalidTimeBase);
        }
        Ok(Self {
            numerator,
            denominator,
        })
    }

    pub const fn numerator(self) -> u32 {
        self.numerator
    }

    pub const fn denominator(self) -> u32 {
        self.denominator
    }
}

/// Signed ticks relative to a caller-chosen origin. Use absolute frame or
/// sample positions rather than adding repeatedly rounded increments.
#[derive(Clone, Copy, Debug)]
pub struct Timestamp {
    pub ticks: i64,
    pub base: TimeBase,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Timestamps {
    pub pts: Option<Timestamp>,
    pub dts: Option<Timestamp>,
}

impl Timestamp {
    pub const fn new(ticks: i64, base: TimeBase) -> Self {
        Self { ticks, base }
    }

    pub fn rescale(self, base: TimeBase, rounding: Rounding) -> Result<Self, TimeError> {
        let negative = self.ticks.is_negative();
        let magnitude = scale(
            self.ticks.unsigned_abs(),
            self.base,
            base,
            negative,
            rounding,
        );
        let signed = if negative {
            -(magnitude as i128)
        } else {
            magnitude as i128
        };
        let ticks = i64::try_from(signed).map_err(|_| TimeError::Overflow)?;
        Ok(Self::new(ticks, base))
    }
}

impl Ord for Timestamp {
    fn cmp(&self, other: &Self) -> Ordering {
        (i128::from(self.ticks)
            * i128::from(self.base.numerator)
            * i128::from(other.base.denominator))
        .cmp(
            &(i128::from(other.ticks)
                * i128::from(other.base.numerator)
                * i128::from(self.base.denominator)),
        )
    }
}

impl PartialOrd for Timestamp {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl PartialEq for Timestamp {
    fn eq(&self, other: &Self) -> bool {
        self.cmp(other) == Ordering::Equal
    }
}

impl Eq for Timestamp {}

/// Nonnegative elapsed time. Use MILLIS with SunlightOS monotonic clock ticks
/// and NANOS with nanosecond clocks. Conversion does not choose a clock origin.
#[derive(Clone, Copy, Debug)]
pub struct MediaDuration {
    pub ticks: u64,
    pub base: TimeBase,
}

impl MediaDuration {
    pub const fn new(ticks: u64, base: TimeBase) -> Self {
        Self { ticks, base }
    }

    pub const fn from_monotonic_millis(millis: u64) -> Self {
        Self::new(millis, TimeBase::MILLIS)
    }

    pub fn to_monotonic_millis(self, rounding: Rounding) -> Result<u64, TimeError> {
        self.rescale(TimeBase::MILLIS, rounding)
            .map(|value| value.ticks)
    }

    pub fn rescale(self, base: TimeBase, rounding: Rounding) -> Result<Self, TimeError> {
        let ticks = u64::try_from(scale(self.ticks, self.base, base, false, rounding))
            .map_err(|_| TimeError::Overflow)?;
        Ok(Self::new(ticks, base))
    }
}

fn scale(ticks: u64, from: TimeBase, to: TimeBase, negative: bool, rounding: Rounding) -> u128 {
    let numerator = u128::from(ticks) * u128::from(from.numerator) * u128::from(to.denominator);
    let denominator = u128::from(from.denominator) * u128::from(to.numerator);
    let quotient = numerator / denominator;
    let remainder = numerator % denominator;
    let increment = match rounding {
        Rounding::TowardZero => false,
        Rounding::Floor => negative && remainder != 0,
        Rounding::Ceil => !negative && remainder != 0,
        Rounding::Nearest => remainder * 2 >= denominator,
    };
    quotient + u128::from(increment)
}
