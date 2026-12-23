//! Queued user turns that a stop can discard.
//!
//! Every user turn takes a [`QueuedTurn`] ticket *before* it waits on the
//! session's turn lock. [`crate::session_stop::stop_session`] bumps the
//! session's turn epoch, so a ticket taken before the stop is stale once its
//! turn finally acquires the lock: the turn is dropped instead of starting a
//! new run (and clearing the stop latch).

use std::sync::Arc;

use mahcode_core::{MessageId, SessionId, SystemEvent};
use tokio::sync::mpsc::UnboundedSender;
use tracing::info;

use crate::{AppState, Database};

/// A turn's place in a session queue, valid until the next stop.
pub(crate) struct QueuedTurn {
    db: Arc<Database>,
    session_id: SessionId,
    epoch: u64,
}

impl QueuedTurn {
    /// Record the current epoch. Call before awaiting the turn lock (and,
    /// for spawned turns, before spawning) so a later stop discards it.
    pub(crate) fn enter(db: &Arc<Database>, session_id: SessionId) -> Self {
        // A message behind a compaction: someone is waiting for it now.
        crate::bot_compactor::hurry(&session_id);
        let epoch = db.enter_turn_queue(session_id);
        Self {
            db: Arc::clone(db),
            session_id,
            epoch,
        }
    }

    /// Whether no stop happened since this ticket was taken.
    pub(crate) fn is_current(&self) -> bool {
        self.db.turn_epoch(self.session_id) == self.epoch
    }
}

impl Drop for QueuedTurn {
    fn drop(&mut self) {
        self.db.leave_turn_queue(self.session_id);
    }
}

/// Wait for the session turn lock, then run the turn unless a stop
/// invalidated `ticket` while it waited.
pub(crate) async fn dispatch_turn_queued(
    state: AppState,
    session_id: SessionId,
    messages: Vec<(String, Option<MessageId>)>,
    model: Option<String>,
    ack_tx: Option<UnboundedSender<String>>,
    batch_id: Option<MessageId>,
    ticket: QueuedTurn,
) {
    let lock = state.db.turn_lock(session_id);
    let _guard = lock.lock().await;
    let current = ticket.is_current();
    drop(ticket);
    if !current {
        discard_queued_turn(&state, session_id, &messages, ack_tx.as_ref(), batch_id);
        return;
    }
    crate::dispatch::dispatch_turn_locked(state, session_id, messages, model, ack_tx, batch_id)
        .await;
}

/// Drop a turn that was queued before a stop. The messages are not persisted
/// (a later turn must not act on them), but the client outbox is released and
/// the user is told so nothing vanishes silently.
fn discard_queued_turn(
    state: &AppState,
    session_id: SessionId,
    messages: &[(String, Option<MessageId>)],
    ack_tx: Option<&UnboundedSender<String>>,
    batch_id: Option<MessageId>,
) {
    info!(
        %session_id,
        message_count = messages.len(),
        "discarding queued turn: session was stopped while it waited"
    );
    if let Some(ack_tx) = ack_tx {
        match batch_id {
            Some(batch_id) => crate::ws::send_messages_accepted(ack_tx, batch_id),
            None => {
                for message_id in messages.iter().filter_map(|(_, id)| *id) {
                    crate::ws::send_message_accepted(ack_tx, message_id);
                }
            }
        }
    }
    if messages.is_empty() {
        return;
    }
    let _ = state.event_bus.publish(SystemEvent::ErrorOccurred {
        session_id: Some(session_id),
        message: format!(
            "Discarded {} queued message(s): the session was stopped before they ran.",
            messages.len()
        ),
    });
}
