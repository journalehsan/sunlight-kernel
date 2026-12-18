use core::sync::atomic::{
    AtomicU64,
    Ordering::{AcqRel, Acquire},
};

#[derive(Clone, Copy, Debug)]
pub struct Epoch {
    pub cycles: u64,
    pub ns: u64,
    pub hz: u64,
}

pub fn plausible(hz: u64) -> bool {
    (100_000_000..=10_000_000_000).contains(&hz)
}

pub fn capable(tsc: bool, invariant: bool) -> bool {
    tsc && invariant
}

impl Epoch {
    pub fn at(self, cycles: u64) -> Option<u64> {
        if !plausible(self.hz) {
            return None;
        }
        let delta = cycles.checked_sub(self.cycles)?;
        let elapsed = u128::from(delta) * 1_000_000_000 / u128::from(self.hz);
        self.ns.checked_add(elapsed.try_into().ok()?)
    }
}

pub fn ppm(measured: u64, expected: u64) -> Option<u64> {
    if !plausible(expected) || !plausible(measured) {
        return None;
    }
    Some((measured.abs_diff(expected) * 1_000_000).div_ceil(expected))
}

pub fn validate(hz: u64, crystal: Option<u64>, samples: &[(u64, u64); 5]) -> bool {
    plausible(hz)
        && crystal.is_none_or(|v| ppm(v, hz).is_some_and(|p| p <= 500))
        && samples
            .iter()
            .all(|&(rate, error)| ppm(rate, hz).is_some_and(|p| p.saturating_add(error) <= 500))
}

#[derive(Default)]
pub struct Skew {
    low: i128,
    high: i128,
    count: usize,
}
impl Skew {
    pub fn observe(&mut self, before: u64, remote: u64, after: u64) -> bool {
        if after < before {
            return false;
        }
        let low = remote as i128 - after as i128;
        let high = remote as i128 - before as i128;
        if self.count == 0 {
            self.low = low;
            self.high = high
        }
        self.low = self.low.max(low);
        self.high = self.high.min(high);
        self.count += 1;
        self.low <= self.high
    }
    pub fn bound(&self, hz: u64) -> Option<u64> {
        if self.count < 16 || self.low > self.high || !plausible(hz) {
            return None;
        }
        let ns = (self.low.abs().max(self.high.abs()) * 1_000_000_000).div_euclid(hz as i128);
        u64::try_from(ns + 1).ok().filter(|&n| n <= 500)
    }
    pub fn interval(&self) -> (i128, i128) {
        (self.low, self.high)
    }
}

const RETIRED: u64 = 1 << 63;
const LIMIT: u64 = RETIRED - 1;
const MASK: u64 = 0xffffff;
const HORIZON: u64 = 20_000_000;

pub struct Reference {
    start: u32,
    base: u64,
    elapsed: AtomicU64,
}

impl Reference {
    pub fn new(start: u32, base: u64) -> Self {
        Self {
            start,
            base,
            elapsed: AtomicU64::new(0),
        }
    }
    fn ns(&self, ticks: u64) -> u64 {
        let delta = u128::from(ticks) * 1_000_000_000 / 3_579_545;
        self.base
            .saturating_add(delta.min(LIMIT as u128) as u64)
            .min(LIMIT)
    }
    pub fn cached(&self) -> u64 {
        self.ns(self.elapsed.load(Acquire))
    }
    pub fn refresh(&self, sample: impl FnOnce() -> Option<u32>) -> Option<u64> {
        let old = self.elapsed.load(Acquire);
        let raw = u64::from(sample()?);
        let delta = raw.wrapping_sub(self.start as u64).wrapping_sub(old) & MASK;
        let next = old.saturating_add(delta);
        let ticks = match self.elapsed.compare_exchange(old, next, AcqRel, Acquire) {
            Ok(_) => next,
            Err(seen) => seen,
        };
        Some(self.ns(ticks))
    }
}

