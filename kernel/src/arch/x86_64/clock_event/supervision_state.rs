const PM_MASK: u32 = 0xff_ffff;
const PM_HZ: u32 = 3_579_545;
const fn ms(value: u32) -> u32 {
    (PM_HZ * value).div_ceil(1000)
}

pub const SUSPECT: u32 = ms(20);
pub const CONFIRM: u32 = ms(30);
pub const MIN_GAP: u32 = ms(5);
pub const MAX_GAP: u32 = ms(30);
pub const MAX_AGE: u32 = ms(100);
pub const ACK_LIMIT: u32 = ms(50);

pub fn elapsed(now: u32, then: u32) -> u32 {
    now.wrapping_sub(then) & PM_MASK
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    Dormant = 0,
    Armed = 1,
    Claimed = 2,
    Restoring = 3,
    Countdown = 4,
    Retired = 5,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Progress(pub u64);

impl Progress {
    pub const fn new() -> Self {
        Self(0)
    }

    pub fn phase(self) -> Phase {
        match (self.0 >> 24) & 7 {
            0 => Phase::Dormant,
            1 => Phase::Armed,
            2 => Phase::Claimed,
            3 => Phase::Restoring,
            4 => Phase::Countdown,
            _ => Phase::Retired,
        }
    }

    pub fn generation(self) -> u64 {
        self.0 >> 63
    }

    pub fn reference(self) -> u32 {
        self.0 as u32 & PM_MASK
    }

    pub fn transition(self, phase: Phase, raw: u32) -> Self {
        let generation = if matches!(phase, Phase::Countdown | Phase::Retired) {
            1 << 63
        } else {
            self.0 & (1 << 63)
        };
        Self(
            generation
                | (self.0 & 0x7fff_ffff_f800_0000)
                | ((phase as u64) << 24)
                | u64::from(raw & PM_MASK),
        )
    }

    pub fn complete(self, raw: u32) -> Option<Self> {
        if !matches!(self.phase(), Phase::Armed | Phase::Claimed) {
            return None;
        }
        let next = self.transition(Phase::Armed, raw).0.checked_add(1 << 27)?;
        (next >> 63 == self.generation()).then_some(Self(next))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Observation {
    Fresh,
    Inconclusive,
    Suspect,
    Confirmed,
}

pub fn observe(progress: Progress, raw: u32, previous: Progress, prev_raw: u32) -> Observation {
    let age = elapsed(raw, progress.reference());
    if progress.phase() != Phase::Armed || age < SUSPECT {
        return Observation::Fresh;
    }
    if age > MAX_AGE {
        return Observation::Inconclusive;
    }
    if previous != progress {
        return Observation::Suspect;
    }
    let gap = elapsed(raw, prev_raw);
    if !(MIN_GAP..=MAX_GAP).contains(&gap) {
        return Observation::Inconclusive;
    }
    if age >= CONFIRM && elapsed(prev_raw, progress.reference()) >= SUSPECT {
        Observation::Confirmed
    } else {
        Observation::Suspect
    }
}
