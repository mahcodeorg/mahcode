//! A FIFO queue bounded by bytes, shared by everything that sits between a
//! producer and a socket (direct WebSockets and both ends of the relay).
//!
//! An item's bytes stay counted until its [`Permit`] is dropped, so the message
//! being written is part of the limit. A producer that can wait uses
//! [`ByteSender::send`]; one that cannot uses [`ByteSender::try_send`], which
//! latches the queue as overflowed. Control items ([`ByteSender::control`])
//! have their own budget, so a full data budget never holds them back.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use tokio::sync::{Notify, OwnedSemaphorePermit, Semaphore, watch};

/// The queue takes no more items.
#[derive(Debug, PartialEq, Eq)]
pub struct Closed;

/// An item's share of the budget; dropping it releases the bytes.
pub type Permit = Option<OwnedSemaphorePermit>;

struct State<T> {
    items: VecDeque<(T, Permit)>,
    closed: bool,
    aborted: bool,
}

struct Shared<T> {
    data_limit: usize,
    control_limit: usize,
    data: Arc<Semaphore>,
    control: Arc<Semaphore>,
    state: Mutex<State<T>>,
    ready: Notify,
    overflowed: watch::Sender<bool>,
    senders: AtomicUsize,
}

impl<T> Shared<T> {
    fn state(&self) -> MutexGuard<'_, State<T>> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Refuse further items and release waiting producers.
    fn close(&self, state: &mut State<T>) {
        state.closed = true;
        self.data.close();
        self.control.close();
    }
}

/// A queue holding at most `data_limit` bytes of data and `control_limit`
/// bytes of control items.
pub(crate) fn channel<T>(
    data_limit: usize,
    control_limit: usize,
) -> (ByteSender<T>, ByteReceiver<T>) {
    let data_limit = data_limit
        .min(Semaphore::MAX_PERMITS)
        .min(u32::MAX as usize);
    let control_limit = control_limit
        .min(Semaphore::MAX_PERMITS)
        .min(u32::MAX as usize);
    let shared = Arc::new(Shared {
        data_limit,
        control_limit,
        data: Arc::new(Semaphore::new(data_limit)),
        control: Arc::new(Semaphore::new(control_limit)),
        state: Mutex::new(State {
            items: VecDeque::new(),
            closed: false,
            aborted: false,
        }),
        ready: Notify::new(),
        overflowed: watch::Sender::new(false),
        senders: AtomicUsize::new(1),
    });
    let sender = ByteSender {
        shared: Arc::clone(&shared),
    };
    (sender, ByteReceiver { shared })
}

/// Cloneable producer side.
pub(crate) struct ByteSender<T> {
    shared: Arc<Shared<T>>,
}

impl<T> Clone for ByteSender<T> {
    fn clone(&self) -> Self {
        self.shared.senders.fetch_add(1, Ordering::AcqRel);
        Self {
            shared: Arc::clone(&self.shared),
        }
    }
}

impl<T> Drop for ByteSender<T> {
    fn drop(&mut self) {
        if self.shared.senders.fetch_sub(1, Ordering::AcqRel) == 1 {
            self.shared.ready.notify_one();
        }
    }
}

/// An item larger than the whole budget costs all of it, so it passes an empty
/// queue and can never be undeliverable.
fn permits(cost: usize, limit: usize) -> u32 {
    u32::try_from(cost.min(limit)).unwrap_or(u32::MAX)
}

impl<T> ByteSender<T> {
    fn push(&self, item: T, permit: Permit) -> Result<(), Closed> {
        let mut state = self.shared.state();
        if state.closed {
            return Err(Closed);
        }
        state.items.push_back((item, permit));
        drop(state);
        self.shared.ready.notify_one();
        Ok(())
    }

    fn take_now(&self, budget: &Arc<Semaphore>, permits: u32, item: T) -> Result<(), Closed> {
        if self.shared.state().closed {
            return Err(Closed);
        }
        match Arc::clone(budget).try_acquire_many_owned(permits) {
            Ok(permit) => self.push(item, Some(permit)),
            Err(_) => {
                self.overflow();
                Err(Closed)
            }
        }
    }

    /// Queue without waiting; not fitting overflows the queue for good.
    pub(crate) fn try_send(&self, item: T, cost: usize) -> Result<(), Closed> {
        let permits = permits(cost, self.shared.data_limit);
        self.take_now(&self.shared.data, permits, item)
    }

