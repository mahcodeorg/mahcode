//! Turning private chat on and off, and telling the paired person.
//!
//! Hiding takes effect at once; its message is retried until Telegram takes it.
//! Revealing is the other way round: everybody who was told the chat is private
//! is told first, paired or not by now, and only then is it revealed. All of it
//! is in the database, so a restart continues where it was.

use std::collections::HashMap;
use std::sync::{Arc, LazyLock, Mutex, PoisonError};
use std::time::Instant;

use axum::Json;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use mahcode_core::SessionId;
use serde::Deserialize;

use crate::AppState;
use crate::db_bots::BotRecord;
use crate::personal::BotKind;
use crate::routes_bots::{build_bot_view, err_resp};
use crate::telegram::TelegramHandle;

use super::{Hidden, events};

pub(crate) const NOW_PRIVATE: &str =
    "This chat is now private. The owner can no longer see our messages in the app.";
pub(crate) const NOW_VISIBLE: &str =
    "The owner has made this chat visible. They can now read all messages, including earlier ones.";

/// One change of the setting at a time.
static SWITCHING: LazyLock<tokio::sync::Mutex<()>> = LazyLock::new(Default::default);
/// Keeps a late "now private" from arriving after "now visible".
static NOTICES: LazyLock<tokio::sync::Mutex<()>> = LazyLock::new(Default::default);

/// When a failed notice may be tried again, by daemon, bot and chat.
type Retries = HashMap<(usize, String, i64), (Instant, std::time::Duration)>;
static RETRIES: LazyLock<Mutex<Retries>> = LazyLock::new(Default::default);

fn telegram(state: &AppState) -> Option<TelegramHandle> {
    TelegramHandle::for_state(state).map(|handle| handle.personal())
}

/// Every session hidden with `bot`, its own chat first.
fn sessions_of(state: &AppState, bot: &BotRecord) -> Vec<SessionId> {
    let hidden = Hidden::from_app(&state.db);
    let others = state.db.list_sessions(None).unwrap_or_default();
    let others = others.into_iter().map(|session| session.id).filter(|id| {
        *id != bot.session_id && hidden.owner(*id).is_some_and(|owner| owner.bot_id == bot.id)
    });
    std::iter::once(bot.session_id).chain(others).collect()
}

async fn hide(state: &AppState, bot: &BotRecord) -> Result<(), crate::ServerError> {
    let _switching = SWITCHING.lock().await;
    if state.db.is_private_bot(&bot.id)? {
        return Ok(());
    }
    let store = |chat: Option<i64>| {
        if let Some(chat) = chat {
            state.db.add_told(&bot.id, chat, true)?;
        }
        state.db.set_bot_private(bot, true)
    };
    match telegram(state) {
        // Under Telegram's lock, so that nobody can pair in between.
        Some(handle) => handle.with_paired_chat(&bot.id, store)?,
        None => store(None)?,
    }
    for session in sessions_of(state, bot) {
        events::announce(state, session);
    }
    Ok(())
}

/// Somebody paired with `bot`: whether the greeting has to say it is private.
/// Called under Telegram's lock.
pub(crate) fn paired(db: &crate::db::Database, bot_id: &str, chat_id: i64) -> bool {
    let private = db.is_private_bot(bot_id).unwrap_or(true);
    if private && let Err(error) = db.add_told(bot_id, chat_id, false) {
        tracing::warn!(%error, "private chat: could not note who was told");
    }
    private
}

