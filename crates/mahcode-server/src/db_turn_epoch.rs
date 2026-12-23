//! In-memory per-session turn epochs and queue depth.
//!
//! A queued turn records the epoch before it waits on the session's turn
//! lock. A stop bumps the epoch, so every turn that was already waiting sees a
//! changed value once it acquires the lock and is discarded instead of run.
//! Turns queued after the stop read the new epoch and run normally.

use mahcode_core::SessionId;

use crate::Database;

/// Epoch and number of turns currently waiting on one session's turn lock.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct TurnQueueState {
    epoch: u64,
    waiting: usize,
}

impl Database {
    /// Current turn epoch for `id` (zero until the first stop).
    pub(crate) fn turn_epoch(&self, id: SessionId) -> u64 {
        self.turn_epochs
            .lock()
            .expect("turn epochs poisoned")
            .get(&id)
            .map_or(0, |queue| queue.epoch)
    }

    /// Invalidate every turn currently queued for `id`. Returns how many turns
    /// were waiting on the lock and are now discarded.
    pub(crate) fn bump_turn_epoch(&self, id: SessionId) -> usize {
        let mut epochs = self.turn_epochs.lock().expect("turn epochs poisoned");
        let queue = epochs.entry(id).or_default();
        queue.epoch += 1;
        queue.waiting
    }

    /// Register a turn that is about to wait for the lock; returns its epoch.
    pub(crate) fn enter_turn_queue(&self, id: SessionId) -> u64 {
        let mut epochs = self.turn_epochs.lock().expect("turn epochs poisoned");
        let queue = epochs.entry(id).or_default();
        queue.waiting += 1;
        queue.epoch
    }

    /// Unregister a turn that acquired the lock or gave up waiting.
    pub(crate) fn leave_turn_queue(&self, id: SessionId) {
        let mut epochs = self.turn_epochs.lock().expect("turn epochs poisoned");
        if let Some(queue) = epochs.get_mut(&id) {
            queue.waiting = queue.waiting.saturating_sub(1);
        }
    }

    /// Number of turns currently waiting on `id`'s turn lock.
    pub(crate) fn turn_queue_depth(&self, id: SessionId) -> usize {
        self.turn_epochs
            .lock()
            .expect("turn epochs poisoned")
            .get(&id)
            .map_or(0, |queue| queue.waiting)
    }
}
