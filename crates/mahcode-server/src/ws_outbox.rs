//! The bounded queue between a WebSocket connection and its socket writer.
//!
//! A client that stops reading (half-dead socket, suspended phone) blocks the
//! writer, so whatever is produced for it piles up here. [`WsOutbox`] limits
//! those bytes. Going over the limit raises a latched overflow signal and the
//! connection is closed: dropping single messages would leave the client with
//! gaps it cannot see, while after a close it reconnects and re-reads history.

use std::collections::VecDeque;
use std::sync::Arc;

use axum::extract::ws::Message;
use futures_util::{Sink, SinkExt};
use tracing::warn;

use crate::byte_queue::{self, ByteReceiver, ByteSender, Permit};

/// Most payload bytes one client may have queued, the message being written
/// included. Far above what a reading client accumulates in a burst of stream
/// deltas and tool results, small enough that stalled clients stay cheap.
pub(crate) const MAX_QUEUED_BYTES: usize = 8 * 1024 * 1024;

/// The connection no longer takes messages: it overflowed or its writer ended.
#[derive(Debug, PartialEq, Eq)]
pub struct OutboxClosed;

/// Cloneable, non-blocking sender of serialized server messages.
#[derive(Clone)]
pub struct WsOutbox {
    queue: ByteSender<String>,
    filter: Option<Filter>,
}

/// What every message passes on its way out; `None` drops it.
type Filter = Arc<dyn Fn(String) -> Option<String> + Send + Sync>;

impl std::fmt::Debug for WsOutbox {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("WsOutbox")
            .field("queued_bytes", &self.queue.queued_bytes())
            .finish_non_exhaustive()
    }
}

/// The receiving end, owned by the connection's writer.
pub(crate) struct OutboxReceiver {
    queue: ByteReceiver<String>,
    in_flight: VecDeque<Permit>,
}

/// A queue holding at most `limit` payload bytes.
pub(crate) fn channel(limit: usize) -> (WsOutbox, OutboxReceiver) {
    let (tx, rx) = byte_queue::channel(limit, 0);
    let outbox = WsOutbox {
        queue: tx,
        filter: None,
    };
    let receiver = OutboxReceiver {
        queue: rx,
        in_flight: VecDeque::new(),
    };
    (outbox, receiver)
}

impl WsOutbox {
    /// Queue `payload`. A message larger than the whole limit is still taken
    /// when nothing else is queued, so it can never be undeliverable.
    pub(crate) fn send(&self, payload: String) -> Result<(), OutboxClosed> {
        if self.queue.is_closed() {
            return Err(OutboxClosed);
        }
        let payload = match &self.filter {
            Some(filter) => match filter(payload) {
                Some(payload) => payload,
                None => return Ok(()),
            },
            None => payload,
        };
        let length = payload.len();
        let overflowed_before = self.queue.has_overflowed();
        self.queue.try_send(payload, length).map_err(|_| {
            if !overflowed_before && self.queue.has_overflowed() {
                warn!(
                    queued_bytes = self.queue.queued_bytes(),
                    queued_messages = self.queue.queued_items(),
                    "websocket client is not reading; closing the connection"
                );
            }
            OutboxClosed
        })
    }

    /// Pass everything sent from here on through `filter`.
    pub(crate) fn filtered(
        mut self,
        filter: impl Fn(String) -> Option<String> + Send + Sync + 'static,
    ) -> Self {
        self.filter = Some(Arc::new(filter));
        self
    }

    /// Resolves once the limit has been exceeded, also if that already happened.
    pub(crate) fn overflowed(&self) -> impl Future<Output = ()> + use<> {
        self.queue.overflowed()
    }

    #[cfg(test)]
    pub(crate) fn queued_bytes(&self) -> usize {
        self.queue.queued_bytes()
    }
}

impl OutboxReceiver {
    /// The next payload. It stays counted until [`Self::written`].
    pub(crate) async fn recv(&mut self) -> Option<String> {
        let (payload, permit) = self.queue.recv().await?;
        self.in_flight.push_back(permit);
        Some(payload)
    }

    /// The next payload if one is already queued.
    #[cfg(test)]
    pub(crate) fn try_recv(&mut self) -> Result<String, tokio::sync::mpsc::error::TryRecvError> {
        let empty = tokio::sync::mpsc::error::TryRecvError::Empty;
        let (payload, permit) = self.queue.try_recv().ok_or(empty)?;
        self.in_flight.push_back(permit);
        Ok(payload)
    }

    /// The oldest received payload reached the socket.
    pub(crate) fn written(&mut self) {
        self.in_flight.pop_front();
    }

    /// Write queued payloads to `sink` until it fails or every sender is gone.
    /// Dropping this future frees everything still queued.
    pub(crate) async fn write_to<S>(mut self, mut sink: S)
    where
        S: Sink<Message> + Unpin,
    {
        while let Some(payload) = self.recv().await {
            if sink.send(Message::Text(payload.into())).await.is_err() {
                return;
            }
            self.written();
        }
    }
}

#[cfg(test)]
#[path = "ws_outbox_tests.rs"]
mod tests;
