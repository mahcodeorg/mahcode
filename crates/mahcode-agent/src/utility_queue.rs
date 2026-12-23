//! Limits how many utility model calls run at once; the rest wait their turn.
//!
//! Every [`crate::utility::UtilityCall`] takes a slot for each attempt, so a
//! job never holds one while it waits to retry or for another call. Calls a
//! person is waiting for go first; background calls leave one slot free.

use std::future::Future;
use std::sync::{Arc, LazyLock, Mutex, MutexGuard};

use mahcode_core::SessionId;
use tokio::sync::{oneshot, watch};

pub const DEFAULT_UTILITY_CONCURRENCY: usize = 3;
pub const MAX_UTILITY_CONCURRENCY: usize = 32;

/// With a single slot, a queued background call runs after this many waiting
/// calls have gone ahead of it.
const WAITING_PER_BACKGROUND: usize = 3;

tokio::task_local! {
    static CURRENT: Urgency;
}

/// Whether someone is waiting for a job's calls. Clones share the answer, so a
/// job can be moved up while its call is queued.
#[derive(Clone, Debug)]
pub struct Urgency {
    waiting: Arc<watch::Sender<bool>>,
    outlives_stop: bool,
}

impl Urgency {
    fn new(waiting: bool) -> Self {
        Self {
            waiting: Arc::new(watch::Sender::new(waiting)),
            outlives_stop: false,
        }
    }

    pub fn waiting() -> Self {
        Self::new(true)
    }

    pub fn background() -> Self {
        Self::new(false)
    }

    /// Stopping the chat does not remove this job's queued calls.
    pub fn outliving_stop(mut self) -> Self {
        self.outlives_stop = true;
        self
    }

    /// Someone started waiting.
    pub fn raise(&self) {
        self.set(true);
    }

    /// Nobody waits any more.
    pub fn lower(&self) {
        self.set(false);
    }

    fn set(&self, waiting: bool) {
        self.waiting
            .send_if_modified(|current| std::mem::replace(current, waiting) != waiting);
    }

    pub fn is_waiting(&self) -> bool {
        *self.waiting.borrow()
    }

    /// Give every utility call made inside `future`, on this task, this urgency.
    pub async fn scope<F: Future>(self, future: F) -> F::Output {
        CURRENT.scope(self, future).await
    }

    /// The urgency of the surrounding [`Urgency::scope`].
    pub fn current() -> Option<Self> {
        CURRENT.try_with(Clone::clone).ok()
    }
}

/// The queued call was removed because its chat was stopped or deleted.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
#[error("the queued request was removed")]
pub struct Removed;

struct Queued {
    id: u64,
    session_id: SessionId,
    urgency: Urgency,
    grant: oneshot::Sender<()>,
}

struct Inner {
    limit: usize,
    next_id: u64,
    /// In arrival order.
    queued: Vec<Queued>,
    /// `(id, started as background)`.
    running: Vec<(u64, bool)>,
    /// Waiting calls granted in a row while a background call was queued.
    passed_over: usize,
}

impl Inner {
    fn background_allowed(&self) -> bool {
        let running = self.running.iter().filter(|(_, background)| *background).count();
        running < self.limit.saturating_sub(1).max(1)
    }

    fn dispatch(&mut self) {
        while self.running.len() < self.limit {
            let waiting = self.queued.iter().position(|q| q.urgency.is_waiting());
            let background = self
                .background_allowed()
                .then(|| self.queued.iter().position(|q| !q.urgency.is_waiting()))
                .flatten();
            let starved = self.limit == 1 && self.passed_over >= WAITING_PER_BACKGROUND;
            let (index, is_background) = match (waiting, background) {
                (Some(_), Some(index)) if starved => (index, true),
                (Some(index), other) => {
                    if other.is_some() {
                        self.passed_over += 1;
                    }
                    (index, false)
                }
                (None, Some(index)) => (index, true),
                (None, None) => return,
            };
            if is_background {
                self.passed_over = 0;
            }
            let next = self.queued.remove(index);
            self.running.push((next.id, is_background));
            // A receiver already gone releases the slot through its permit.
            let _ = next.grant.send(());
        }
    }
}

/// The slots of one daemon.
pub struct UtilityQueue {
    inner: Mutex<Inner>,
}

impl UtilityQueue {
    pub fn new(limit: usize) -> Arc<Self> {
        Arc::new(Self {
            inner: Mutex::new(Inner {
                limit: limit.clamp(1, MAX_UTILITY_CONCURRENCY),
                next_id: 0,
                queued: Vec::new(),
                running: Vec::new(),
                passed_over: 0,
            }),
        })
    }

    /// The queue every call of this process uses.
    pub fn global() -> Arc<Self> {
        static GLOBAL: LazyLock<Arc<UtilityQueue>> =
            LazyLock::new(|| UtilityQueue::new(DEFAULT_UTILITY_CONCURRENCY));
        Arc::clone(&GLOBAL)
    }

    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn limit(&self) -> usize {
        self.lock().limit
    }

    /// Takes effect at once. Calls already running finish.
    pub fn set_limit(&self, limit: usize) {
        let mut inner = self.lock();
        inner.limit = limit.clamp(1, MAX_UTILITY_CONCURRENCY);
        inner.dispatch();
    }

    pub fn running(&self) -> usize {
        self.lock().running.len()
    }

    pub fn queued(&self) -> usize {
        self.lock().queued.len()
    }

    /// Wait for a slot. Dropping the future leaves the queue.
    pub async fn acquire(
        self: &Arc<Self>,
        session_id: SessionId,
        urgency: Urgency,
    ) -> Result<Permit, Removed> {
        let (grant, mut granted) = oneshot::channel();
        let mut changed = urgency.waiting.subscribe();
        // The permit exists from the start, so every exit cleans up.
        let permit = {
            let mut inner = self.lock();
            let id = inner.next_id;
            inner.next_id += 1;
            inner.queued.push(Queued {
                id,
                session_id,
                urgency: urgency.clone(),
                grant,
            });
            inner.dispatch();
            Permit {
                queue: Arc::clone(self),
                id,
            }
        };
        loop {
            tokio::select! {
                biased;
                result = &mut granted => return result.map(|()| permit).map_err(|_| Removed),
                Ok(()) = changed.changed() => self.lock().dispatch(),
            }
        }
    }

    /// Remove the queued calls of a stopped chat.
    pub fn remove_stopped(&self, session_id: SessionId) {
        self.lock()
            .queued
            .retain(|q| q.session_id != session_id || q.urgency.outlives_stop);
    }

    /// Remove every queued call of a deleted chat.
    pub fn remove_deleted(&self, session_id: SessionId) {
        self.lock().queued.retain(|q| q.session_id != session_id);
    }
}

/// A slot. Dropping it, on any exit, frees it.
pub struct Permit {
    queue: Arc<UtilityQueue>,
    id: u64,
}

impl Drop for Permit {
    fn drop(&mut self) {
        let mut inner = self.queue.lock();
        inner.queued.retain(|q| q.id != self.id);
        inner.running.retain(|(id, _)| *id != self.id);
        inner.dispatch();
    }
}

#[cfg(test)]
#[path = "utility_queue_tests.rs"]
mod tests;
