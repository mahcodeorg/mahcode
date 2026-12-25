//! Put waiting bot messages into the other bot's chat: each as a turn of its
//! own, once the chat is free. Never steered into a running turn.

use std::collections::HashSet;
use std::sync::{Arc, LazyLock, Mutex, PoisonError};
use std::time::Duration;

use mahcode_core::{MessageId, SessionId, SessionStatus};
use tokio::task::JoinHandle;

use crate::AppState;
use crate::db_bots::BotRecord;
use crate::personal::{BotKind, turn_limit::TurnLimit};

use super::store::BotMessage;

const TICK: Duration = Duration::from_millis(500);
/// Turns that would not start before a message is given up.
const ATTEMPTS: i64 = 3;

/// Chats being delivered to, per daemon.
static BUSY: LazyLock<Mutex<HashSet<(usize, String)>>> = LazyLock::new(Mutex::default);

fn busy() -> std::sync::MutexGuard<'static, HashSet<(usize, String)>> {
    BUSY.lock().unwrap_or_else(PoisonError::into_inner)
}

pub(crate) fn spawn(state: AppState) -> JoinHandle<()> {
    tokio::spawn(async move {
        let mut tick = tokio::time::interval(TICK);
        loop {
            tick.tick().await;
            pass(&state);
        }
    })
}

/// Start delivering the oldest waiting message of every chat that has none
/// under way.
pub(crate) fn pass(state: &AppState) -> Vec<JoinHandle<()>> {
    let waiting = state.db.pending_bot_messages().unwrap_or_else(|error| {
        tracing::warn!(%error, "bot messages: lookup failed");
        Vec::new()
    });
    let daemon = Arc::as_ptr(&state.db) as usize;
    let mut started = Vec::new();
    for message in waiting {
        let key = (daemon, message.to_bot.clone());
        if !busy().insert(key.clone()) {
            continue;
        }
        let state = state.clone();
        started.push(tokio::spawn(async move {
            deliver(&state, &message).await;
            busy().remove(&key);
        }));
    }
    started
}

fn personal(state: &AppState, id: &str) -> Option<BotRecord> {
    state.db.get_bot(id).ok().flatten().filter(|bot| bot.kind == BotKind::Personal)
}

fn close(state: &AppState, id: MessageId, how: &str) {
    if let Err(error) = state.db.close_bot_message(id, how) {
        tracing::warn!(%error, "bot messages: could not close a message");
    }
}

/// Tell the sender of `message` that it did not get through.
fn fail(state: &AppState, message: &BotMessage, why: &str) {
    close(state, message.id, "failed");
    if message.notice || personal(state, &message.from_bot).is_none() {
        return;
    }
    let name = match personal(state, &message.to_bot) {
        Some(bot) => format!("\"{}\"", super::plain(&bot.name)),
        None => "the other bot".into(),
    };
    let notice = BotMessage {
        id: MessageId::new(),
        from_bot: message.to_bot.clone(),
        to_bot: message.from_bot.clone(),
        body: format!(
            "[mahcode: your message to {name} got no further: {why}. Tell your person with `tell_person`.]"
        ),
        notice: true,
    };
    // The same ceiling and one step further down the chain.
    let limit = state.db.message_limit(message.id).ok().flatten();
    let stored = limit
        .map_or(Ok(()), |limit| {
            let limit = TurnLimit { hops: limit.hops.saturating_add(1), ..limit };
            state.db.limit_message(notice.id, &limit)
        })
        .and_then(|()| state.db.add_bot_message(&notice));
    if let Err(error) = stored {
        tracing::warn!(%error, "bot messages: could not tell the sender");
    }
}

/// Why the chat's engine could not hold a turn to `limit`.
fn engine_gap(state: &AppState, bot: &BotRecord, limit: &TurnLimit) -> Option<&'static str> {
    let session = state.db.get_session(&bot.session_id).ok().flatten()?;
    let model = session.selected_model.as_deref();
    let engine = crate::dispatch_external::detect_external_engine(None, &session.agent, model)?;
    let own = bot.permissions.unwrap_or_default().effective();
    let turn = limit.apply(own);
    let open = crate::personal::engines::unenforced(model, &own);
    let weaker = crate::personal::engines::unenforced(model, &turn)
        .into_keys()
        .any(|switch| !open.contains_key(switch));
    let refused = turn.locked() && crate::personal::lock::engine_refusal(engine).is_some();
    (weaker || refused).then_some("their bot's model cannot be held to your switches")
}

fn faulted(state: &AppState, session: SessionId) -> bool {
    state
        .db
        .get_session(&session)
        .ok()
        .flatten()
        .is_some_and(|s| s.status == SessionStatus::Faulted)
}

const BROKE: &str = "their bot hit an error while handling it";

/// The message is in the transcript: its turn ran, or was cut short.
fn settle(state: &AppState, message: &BotMessage, session: SessionId) {
    if faulted(state, session) {
        fail(state, message, BROKE);
    } else {
        close(state, message.id, "delivered");
    }
}

async fn deliver(state: &AppState, message: &BotMessage) {
    let Some(to) = personal(state, &message.to_bot) else {
        fail(state, message, "that bot no longer exists");
        return;
    };
    let from = personal(state, &message.from_bot);
    if from.is_none() && !message.notice {
        close(state, message.id, "failed");
        return;
    }
    let session = to.session_id;
    let lock = state.db.turn_lock(session);
    let _guard = lock.lock().await;
    // Delivered before a restart: never twice.
    if state.db.message_exists(message.id).unwrap_or(false) {
        settle(state, message, session);
        return;
    }
    // Later: a stopped chat takes it after the person's next message.
    if !matches!(state.db.pending_question_call(&session), Ok(None))
        || state.db.has_stop_latch(&session).unwrap_or(true)
        || crate::held_messages::should_hold(state, session)
        || crate::combine_state::active_combine(&session).is_some()
    {
        return;
    }
    // A message without a limit must not run; a notice may have none only
    // when its message had none.
    let limit = match state.db.message_limit(message.id) {
        Ok(Some(limit)) => limit,
        _ => {
            close(state, message.id, "failed");
            return;
        }
    };
    if let Some(why) = engine_gap(state, &to, &limit) {
        fail(state, message, why);
        return;
    }
    let content = match &from {
        _ if message.notice => message.body.clone(),
        Some(from) => {
            let owner = state.db.bot_owner(&from.id).unwrap_or_default();
            super::labelled(from, &owner, limit.hops, &message.body)
        }
        None => return,
    };
    let origin = from.map_or(session, |bot| bot.session_id);
    crate::message_origin::register_pending_origin(message.id, origin);
    crate::dispatch::dispatch_turn_locked(
        state.clone(),
        session,
        vec![(content, Some(message.id))],
        None,
        None,
        None,
    )
    .await;
    if state.db.message_exists(message.id).unwrap_or(false) {
        settle(state, message, session);
    } else if state.db.retry_bot_message(message.id).is_ok_and(|tries| tries >= ATTEMPTS) {
        fail(state, message, "their bot could not start on it");
    }
}
