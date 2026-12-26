//! mahcode's tools while a bot is private.
//!
//! Project Bots, plain sessions and MCP clients outside mahcode keep seeing
//! everything. Only another personal bot, or a session it started, is kept
//! away: it may not name a private bot's things, and they are taken out of what
//! it gets back.

use std::path::Path;

use mahcode_core::{MessageId, SessionId};
use serde_json::{Map, Value, json};

use crate::AppState;
use crate::db_memories::MemoryRecord;

use super::{Hidden, PLACEHOLDER};

/// Arguments that are free text, not a reference to something.
const FREE_TEXT: [&str; 8] = [
    "content", "prompt", "query", "text", "message", "instructions", "description", "note",
];

/// Fields by which a result names what it is about.
const REFERENCES: [&str; 9] = [
    "id",
    "session_id",
    "bot_id",
    "project_id",
    "workspace_id",
    "parent_session_id",
    "owner_session_id",
    "target_bot_id",
    "parent_id",
];

fn bot_of(state: &AppState, caller: Option<SessionId>) -> Option<String> {
    crate::personal::policy_for(&state.db, caller?).map(|policy| policy.bot_id)
}

/// What is hidden from `caller`; `None` when nothing is.
fn hidden_from(state: &AppState, caller: Option<SessionId>) -> Option<Hidden<'_>> {
    let viewer = bot_of(state, caller)?;
    let hidden = Hidden::except(&state.db, Some(&viewer));
    (!hidden.is_empty()).then_some(hidden)
}

fn names(hidden: &Hidden, value: &str) -> bool {
    hidden.session_text(value)
        || hidden.bot(value)
        || hidden.project(value)
        || hidden.workspace(value)
        || hidden.memory(value)
        || hidden.automation(value)
}

/// Whether `raw` is a folder of a hidden bot, or inside one.
fn hidden_folder(hidden: &Hidden, raw: &str) -> bool {
    let asked = std::fs::canonicalize(raw).unwrap_or_else(|_| Path::new(raw).to_path_buf());
    hidden.private_bots().iter().any(|bot| {
        hidden
            .db()
            .get_project_by_id(&bot.project_id)
            .ok()
            .flatten()
            .is_some_and(|project| asked.starts_with(&project.path))
    })
}

fn refers(hidden: &Hidden, key: &str, value: &Value) -> bool {
    match value {
        Value::String(text) if !FREE_TEXT.contains(&key) => {
            names(hidden, text)
                || (key == "directory" && hidden_folder(hidden, text))
                || (matches!(key, "bot" | "bot_name" | "name")
                    && hidden.private_bots().iter().any(|bot| bot.name == *text))
        }
        Value::Array(items) => items.iter().any(|item| refers(hidden, key, item)),
        Value::Object(map) => map.iter().any(|(key, value)| refers(hidden, key, value)),
        _ => false,
    }
}

/// Refuse a call that names something of a hidden bot.
pub(crate) fn check(
    state: &AppState,
    caller: Option<SessionId>,
    arguments: &Map<String, Value>,
) -> Result<(), String> {
    let Some(hidden) = hidden_from(state, caller) else {
        return Ok(());
    };
    if arguments.iter().any(|(key, value)| refers(&hidden, key, value)) {
        return Err(format!("{PLACEHOLDER}."));
    }
    Ok(())
}

fn about_hidden(hidden: &Hidden, map: &Map<String, Value>) -> bool {
    let referenced = REFERENCES
        .iter()
        .filter_map(|key| map.get(*key)?.as_str())
        .any(|value| names(hidden, value));
    // A message a hidden session sent elsewhere.
    referenced
        || map.contains_key("role")
            && map
                .get("id")
                .and_then(Value::as_str)
                .and_then(|id| id.parse::<MessageId>().ok())
                .and_then(|id| hidden.db().get_message_origin(id).ok().flatten())
                .is_some_and(|origin| hidden.session(origin))
}

fn scrub_value(hidden: &Hidden, value: &mut Value) {
    match value {
        Value::Array(items) => {
            items.retain(|item| !item.as_object().is_some_and(|map| about_hidden(hidden, map)));
            items.iter_mut().for_each(|item| scrub_value(hidden, item));
        }
        Value::Object(map) if about_hidden(hidden, map) => {
            *value = json!({ "error": PLACEHOLDER });
        }
        Value::Object(map) => map.values_mut().for_each(|child| scrub_value(hidden, child)),
        _ => {}
    }
}

/// Take what is hidden from `caller` out of a tool's result.
pub(crate) fn scrub(state: &AppState, caller: Option<SessionId>, result: &mut Value) {
    if let Some(hidden) = hidden_from(state, caller) {
        scrub_value(&hidden, result);
    }
}

/// [`scrub`] for memory records about to be listed as text.
pub(crate) fn retain_memories(
    state: &AppState,
    caller: SessionId,
    records: &mut Vec<MemoryRecord>,
) {
    if let Some(hidden) = hidden_from(state, Some(caller)) {
        records.retain(|record| !hidden.memory(&record.id));
    }
}

/// Note which chat wrote this memory, so that a Private chat's memory stays off
/// the General model, and that a personal bot did, so that it is hidden with it.
pub(crate) fn note_memory(state: &AppState, caller: Option<SessionId>, memory_id: &str) {
    if let Some(session_id) = caller
        && let Err(error) = state.db.note_memory_origin(memory_id, &session_id)
    {
        tracing::warn!(%error, "utility models: could not note a memory's chat");
    }
    if let Some(bot) = bot_of(state, caller)
        && let Err(error) = state.db.note_bot_memory(memory_id, &bot)
    {
        tracing::warn!(%error, "private chat: could not note a bot's memory");
    }
}
