//! Cooperative cancellation and serialized publication for a single session.

use alloc::sync::Arc;
use core::sync::atomic::{AtomicBool, Ordering};

/// A worker's owned handle to one playback generation.
///
/// Identity is the shared allocation. It cannot wrap, and storage cannot be
/// reused while any worker can still reference it.
#[derive(Clone, Debug)]
pub struct Generation(Arc<AtomicBool>);

impl Generation {
    pub fn is_cancelled(&self) -> bool {
        self.0.load(Ordering::Acquire)
    }

    pub fn is_same(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

/// The session owner serializes transitions and publication through this value.
/// Workers may hold generations but cannot change or publish through the owner.
#[derive(Default, Debug)]
pub struct PlaybackGenerations {
    current: Option<Generation>,
}

impl PlaybackGenerations {
    pub const fn new() -> Self {
        Self { current: None }
    }

    /// Invalidate old work and start a generation for open, seek or restart.
    pub fn begin(&mut self) -> Generation {
        self.cancel();
        let next = Generation(Arc::new(AtomicBool::new(false)));
        self.current = Some(next.clone());
        next
    }

    /// Stop or close without waiting for workers in blocking calls.
    pub fn cancel(&mut self) {
        if let Some(old) = self.current.take() {
            old.0.store(true, Ordering::Release);
        }
    }

    /// Commit synchronously on the session owner. Stale values are returned
    /// untouched so the caller can recover or drop their resources.
    /// A later asynchronous handoff must carry the token and check it again.
    pub fn publish<T, R>(
        &mut self,
        generation: &Generation,
        value: T,
        commit: impl FnOnce(T) -> R,
    ) -> Result<R, T> {
        match &self.current {
            Some(current) if current.is_same(generation) => Ok(commit(value)),
            _ => Err(value),
        }
    }
}

impl Drop for PlaybackGenerations {
    fn drop(&mut self) {
        self.cancel();
    }
}
