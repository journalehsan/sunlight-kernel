//! Absolute deadlines for constant-rate video. Caller supplies monotonic nanoseconds.
use crate::{
    generation::Generation,
    timing::{MediaDuration, Rounding, TimeBase, Timestamp},
};

#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub enum State {
    Playing,
    Paused,
    Ended,
    Stopped,
}
#[derive(Debug, PartialEq, Eq)]
pub enum Decision {
    Wait(u64),
    Due,
    Late(u64),
    Expired,
    Cancelled,
    Obsolete,
    Hold,
}
#[derive(Debug, PartialEq, Eq)]
pub enum ClockError {
    Timestamp,
    Overflow,
    Transition,
}
type Result<T> = core::result::Result<T, ClockError>;

pub struct VideoClock {
    generation: Generation,
    first: Timestamp,
    anchor: u64,
    offset: u64,
    preceding: u64,
    state: State,
    frozen: u64,
}
impl VideoClock {
    pub fn start(generation: &Generation, first: Option<Timestamp>, now: u64) -> Result<Self> {
        if generation.is_cancelled() {
            return Err(ClockError::Transition);
        }
        Ok(Self {
            generation: generation.clone(),
            first: first.ok_or(ClockError::Timestamp)?,
            anchor: now,
            offset: 0,
            preceding: 0,
            state: State::Playing,
            frozen: 0,
        })
    }
    pub fn state(&self) -> State {
        self.state
    }
    fn position(&self, pts: Timestamp) -> Result<u64> {
        if pts.base != self.first.base || pts.ticks < self.first.ticks {
            return Err(ClockError::Timestamp);
        }
        let ticks = self
            .preceding
            .checked_add(pts.ticks.abs_diff(self.first.ticks))
            .ok_or(ClockError::Overflow)?;
        MediaDuration::new(ticks, pts.base)
            .rescale(TimeBase::NANOS, Rounding::Ceil)
            .map(|value| value.ticks)
            .map_err(|_| ClockError::Overflow)
    }
    pub fn deadline(&self, pts: Timestamp) -> Result<u64> {
        self.position(pts)?
            .checked_sub(self.offset)
            .and_then(|delta| self.anchor.checked_add(delta))
            .ok_or(ClockError::Overflow)
    }
    pub fn decide(&self, token: &Generation, pts: Timestamp, now: u64) -> Result<Decision> {
        if !self.generation.is_same(token) {
            return Ok(Decision::Obsolete);
        }
        if token.is_cancelled() || self.state == State::Stopped {
            return Ok(Decision::Cancelled);
        }
        if self.state != State::Playing {
            return Ok(Decision::Hold);
        }
        let target = self.deadline(pts)?;
        if now < target {
            return Ok(Decision::Wait(target - now));
        }
        let next = Timestamp::new(
            pts.ticks.checked_add(1).ok_or(ClockError::Overflow)?,
            pts.base,
        );
        Ok(if now >= self.deadline(next)? {
            Decision::Expired
        } else if now == target {
            Decision::Due
        } else {
            Decision::Late(now - target)
        })
    }
    pub fn pause(&mut self, now: u64) -> Result<()> {
        if self.state != State::Playing || now < self.anchor {
            return Err(ClockError::Transition);
        }
        self.frozen = now;
        self.state = State::Paused;
        Ok(())
    }
    pub fn step(&mut self, pts: Timestamp) -> Result<()> {
        if self.state != State::Paused {
            return Err(ClockError::Transition);
        }
        self.offset = self.position(pts)?;
        self.anchor = self.frozen;
        Ok(())
    }
    pub fn resume(&mut self, now: u64) -> Result<()> {
        if self.state != State::Paused || now < self.frozen {
            return Err(ClockError::Transition);
        }
        self.anchor = self
            .anchor
            .checked_add(now - self.frozen)
            .ok_or(ClockError::Overflow)?;
        self.state = State::Playing;
        Ok(())
    }
    pub fn finish(&mut self, observed: u64, now: u64) -> Result<bool> {
        if self.state != State::Playing || observed == 0 || self.generation.is_cancelled() {
            return Err(ClockError::Transition);
        }
        let end = self
            .first
            .ticks
            .checked_add_unsigned(observed)
            .ok_or(ClockError::Overflow)?;
        if now < self.deadline(Timestamp::new(end, self.first.base))? {
            return Ok(false);
        }
        self.preceding = self
            .preceding
            .checked_add(observed)
            .ok_or(ClockError::Overflow)?;
        self.state = State::Ended;
        Ok(true)
    }
    pub fn next_loop(&mut self, token: &Generation) -> Result<()> {
        if self.state != State::Ended || token.is_cancelled() || !self.generation.is_cancelled() {
            return Err(ClockError::Transition);
        }
        self.generation = token.clone();
        self.state = State::Playing;
        Ok(())
    }
    pub fn stop(&mut self) {
        self.state = State::Stopped;
    }
}