    /// Queue a control item. It never waits for data to drain.
    pub(crate) fn control(&self, item: T, cost: usize) -> Result<(), Closed> {
        let permits = permits(cost, self.shared.control_limit);
        self.take_now(&self.shared.control, permits, item)
    }

    /// Wait until `cost` bytes fit.
    pub(crate) fn reserve(
        &self,
        cost: usize,
    ) -> impl Future<Output = Result<Permit, Closed>> + Send + use<T> {
        let budget = Arc::clone(&self.shared.data);
        let permits = permits(cost, self.shared.data_limit);
        async move {
            let permit = budget.acquire_many_owned(permits).await;
            permit.map(Some).map_err(|_| Closed)
        }
    }

    /// Queue an item whose bytes were [reserved](Self::reserve).
    pub(crate) fn send_reserved(&self, item: T, permit: Permit) -> Result<(), Closed> {
        self.push(item, permit)
    }

    /// Queue, waiting for room.
    pub(crate) async fn send(&self, item: T, cost: usize) -> Result<(), Closed> {
        let permit = self.reserve(cost).await?;
        self.push(item, permit)
    }

    /// Queue `last` behind what is already there and take nothing after it.
    pub(crate) fn finish(&self, last: T) {
        let mut state = self.shared.state();
        if !state.closed {
            state.items.push_back((last, None));
            self.shared.close(&mut state);
        }
        drop(state);
        self.shared.ready.notify_one();
    }

    /// Discard everything queued, then deliver only `last`.
    pub(crate) fn abort(&self, last: Option<T>) {
        let mut state = self.shared.state();
        state.items.clear();
        state.items.extend(last.map(|item| (item, None)));
        state.aborted = true;
        self.shared.close(&mut state);
        drop(state);
        self.shared.ready.notify_one();
    }

    fn overflow(&self) {
        let mut state = self.shared.state();
        self.shared.close(&mut state);
        drop(state);
        self.shared
            .overflowed
            .send_if_modified(|overflowed| !std::mem::replace(overflowed, true));
        self.shared.ready.notify_one();
    }

    /// Whether a non-waiting send ever failed to fit.
    pub(crate) fn has_overflowed(&self) -> bool {
        *self.shared.overflowed.borrow()
    }

    /// Resolves once the queue overflowed, also if that already happened.
    pub(crate) fn overflowed(&self) -> impl Future<Output = ()> + use<T>
    where
        T: Send + 'static,
    {
        let mut signal = self.shared.overflowed.subscribe();
        let shared = Arc::clone(&self.shared);
        async move {
            // `shared` keeps the signal's sender alive, so this cannot fail.
            let _ = signal.wait_for(|overflowed| *overflowed).await;
            drop(shared);
        }
    }

    /// Data bytes queued, being written, or already set aside for a waiting
    /// sender.
    pub(crate) fn queued_bytes(&self) -> usize {
        self.shared.data_limit - self.shared.data.available_permits()
    }

    /// Items waiting in the queue.
    pub(crate) fn queued_items(&self) -> usize {
        self.shared.state().items.len()
    }

    /// Whether the queue takes no more items.
    pub(crate) fn is_closed(&self) -> bool {
        self.shared.state().closed
    }

    /// Whether both senders feed the same queue.
    pub(crate) fn same_queue(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.shared, &other.shared)
    }
}

/// The single consumer. Dropping it frees everything still queued.
pub(crate) struct ByteReceiver<T> {
    shared: Arc<Shared<T>>,
}

impl<T> ByteReceiver<T> {
    /// The next item; hold the permit until it is written. `None` once nothing
    /// more can arrive.
    pub(crate) async fn recv(&mut self) -> Option<(T, Permit)> {
        loop {
            {
                let mut state = self.shared.state();
                if let Some(entry) = state.items.pop_front() {
                    return Some(entry);
                }
                if state.aborted || self.shared.senders.load(Ordering::Acquire) == 0 {
                    return None;
                }
            }
            // `notify_one` stores a wake-up, so none is lost in between.
            self.shared.ready.notified().await;
        }
    }

    /// The next item if one is already queued.
    #[cfg(test)]
    pub(crate) fn try_recv(&mut self) -> Option<(T, Permit)> {
        self.shared.state().items.pop_front()
    }
}

impl<T> Drop for ByteReceiver<T> {
    fn drop(&mut self) {
        let mut state = self.shared.state();
        state.items.clear();
        self.shared.close(&mut state);
    }
}

#[cfg(test)]
#[path = "byte_queue_tests.rs"]
mod tests;
