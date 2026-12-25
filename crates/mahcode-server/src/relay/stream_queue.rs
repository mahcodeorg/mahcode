//! What waits on the relay for one client socket: the daemon's Noise messages,
//! bounded per stream and counted against the machine and relay totals.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use tokio::sync::watch;

use crate::byte_queue::{self, ByteReceiver, ByteSender, Closed, Permit};

/// Bookkeeping bytes charged per queued message on top of its payload.
pub(crate) const ITEM_OVERHEAD: usize = 128;

/// Outbound item for a client socket.
#[derive(Debug)]
pub enum StreamEvent {
    /// One Noise message.
    Data(Vec<u8>),
    /// Close the client socket.
    Close(u16, String),
}

/// Bytes added to a machine's and the relay's totals until dropped.
struct Charge {
    bytes: usize,
    machine: Arc<AtomicUsize>,
    relay: Arc<AtomicUsize>,
}

impl Drop for Charge {
    fn drop(&mut self) {
        self.machine.fetch_sub(self.bytes, Ordering::AcqRel);
        self.relay.fetch_sub(self.bytes, Ordering::AcqRel);
    }
}

struct Item {
    event: StreamEvent,
    _charge: Option<Charge>,
}

type Forced = Option<(u16, String)>;

/// Producer side, held by the hub.
pub(crate) struct StreamSender {
    queue: ByteSender<Item>,
    forced: Arc<watch::Sender<Forced>>,
    progress: Arc<Mutex<Instant>>,
}

/// Consumer side, held by the client socket's writer.
pub struct StreamReceiver {
    queue: ByteReceiver<Item>,
    forced: watch::Receiver<Forced>,
    progress: Arc<Mutex<Instant>>,
}

/// One event taken from the queue; its bytes stay counted until dropped.
pub struct Delivery {
    /// What to write.
    pub event: StreamEvent,
    _held: (Option<Charge>, Permit),
}

pub(crate) fn channel(limit: usize) -> (StreamSender, StreamReceiver) {
    let (tx, rx) = byte_queue::channel(limit, 0);
    let (forced_tx, forced_rx) = watch::channel(None);
    let progress = Arc::new(Mutex::new(Instant::now()));
    let sender = StreamSender {
        queue: tx,
        forced: Arc::new(forced_tx),
        progress: Arc::clone(&progress),
    };
    let receiver = StreamReceiver {
        queue: rx,
        forced: forced_rx,
        progress,
    };
    (sender, receiver)
}

fn touch(progress: &Mutex<Instant>) {
    *progress.lock().unwrap_or_else(PoisonError::into_inner) = Instant::now();
}

impl StreamSender {
    /// Queue one message without waiting; `Err` when the stream is over its
    /// limit (the caller then closes it).
    pub(crate) fn data(
        &self,
        bytes: Vec<u8>,
        machine: &Arc<AtomicUsize>,
        relay: &Arc<AtomicUsize>,
    ) -> Result<(), Closed> {
        let cost = bytes.len() + ITEM_OVERHEAD;
        machine.fetch_add(cost, Ordering::AcqRel);
        relay.fetch_add(cost, Ordering::AcqRel);
        let charge = Charge {
            bytes: cost,
            machine: Arc::clone(machine),
            relay: Arc::clone(relay),
        };
        if self.queue.queued_bytes() == 0 {
            touch(&self.progress);
        }
        let item = Item {
            event: StreamEvent::Data(bytes),
            _charge: Some(charge),
        };
        self.queue.try_send(item, cost)
    }

    /// Close after everything already queued has been written.
    pub(crate) fn finish(&self, code: u16, reason: &str) {
        self.queue.finish(Item {
            event: StreamEvent::Close(code, reason.to_string()),
            _charge: None,
        });
    }

    /// Close now: discard what is queued and interrupt a stuck write.
    pub(crate) fn abort(&self, code: u16, reason: &str) {
        self.forced.send_replace(Some((code, reason.to_string())));
        self.queue.abort(None);
    }

    pub(crate) fn queued_bytes(&self) -> usize {
        self.queue.queued_bytes()
    }

    /// How long queued data has been waiting without a completed write.
    pub(crate) fn waiting(&self) -> Duration {
        if self.queued_bytes() == 0 {
            return Duration::ZERO;
        }
        self.progress
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .elapsed()
    }
}

impl StreamReceiver {
    fn forced_close(&self) -> Option<Delivery> {
        let (code, reason) = self.forced.borrow().clone()?;
        Some(Delivery {
            event: StreamEvent::Close(code, reason),
            _held: (None, None),
        })
    }

    /// The next event; a forced close comes before anything else.
    pub async fn recv(&mut self) -> Option<Delivery> {
        if let Some(close) = self.forced_close() {
            return Some(close);
        }
        let next = self.queue.recv().await;
        if let Some(close) = self.forced_close() {
            return Some(close);
        }
        next.map(|(item, permit)| Delivery {
            event: item.event,
            _held: (item._charge, permit),
        })
    }

    /// The next event if one is already there.
    #[cfg(test)]
    pub(crate) fn try_recv(&mut self) -> Option<StreamEvent> {
        use futures_util::FutureExt;
        self.recv().now_or_never().flatten().map(|d| d.event)
    }

    /// Resolves with the close to send once the stream is aborted.
    pub(crate) fn aborted(&self) -> impl Future<Output = (u16, String)> + Send + use<> {
        let mut forced = self.forced.clone();
        async move {
            let close = forced
                .wait_for(Option::is_some)
                .await
                .ok()
                .and_then(|close| close.clone());
            match close {
                Some(close) => close,
                // Every sender is gone without aborting: never resolves.
                None => std::future::pending().await,
            }
        }
    }

    /// Note that a write completed.
    pub(crate) fn progress(&self) -> Arc<Mutex<Instant>> {
        Arc::clone(&self.progress)
    }
}

pub(crate) fn mark_progress(progress: &Mutex<Instant>) {
    touch(progress);
}
