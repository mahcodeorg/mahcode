//! A Project Bot never blocks on another session: it is woken instead (see
//! `session_wake`). Every other caller (scripts, other clients, ordinary
//! sessions, subagents) waits as before, since nothing wakes them.

use std::str::FromStr;

use mahcode_core::SessionId;
use serde_json::{Map, Value, json};

use crate::mcp::{ERR_INTERNAL_ERROR, MethodError, require_str};
use crate::routes::AppState;

pub(crate) const WOKEN_NOTE: &str =
    "You get a message here when it finishes or needs input. End your turn; don't wait or poll.";
const CREATED_NOTE: &str = "You get a message here when it finishes or needs input.";
const MUTUAL_NOTE: &str = "That session is waiting on you, so you get no message about it. Don't wait: finish your turn so it gets your result.";
const SELF_NOTE: &str = "That is your own session; there is nothing to wait for.";

/// `caller` when it is a Project Bot.
pub(crate) fn bot_caller(state: &AppState, caller: Option<SessionId>) -> Option<SessionId> {
    caller.filter(|id| matches!(state.db.get_bot_by_session_id(id), Ok(Some(_))))
}

fn internal(error: impl std::fmt::Display) -> MethodError {
    (ERR_INTERNAL_ERROR, error.to_string(), None)
}

/// Whether `session_wake` wakes `bot` for `target` without any watch.
fn owns(state: &AppState, bot: SessionId, target: SessionId) -> bool {
    let owned = matches!(state.db.get_session(&target), Ok(Some(s)) if s.owner_session_id == Some(bot));
    // Bots are never woken as someone's worker (no bot-to-bot bounce).
    owned && bot_caller(state, Some(target)).is_none()
}

/// Make sure `bot` will hear about `target`. Returns the note to show and
/// whether a wake is coming.
pub(crate) fn arrange_wake(
    state: &AppState,
    bot: SessionId,
    target: SessionId,
) -> Result<(&'static str, bool), MethodError> {
    if bot == target {
        return Ok((SELF_NOTE, false));
    }
    if owns(state, bot, target) {
        return Ok((WOKEN_NOTE, true));
    }
    // Two bots watching each other would wake each other for ever.
    if bot_caller(state, Some(target)).is_some()
        && state.db.is_watching(target, bot).map_err(internal)?
    {
        return Ok((MUTUAL_NOTE, false));
    }
    state.db.watch_session(bot, target).map_err(internal)?;
    Ok((WOKEN_NOTE, true))
}

/// The answer to a bot that asked to wait: returns at once.
fn hand_off(state: &AppState, bot: SessionId, target: SessionId) -> Result<Value, MethodError> {
    let snapshot = || crate::routes_session_api::status_snapshot(state, target).map_err(internal);
    let mut report = snapshot()?;
    let mut note = None;
    if report.processing && report.question.is_none() {
        let (text, woken) = arrange_wake(state, bot, target)?;
        note = Some(text);
        // It may have finished while the watch was being registered.
        if woken {
            report = snapshot()?;
        }
    }
    let running = report.processing && report.question.is_none();
    if !running {
        // The bot has the result now.
        state.db.take_bot_wake(bot, target).map_err(internal)?;
        note = None;
    }
    let mut out = json!({
        "session_id": target,
        "status": report.status,
        "processing": report.processing,
        "timed_out": false,
        "latest_result": if running { None } else { report.result },
        "error": report.error,
        "question": report.question,
        "agents": report.agents,
    });
    if let Some(note) = note {
        out["note"] = note.into();
    }
    Ok(out)
}

fn target_of(arguments: &Map<String, Value>) -> Option<SessionId> {
    let raw = require_str(arguments, "session_id").ok()?;
    SessionId::from_str(raw).ok()
}

/// `wait_for_session` / `wait_idle`.
pub(crate) async fn handle_wait(
    state: &AppState,
    arguments: &Map<String, Value>,
    caller: Option<SessionId>,
) -> Result<Value, MethodError> {
    match (bot_caller(state, caller), target_of(arguments)) {
        (Some(bot), Some(target)) => hand_off(state, bot, target),
        // Bad arguments get the usual errors.
        _ => crate::mcp_tools::handle_wait_for_session(state, arguments).await,
    }
}

/// `get_session_status`: the usual one-off read, plus the note for a bot that
/// will be woken anyway.
pub(crate) fn handle_status(
    state: &AppState,
    arguments: &Map<String, Value>,
    caller: Option<SessionId>,
) -> Result<Value, MethodError> {
    let mut out = crate::mcp_tools::handle_get_session_status(state, arguments)?;
    if let (Some(bot), Some(target)) = (bot_caller(state, caller), target_of(arguments))
        && bot != target
        && crate::routes_session_api::status_snapshot(state, target)
            .is_ok_and(|report| report.processing && report.question.is_none())
        && (owns(state, bot, target) || state.db.is_watching(bot, target).map_err(internal)?)
        && let Some(object) = out.as_object_mut()
    {
        object.insert("note".into(), WOKEN_NOTE.into());
    }
    Ok(out)
}

/// Run on every session `create_session` made. A bot's session without
/// `parent_session_id` still belongs to it, so that it is woken (only the owner
/// is set; `hidden` and TTL keep their defaults). A bot's own session carries a
/// note saying so.
pub(crate) fn adopt(
    state: &AppState,
    caller: Option<SessionId>,
    arguments: &Map<String, Value>,
    created: &mut Value,
) -> Result<(), MethodError> {
    let id = |value: Option<&Value>| {
        value
            .and_then(Value::as_str)
            .and_then(|raw| SessionId::from_str(raw.trim()).ok())
    };
    let Some(new_id) = id(created.get("id")) else {
        return Ok(());
    };
    let explicit = arguments.get("parent_session_id").is_some_and(|v| !v.is_null());
    let owner = match bot_caller(state, caller) {
        Some(bot) if !explicit => {
            state.db.set_session_owner(&new_id, Some(&bot)).map_err(internal)?;
            created["owner_session_id"] = json!(bot);
            Some(bot)
        }
        _ => bot_caller(state, id(created.get("owner_session_id"))),
    };
    // An unnamed caller passing a bot as parent is that bot on a CLI that
    // does not say who calls.
    if owner.is_some() && caller.is_none_or(|caller| Some(caller) == owner) {
        created["note"] = CREATED_NOTE.into();
    }
    Ok(())
}

#[cfg(test)]
#[path = "bot_wait_tests.rs"]
mod tests;
