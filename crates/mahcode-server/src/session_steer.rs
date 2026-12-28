//! Shared "inject a user message into the running turn" path used by the
//! websocket `Steer` command and the MCP `send_message` tool.
//!
//! A steer is handed to the live runner through
//! [`crate::routes::AppState::active_steers`]. The runner asks for the
//! message to be persisted at its next safe step boundary; only then is it
//! inserted into the transcript and, once the runner acknowledges it, the
//! session's stop latch is cleared. A steer that reaches a turn which was
//! stopped (its cancellation token fired) is refused, so it can never clear
//! the latch of a stopped session or vanish into a run that is aborting.

use mahcode_agent::{CancellationToken, SteerInput, WaitingSteers};
use mahcode_core::event::SystemEvent;
use mahcode_core::{Message, MessageId, SessionId};
use tokio::sync::oneshot;

use crate::AppState;
use crate::db::MessageInsertResult;

/// Reason reported when a running turn received the steer but did not take it.
pub(crate) const REJECTED_BY_TURN: &str =
    "the active turn has finished accepting input or persistence failed";
/// Reason reported when no live turn could receive the steer.
pub(crate) const NO_ACTIVE_TURN: &str = "the active turn has finished accepting input";

/// Final result of a steer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum SteerOutcome {
    /// The message is durably in the transcript and the running turn saw it
    /// (or it was already persisted by an earlier delivery of the same id).
    Accepted,
    /// No live turn could receive it; nothing was persisted.
    NoActiveTurn,
    /// A live turn received it but refused it; nothing was persisted.
    Rejected(String),
}

/// First, synchronous half of a steer.
pub(crate) enum SteerStart {
    /// The runner holds the steer; await [`PendingSteer::finish`].
    Pending(Box<PendingSteer>),
    /// Settled without reaching a runner.
    Done(SteerOutcome),
}

/// A steer handed to a live runner, awaiting persistence and acknowledgement.
pub(crate) struct PendingSteer {
    state: AppState,
    session_id: SessionId,
    steer_id: MessageId,
    content: String,
    cancel: Option<CancellationToken>,
    persistence_rx: oneshot::Receiver<oneshot::Sender<bool>>,
    ack_rx: oneshot::Receiver<bool>,
}

/// The waiting-message list of a new turn: every change is announced.
pub(crate) fn waiting_for(state: &AppState, session_id: SessionId) -> WaitingSteers {
    let state = state.clone();
    WaitingSteers::with_listener(move |mut messages, taken| {
        messages.extend(crate::held_messages::entries(&state, session_id));
        crate::message_origin::annotate_waiting_messages(&state, &mut messages);
        let _ = state.event_bus.publish(SystemEvent::WaitingMessagesChanged { session_id, messages, taken });
    })
}

/// "Interrupt and send now": `false` when the message is no longer waiting.
pub(crate) fn force_steer(state: &AppState, session_id: SessionId, steer_id: MessageId) -> bool {
    let waiting = state
        .active_steers
        .read()
        .expect("steer map lock poisoned")
        .get(&session_id)
        .map(|active| active.waiting.clone());
    waiting.is_some_and(|waiting| waiting.force(steer_id))
}

