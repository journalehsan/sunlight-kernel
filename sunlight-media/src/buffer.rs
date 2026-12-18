//! Two owned payload slots for use across a producer/consumer handoff.

use crate::generation::{Generation, PlaybackGenerations};
use alloc::{sync::Arc, vec::Vec};
use core::sync::atomic::{AtomicBool, Ordering};

pub const BUFFER_SLOTS: usize = 2;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum BufferError {
    InvalidSize,
    Overflow,
    Capacity,
    Backpressure,
    Allocation,
    Cancelled,
}

/// Checked size of tightly packed data. Format-specific stride, dimensions and
/// padding limits remain the responsibility of the producer.
pub fn packed_bytes(
    width: usize,
    height: usize,
    bytes_per_pixel: usize,
) -> Result<usize, BufferError> {
    if width == 0 || height == 0 || bytes_per_pixel == 0 {
        return Err(BufferError::InvalidSize);
    }
    width
        .checked_mul(height)
        .and_then(|area| area.checked_mul(bytes_per_pixel))
        .ok_or(BufferError::Overflow)
}

#[derive(Debug)]
struct Slots([AtomicBool; BUFFER_SLOTS]);

/// Unique admission owner. At most two payloads can exist, including leases
/// retained by consumers or by cancelled generations. Keep one pool per
/// session across generations to preserve that bound during transitions.
#[derive(Debug)]
pub struct BufferPool {
    slots: Arc<Slots>,
    max_bytes_per_slot: usize,
}

impl BufferPool {
    pub fn new(max_bytes_per_slot: usize) -> Result<Self, BufferError> {
        if max_bytes_per_slot == 0 {
            return Err(BufferError::InvalidSize);
        }
        if max_bytes_per_slot > isize::MAX as usize {
            return Err(BufferError::Overflow);
        }
        Ok(Self {
            slots: Arc::new(Slots(core::array::from_fn(|_| AtomicBool::new(false)))),
            max_bytes_per_slot,
        })
    }

    pub fn byte_capacity(&self) -> usize {
        BUFFER_SLOTS * self.max_bytes_per_slot
    }

    /// Diagnostic snapshot. It can change as soon as a worker drops a lease.
    pub fn occupied(&self) -> usize {
        self.slots
            .0
            .iter()
            .filter(|slot| slot.load(Ordering::Acquire))
            .count()
    }

    /// Acquire without waiting. Full pools do not allocate. A successful
    /// admission allocates exactly the requested payload capacity.
    pub fn acquire(
        &self,
        generation: &Generation,
        bytes: usize,
    ) -> Result<BufferLease, BufferError> {
        if generation.is_cancelled() {
            return Err(BufferError::Cancelled);
        }
        if bytes == 0 {
            return Err(BufferError::InvalidSize);
        }
        if bytes > self.max_bytes_per_slot {
            return Err(BufferError::Capacity);
        }
        let index = self
            .slots
            .0
            .iter()
            .position(|slot| {
                slot.compare_exchange(false, true, Ordering::AcqRel, Ordering::Relaxed)
                    .is_ok()
            })
            .ok_or(BufferError::Backpressure)?;
        let mut lease = BufferLease {
            bytes: Vec::new(),
            generation: generation.clone(),
            slots: self.slots.clone(),
            index,
        };
        lease
            .bytes
            .try_reserve_exact(bytes)
            .map_err(|_| BufferError::Allocation)?;
        lease.bytes.resize(bytes, 0);
        if generation.is_cancelled() {
            return Err(BufferError::Cancelled);
        }
        Ok(lease)
    }
}

/// An exclusively owned payload and its slot. Moving it does not copy bytes.
/// A consumer should synchronously publish through PlaybackGenerations.
#[derive(Debug)]
pub struct BufferLease {
    bytes: Vec<u8>,
    generation: Generation,
    slots: Arc<Slots>,
    index: usize,
}

impl BufferLease {
    pub fn generation(&self) -> &Generation {
        &self.generation
    }

    pub fn bytes(&self) -> &[u8] {
        &self.bytes
    }

    pub fn bytes_mut(&mut self) -> &mut [u8] {
        &mut self.bytes
    }

    /// Commit using the generation attached at admission.
    pub fn publish<R>(
        self,
        session: &mut PlaybackGenerations,
        commit: impl FnOnce(Self) -> R,
    ) -> Result<R, Self> {
        let generation = self.generation.clone();
        session.publish(&generation, self, commit)
    }
}

impl Drop for BufferLease {
    fn drop(&mut self) {
        drop(core::mem::take(&mut self.bytes));
        self.slots.0[self.index].store(false, Ordering::Release);
    }
}
