//! The bounded queue between a WebSocket connection and its socket writer.
//!
//! A client that stops reading (half-dead socket, suspended phone) blocks the
//! writer, so whatever is produced for it piles up here. [`WsOutbox`] limits
//! those bytes. Going over the limit raises a latched overflow signal and the
//! connection is closed: dropping single messages would leave the client with
//! gaps it cannot see, while after a close it reconnects and re-reads history.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use axum::extract::ws::Message;
use futures_util::{Sink, SinkExt};
use tokio::sync::{mpsc, watch};
use tracing::warn;

/// Most payload bytes one client may have queued, the message being written
/// included. Far above what a reading client accumulates in a burst of stream
/// deltas and tool results, small enough that stalled clients stay cheap.
pub(crate) const MAX_QUEUED_BYTES: usize = 8 * 1024 * 1024;

#[derive(Debug)]
struct Shared {
    limit: usize,
    queued: Mutex<Queued>,
    overflowed: watch::Sender<bool>,
}

#[derive(Debug, Default)]
struct Queued {
    bytes: usize,
    messages: usize,
}

impl Shared {
    fn queued(&self) -> MutexGuard<'_, Queued> {
        self.queued.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// The connection no longer takes messages: it overflowed or its writer ended.
#[derive(Debug, PartialEq, Eq)]
pub struct OutboxClosed;

/// Cloneable, non-blocking sender of serialized server messages.
#[derive(Clone)]
pub struct WsOutbox {
    tx: mpsc::UnboundedSender<String>,
    shared: Arc<Shared>,
    filter: Option<Filter>,
}

/// What every message passes on its way out; `None` drops it.
type Filter = Arc<dyn Fn(String) -> Option<String> + Send + Sync>;

impl std::fmt::Debug for WsOutbox {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("WsOutbox").field("shared", &self.shared).finish_non_exhaustive()
    }
}

/// The receiving end, owned by the connection's writer.
#[derive(Debug)]
pub(crate) struct OutboxReceiver {
    rx: mpsc::UnboundedReceiver<String>,
    shared: Arc<Shared>,
}

/// A queue holding at most `limit` payload bytes.
pub(crate) fn channel(limit: usize) -> (WsOutbox, OutboxReceiver) {
    let (tx, rx) = mpsc::unbounded_channel();
    let shared = Arc::new(Shared {
        limit,
        queued: Mutex::default(),
        overflowed: watch::Sender::new(false),
    });
    let outbox = WsOutbox {
        tx,
        shared: Arc::clone(&shared),
        filter: None,
    };
    (outbox, OutboxReceiver { rx, shared })
}

impl WsOutbox {
    /// Queue `payload`. A message larger than the whole limit is still taken
    /// when nothing else is queued, so it can never be undeliverable.
    pub(crate) fn send(&self, payload: String) -> Result<(), OutboxClosed> {
        if *self.shared.overflowed.borrow() {
            return Err(OutboxClosed);
        }
        let payload = match &self.filter {
            Some(filter) => match filter(payload) {
                Some(payload) => payload,
                None => return Ok(()),
            },
            None => payload,
        };
        let mut queued = self.shared.queued();
        let total = queued.bytes.saturating_add(payload.len());
        if queued.bytes > 0 && total > self.shared.limit {
            self.overflow(&queued);
            return Err(OutboxClosed);
        }
        queued.bytes = total;
        queued.messages += 1;
        drop(queued);
        self.tx.send(payload).map_err(|_| OutboxClosed)
    }

    /// Pass everything sent from here on through `filter`.
    pub(crate) fn filtered(
        mut self,
        filter: impl Fn(String) -> Option<String> + Send + Sync + 'static,
    ) -> Self {
        self.filter = Some(Arc::new(filter));
        self
    }

    fn overflow(&self, queued: &Queued) {
        let first = self
            .shared
            .overflowed
            .send_if_modified(|overflowed| !std::mem::replace(overflowed, true));
        if first {
            warn!(
                queued_bytes = queued.bytes,
                queued_messages = queued.messages,
                "websocket client is not reading; closing the connection"
            );
        }
    }

    /// Resolves once the limit has been exceeded, also if that already happened.
    pub(crate) fn overflowed(&self) -> impl Future<Output = ()> + use<> {
        let mut signal = self.shared.overflowed.subscribe();
        let shared = Arc::clone(&self.shared);
        async move {
            // `shared` keeps the signal's sender alive, so this cannot fail.
            let _ = signal.wait_for(|overflowed| *overflowed).await;
            drop(shared);
        }
    }

    #[cfg(test)]
    pub(crate) fn queued_bytes(&self) -> usize {
        self.shared.queued().bytes
    }
}

impl OutboxReceiver {
    /// The next payload. It stays counted until [`Self::written`].
    pub(crate) async fn recv(&mut self) -> Option<String> {
        self.rx.recv().await
    }

    /// The next payload if one is already queued.
    #[cfg(test)]
    pub(crate) fn try_recv(&mut self) -> Result<String, mpsc::error::TryRecvError> {
        self.rx.try_recv()
    }

    /// A payload of `length` bytes left the queue for the socket.
    pub(crate) fn written(&self, length: usize) {
        let mut queued = self.shared.queued();
        queued.bytes -= length;
        queued.messages -= 1;
    }

    /// Write queued payloads to `sink` until it fails or every sender is gone.
    /// Dropping this future frees everything still queued.
    pub(crate) async fn write_to<S>(mut self, mut sink: S)
    where
        S: Sink<Message> + Unpin,
    {
        while let Some(payload) = self.recv().await {
            let length = payload.len();
            if sink.send(Message::Text(payload.into())).await.is_err() {
                return;
            }
            self.written(length);
        }
    }
}

#[cfg(test)]
#[path = "ws_outbox_tests.rs"]
mod tests;