/// Hand `content` to the session's running turn, if there is a live one.
///
/// Runs inline so callers that must order the steer against later commands
/// on the same connection (the websocket) can do so, then await
/// [`PendingSteer::finish`] elsewhere. `interrupt` asks an engine that
/// supports it to stop its current step so the message is answered now
/// (a person typing), instead of at the next tool boundary (agent messages).
pub(crate) fn begin_steer(
    state: &AppState,
    session_id: SessionId,
    steer_id: MessageId,
    content: String,
    interrupt: bool,
) -> SteerStart {
    // A turn answering another bot takes nothing in, and a limited message
    // joins no turn: both wait for a turn of their own.
    let apart = !matches!(state.db.turn_limit(&session_id), Ok(None))
        || !matches!(state.db.message_limit(steer_id), Ok(None));
    if apart {
        return SteerStart::Done(settle_unsent(state, session_id, steer_id));
    }
    let active = state
        .active_steers
        .read()
        .expect("steer map lock poisoned")
        .get(&session_id)
        .map(|active| {
            (
                active.sender.clone(),
                active.skills.selected_context(&content),
                (active.waiting.clone(), active.forceable),
            )
        });
    let cancel = state
        .active_cancellations
        .read()
        .expect("cancellation map lock poisoned")
        .get(&session_id)
        .cloned();
    let stopped = cancel.as_ref().is_some_and(CancellationToken::is_cancelled);
    let (persistence_tx, persistence_rx) = oneshot::channel();
    let (ack_tx, ack_rx) = oneshot::channel();
    let sent = match active {
        Some((sender, skill_context, (waiting, forceable))) if !stopped => {
            // Listed before the hand-off, so the turn cannot take it first.
            waiting.add(steer_id, &content, forceable);
            let sent = sender
                .send(SteerInput {
                    id: steer_id,
                    content: content.clone(),
                    skill_context,
                    persistence_request: persistence_tx,
                    acknowledgment: ack_tx,
                    interrupt,
                })
                .is_ok();
            if !sent {
                waiting.remove(&[steer_id], false);
            }
            sent
        }
        _ => false,
    };
    if !sent {
        return SteerStart::Done(settle_unsent(state, session_id, steer_id));
    }
    // An agent's or the daemon's message is reported as sent already, so it
    // must survive a restart. A person's client keeps and resends its own.
    if !interrupt {
        crate::held_messages::back_up(state, session_id, &[(content.clone(), Some(steer_id))]);
    }
    SteerStart::Pending(Box::new(PendingSteer {
        state: state.clone(),
        session_id,
        steer_id,
        content,
        cancel,
        persistence_rx,
        ack_rx,
    }))
}

/// No runner took the steer: it is still accepted when an earlier delivery
/// of the same id already reached the transcript (client replay).
fn settle_unsent(state: &AppState, session_id: SessionId, steer_id: MessageId) -> SteerOutcome {
    let already_persisted = state
        .db
        .list_messages(&session_id)
        .is_ok_and(|messages| messages.iter().any(|message| message.id == steer_id));
    if already_persisted {
        SteerOutcome::Accepted
    } else {
        SteerOutcome::NoActiveTurn
    }
}

impl PendingSteer {
    /// Persist the steer when the runner asks for it, clear the stop latch
    /// and wait for the runner's acknowledgement.
    pub(crate) async fn finish(self: Box<Self>) -> SteerOutcome {
        let Self {
            state,
            session_id,
            steer_id,
            content,
            cancel,
            persistence_rx,
            ack_rx,
        } = *self;
        let persisted = match persistence_rx.await {
            Ok(persisted_tx) => {
                // A stop that landed after the hand-off must win: refusing
                // here keeps the message out of history and the latch set.
                let stopped = cancel.as_ref().is_some_and(CancellationToken::is_cancelled);
                let persisted = !stopped && insert_steer(&state, session_id, steer_id, content);
                let _ = persisted_tx.send(persisted);
                persisted
            }
            Err(_) => false,
        };
        if persisted {
            let _ = state.db.clear_stop_latch(&session_id);
            let _ = state.db.drop_queued_copy(session_id, steer_id);
        }
        // Persistence happens before runner consumption. Await its
        // post-record acknowledgement before reporting; never reject a
        // durable steer that may already be in history.
        let _ = ack_rx.await;
        if persisted {
            SteerOutcome::Accepted
        } else {
            SteerOutcome::Rejected(REJECTED_BY_TURN.to_string())
        }
    }
}

fn insert_steer(
    state: &AppState,
    session_id: SessionId,
    steer_id: MessageId,
    content: String,
) -> bool {
    let mut message = Message::user(session_id, content);
    message.id = steer_id;
    matches!(
        state.db.insert_message_once(&message),
        Ok(MessageInsertResult::Inserted | MessageInsertResult::AlreadyPresent)
    )
}

#[cfg(test)]
#[path = "session_steer_tests.rs"]
mod tests;