#[derive(Debug, thiserror::Error)]
pub(crate) enum RevealError {
    #[error("The chat stays private, because the person could not be told: {0}")]
    Notice(String),
    #[error(transparent)]
    Server(#[from] crate::ServerError),
}

/// Tell everybody who has to know, then show the chat again.
pub(crate) async fn reveal(state: &AppState, bot: &BotRecord) -> Result<(), RevealError> {
    let _switching = SWITCHING.lock().await;
    let _notices = NOTICES.lock().await;
    if !state.db.is_private_bot(&bot.id)? {
        return Ok(());
    }
    let handle = telegram(state);
    let sessions = sessions_of(state, bot);
    loop {
        for told in state.db.told(&bot.id)? {
            if told.visible_sent {
                continue;
            }
            let Some(handle) = &handle else {
                return Err(RevealError::Notice("Telegram is not available".into()));
            };
            handle
                .send_privacy_notice(told.chat_id, NOW_VISIBLE)
                .await
                .map_err(RevealError::Notice)?;
            state.db.visible_notice_sent(&bot.id, told.chat_id)?;
        }
        // Somebody may have paired while the messages were on their way.
        let finish = |chat: Option<i64>| -> Result<bool, crate::ServerError> {
            let told = state.db.told(&bot.id)?;
            if let Some(chat) = chat
                && !told.iter().any(|t| t.chat_id == chat)
            {
                state.db.add_told(&bot.id, chat, false)?;
                return Ok(false);
            }
            if told.iter().any(|t| !t.visible_sent) {
                return Ok(false);
            }
            state.db.finish_reveal(&bot.id)?;
            Ok(true)
        };
        let done = match &handle {
            Some(handle) => handle.with_paired_chat(&bot.id, finish)?,
            None => finish(None)?,
        };
        if done {
            break;
        }
    }
    for session in sessions {
        events::announce(state, session);
    }
    Ok(())
}

/// Finish a reveal a restart interrupted and deliver waiting notices. Run on
/// every tick of the personal Telegram bot.
pub(crate) async fn deliver_due(state: &AppState, handle: &TelegramHandle) {
    let Ok(_notices) = NOTICES.try_lock() else {
        return;
    };
    let daemon = Arc::as_ptr(&state.db) as usize;
    for bot in state.db.private_bots().unwrap_or_default() {
        let told = state.db.told(&bot.bot_id).unwrap_or_default();
        if !told.is_empty() && told.iter().all(|t| t.visible_sent) {
            let record = state.db.get_bot(&bot.bot_id).ok().flatten();
            let sessions = record.map(|record| sessions_of(state, &record));
            if state.db.finish_reveal(&bot.bot_id).is_ok() {
                for session in sessions.unwrap_or_default() {
                    events::announce(state, session);
                }
            }
            continue;
        }
        for waiting in told.iter().filter(|t| t.private_due && !t.visible_sent) {
            let key = (daemon, bot.bot_id.clone(), waiting.chat_id);
            let last = RETRIES.lock().unwrap_or_else(PoisonError::into_inner).get(&key).copied();
            if last.is_some_and(|(at, _)| Instant::now() < at) {
                continue;
            }
            let sent = handle
                .send_privacy_notice(waiting.chat_id, NOW_PRIVATE)
                .await;
            let mut retries = RETRIES.lock().unwrap_or_else(PoisonError::into_inner);
            match sent {
                Ok(()) => {
                    retries.remove(&key);
                    if let Err(error) = state.db.private_notice_sent(&bot.bot_id, waiting.chat_id) {
                        tracing::warn!(%error, "private chat: could not note a sent notice");
                    }
                    drop(retries);
                    // The settings page stops saying the person was not told.
                    if let Ok(Some(record)) = state.db.get_bot(&bot.bot_id) {
                        events::announce(state, record.session_id);
                    }
                }
                Err(_) => {
                    let (start, max) = handle.backoff();
                    let wait = last.map_or(start, |(_, wait)| (wait * 2).min(max));
                    retries.insert(key, (Instant::now() + wait, wait));
                }
            }
        }
    }
}

#[derive(Debug, Deserialize)]
pub(crate) struct PrivateRequest {
    private: bool,
    /// The bot's name, typed by the owner to reveal the chat.
    #[serde(default)]
    confirm_name: Option<String>,
}

/// `PUT /api/bots/{id}/private`, the only way to change the setting.
pub(crate) async fn put_private(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(request): Json<PrivateRequest>,
) -> Response {
    let internal = |error: crate::ServerError| {
        err_resp(StatusCode::INTERNAL_SERVER_ERROR, "internal_error", error.to_string())
    };
    let bot = match state.db.get_bot(&id) {
        Ok(Some(bot)) => bot,
        Ok(None) => return err_resp(StatusCode::NOT_FOUND, "bot_not_found", "bot not found"),
        Err(error) => return internal(error),
    };
    if bot.kind != BotKind::Personal {
        return err_resp(
            StatusCode::UNPROCESSABLE_ENTITY,
            "personal_only",
            "only personal bots have a private chat",
        );
    }
    if request.private {
        if let Err(error) = hide(&state, &bot).await {
            return internal(error);
        }
    } else {
        if request.confirm_name.as_deref().map(str::trim) != Some(bot.name.as_str()) {
            return err_resp(
                StatusCode::UNPROCESSABLE_ENTITY,
                "name_mismatch",
                "type the bot's name to make the chat visible",
            );
        }
        // Its own task: a client that stops waiting must not abandon it halfway.
        let (task_state, task_bot) = (state.clone(), bot.clone());
        let task = tokio::spawn(async move { reveal(&task_state, &task_bot).await });
        match task.await {
            Ok(Ok(())) => {}
            Ok(Err(error @ RevealError::Notice(_))) => {
                return err_resp(StatusCode::BAD_GATEWAY, "notice_failed", error.to_string());
            }
            Ok(Err(RevealError::Server(error))) => return internal(error),
            Err(error) => {
                return err_resp(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "internal_error",
                    error.to_string(),
                );
            }
        }
    }
    let stats = state.db.session_message_stats().unwrap_or_default();
    Json(build_bot_view(&state, bot, &stats)).into_response()
}