#[repr(align(64))]
pub struct Timeline {
    floor: AtomicU64,
}
impl Timeline {
    pub const fn new() -> Self {
        Self {
            floor: AtomicU64::new(0),
        }
    }
    pub fn failed(&self) -> bool {
        self.floor.load(Acquire) & RETIRED != 0
    }
    pub fn watermark(&self) -> u64 {
        self.floor.load(Acquire) & LIMIT
    }
    pub fn retire(&self) {
        self.floor.fetch_or(RETIRED, AcqRel);
    }
    pub fn validate(
        &self,
        epoch: Epoch,
        reference: &Reference,
        mut cycles: impl FnMut() -> u64,
        sample: impl FnOnce() -> Option<u32>,
    ) {
        if self.failed() {
            reference.refresh(sample);
            return;
        }
        let before = epoch.at(cycles());
        let Some(ns) = reference.refresh(sample) else {
            self.retire();
            return;
        };
        let after = epoch.at(cycles());
        if before.is_none_or(|value| value > ns + HORIZON)
            || after.is_none_or(|value| value.saturating_add(HORIZON) < ns)
        {
            self.retire();
        }
    }
    pub fn guarded(
        &self,
        epoch: Epoch,
        reference: &Reference,
        cycles: impl FnOnce() -> u64,
        sample: impl FnOnce() -> Option<u32>,
    ) -> u64 {
        let prior = self.floor.load(Acquire);
        let anchor = reference.cached();
        if prior & RETIRED != 0 {
            return self.publish(prior, anchor);
        }
        if let Some(now) = epoch.at(cycles()).filter(|&now| {
            now <= LIMIT && now.saturating_add(1000) >= prior && now + HORIZON >= anchor
        }) {
            if now <= anchor + HORIZON
                || reference
                    .refresh(sample)
                    .is_some_and(|ns| now <= ns + HORIZON)
            {
                return self.publish(prior, now);
            }
        }
        self.retire();
        self.publish(prior | RETIRED, reference.cached())
    }
    pub fn coarse(&self, coarse: impl FnOnce() -> u64) -> u64 {
        let prior = self.floor.load(Acquire);
        self.publish(prior, coarse())
    }
    fn publish(&self, prior: u64, now: u64) -> u64 {
        let next = (prior & RETIRED) | now.min(LIMIT);
        if next <= prior {
            return prior & LIMIT;
        }
        match self.floor.compare_exchange(prior, next, AcqRel, Acquire) {
            Ok(_) => next & LIMIT,
            Err(seen) => seen & LIMIT,
        }
    }
    #[cfg(test)]
    pub fn read(
        &self,
        epoch: Option<Epoch>,
        cycles: impl FnOnce() -> u64,
        coarse: impl FnOnce() -> u64,
    ) -> u64 {
        if let Some(base) = epoch {
            let reference = Reference::new(0, 0);
            let value = self.guarded(base, &reference, cycles, || None);
            if !self.failed() {
                return value;
            }
        }
        self.coarse(coarse)
    }
    #[cfg(feature = "time_hr_smp_test")]
    pub(super) fn original(
        &self,
        epoch: Option<Epoch>,
        mut cycles: impl FnMut() -> u64,
        coarse: impl Fn() -> u64,
    ) -> u64 {
        let mut prior = self.watermark();
        for _ in 0..65536 {
            if let Some(base) = epoch.filter(|_| !self.failed()) {
                if let Some(now) = base.at(cycles()) {
                    if now >= prior {
                        match self.floor.compare_exchange(prior, now, AcqRel, Acquire) {
                            Ok(_) => return now,
                            Err(new) => {
                                prior = new;
                                continue;
                            }
                        }
                    }
                    if prior - now <= 1000 {
                        return prior;
                    }
                }
                self.retire();
            }
            let tick = coarse();
            return self.publish(self.floor.load(Acquire), tick);
        }
        u64::MAX
    }
}
