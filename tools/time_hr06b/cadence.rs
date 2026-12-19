/// Frame n falls at epoch + ceil(n * denominator * 1s / numerator).
pub struct Cadence {
    epoch: u64,
    numerator: u32,
    denominator: u32,
    next: u64,
}

impl Cadence {
    pub fn new(epoch: u64, numerator: u32, denominator: u32) -> Self {
        assert!(numerator > 0 && denominator > 0);
        Self {
            epoch,
            numerator,
            denominator,
            next: 1,
        }
    }

    pub fn deadline(&self) -> u64 {
        self.at(self.next)
    }
    pub fn last_deadline(&self) -> u64 {
        self.at(self.next - 1)
    }
    fn at(&self, index: u64) -> u64 {
        let delta = (u128::from(index) * self.period()).div_ceil(self.numerator.into());
        self.epoch.saturating_add(delta.min(u64::MAX.into()) as u64)
    }

    fn period(&self) -> u128 {
        u128::from(self.denominator) * 1_000_000_000
    }

    pub fn advance(&mut self, now: u64) -> Option<u64> {
        let elapsed = u128::from(now.saturating_sub(self.epoch));
        let current = (elapsed * u128::from(self.numerator) / self.period()) as u64;
        let skipped = current.checked_sub(self.next)?;
        self.next = current + 1;
        Some(skipped)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exact_boundary_and_stall() {
        for (n, d) in [(1, 1), (24, 1), (30, 1), (60, 1), (24000, 1001)] {
            let mut c = Cadence::new(73, n, d);
            for _ in 0..1000 {
                let t = c.deadline();
                assert_eq!(c.advance(t - 1), None);
                assert_eq!(c.advance(t), Some(0));
            }
            let t = c.deadline() + 10_000_000_000;
            assert!(c.advance(t).unwrap() >= 9);
            assert!(c.deadline() > t);
        }
    }
}
