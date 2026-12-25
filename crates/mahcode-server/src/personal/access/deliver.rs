//! Tell a bot the owner's answer: a message in its chat that starts a new
//! turn, once the chat is free. Never steered into a running turn.

use std::collections::HashSet;
use std::sync::{Arc, LazyLock, Mutex, PoisonError};
use std::time::Duration;

use chrono::Utc;
use tokio::task::JoinHandle;

use crate::AppState;
use crate::telegram::TelegramHandle;

use super::store::{Request, Status};
use super::{announce, requests};

const TICK: Duration = Duration::from_millis(500);
/// Turns that would not start before the notice is given up.
const ATTEMPTS: i64 = 3;

/// Requests being delivered, per daemon.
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

/// Expire old requests and start delivering the oldest answer of every bot.
pub(crate) fn pass(state: &AppState) -> Vec<JoinHandle<()>> {
    expire(state);
    let due = state.db.due_access_notices().unwrap_or_else(|error| {
        tracing::warn!(%error, "access notices: lookup failed");
        Vec::new()
    });
    let daemon = Arc::as_ptr(&state.db) as usize;
    let mut started = Vec::new();
    for request in due {
        let key = (daemon, request.bot_id.clone());
        if !busy().insert(key.clone()) {
            continue;
        }
        let state = state.clone();
        started.push(tokio::spawn(async move {
            deliver(&state, &request).await;
            busy().remove(&key);
        }));
    }
    started
}

fn expire(state: &AppState) {
    let now = Utc::now().timestamp();
    let old: Vec<Request> = state
        .db
        .pending_access_requests()
        .unwrap_or_default()
        .into_iter()
        .filter(|r| r.created_at <= now - requests::EXPIRES_SECS)
        .collect();
    if old.is_empty() {
        return;
    }
    if let Err(error) = requests::expire(&state.db.lock(), now) {
        tracing::warn!(%error, "could not expire access requests");
    }
    for request in old {
        if let Ok(Some(bot)) = state.db.get_bot(&request.bot_id) {
            announce(state, &bot);
        }
    }
}

/// What the bot reads.
pub(crate) fn notice(request: &Request) -> String {
    let path = &request.path;
    let what = match request.status {
        Status::Allowed if request.write => format!(
            "The owner allowed you to read and change the folder {path}. It stays until they remove it. Continue what you were doing."
        ),
        Status::Allowed => format!(
            "The owner allowed you to read the folder {path}. It stays until they remove it. Continue what you were doing."
        ),
        Status::ReadOnly => format!(
            "The owner allowed you to read the folder {path}, but not to change anything in it. Continue with that."
        ),
        Status::Denied => format!(
            "The owner said no to access to the folder {path}. Don't ask for it again now; continue without it, or say what you can't do."
        ),
        _ => format!(
            "The folder {path} changed or can't be shared, so no access was given. Continue without it."
        ),
    };
    format!("[mahcode: {what}]")
}

async fn deliver(state: &AppState, request: &Request) {
    let close = || {
        if let Err(error) = state.db.close_access_notice(&request.id) {
            tracing::warn!(%error, "access notices: could not close one");
        }
    };
    let (Some(session), Some(id)) = (
        state.db.access_bot_session(&request.bot_id),
        request.notice_id,
    ) else {
        close();
        return;
    };
    let lock = state.db.turn_lock(session);
    let _guard = lock.lock().await;
    // Delivered before a restart: never twice.
    if state.db.message_exists(id).unwrap_or(false) {
        close();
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
    if let Some(chat_id) = request.follow_chat {
        TelegramHandle::follow_access(state, &request.bot_id, chat_id, id);
    }
    crate::dispatch::dispatch_turn_locked(
        state.clone(),
        session,
        vec![(notice(request), Some(id))],
        None,
        None,
        None,
    )
    .await;
    if state.db.message_exists(id).unwrap_or(false)
        || state
            .db
            .retry_access_notice(&request.id)
            .is_ok_and(|tries| tries >= ATTEMPTS)
    {
        close();
    }
}
