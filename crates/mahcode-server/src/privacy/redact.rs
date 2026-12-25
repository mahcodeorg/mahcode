//! Taking a private bot's words out of the JSON an app is about to get.

use std::str::FromStr;

use mahcode_core::SessionId;
use serde_json::{Map, Value, json};

use super::{Hidden, PLACEHOLDER};

/// Visit every object in `value`.
pub(super) fn walk(value: &mut Value, visit: &mut dyn FnMut(&mut Map<String, Value>)) {
    match value {
        Value::Object(map) => {
            visit(map);
            for child in map.values_mut() {
                walk(child, visit);
            }
        }
        Value::Array(items) => {
            for child in items {
                walk(child, visit);
            }
        }
        _ => {}
    }
}

/// Replace `key` with `with`, only where the object has it.
fn replace(map: &mut Map<String, Value>, key: &str, with: Value) {
    if let Some(slot) = map.get_mut(key) {
        *slot = with;
    }
}

fn text<'a>(map: &'a Map<String, Value>, key: &str) -> Option<&'a str> {
    map.get(key).and_then(Value::as_str)
}

/// The session an object describes: a record, or a status report around one.
fn session_of(map: &Map<String, Value>) -> Option<SessionId> {
    let raw = text(map, "id")
        .or_else(|| text(map, "session_id"))
        .or_else(|| map.get("session")?.get("id")?.as_str())?;
    SessionId::from_str(raw).ok()
}

/// Titles, errors, results and questions of hidden sessions.
pub(super) fn sessions(hidden: &Hidden, value: &mut Value) {
    walk(value, &mut |map| {
        let Some(id) = session_of(map) else { return };
        let Some(title) = hidden.title(id) else { return };
        replace(map, "title", title.into());
        replace(map, "unread", false.into());
        for key in ["last_error", "attention", "result", "error", "question"] {
            replace(map, key, Value::Null);
        }
        map.insert("private".into(), true.into());
    });
}

/// Whether a list entry is about a hidden session.
pub(super) fn is_hidden_session(hidden: &Hidden, value: &Value) -> bool {
    value
        .as_object()
        .and_then(session_of)
        .is_some_and(|id| hidden.session(id))
}

/// Bot views: the compaction summary and anything asking for attention.
pub(super) fn bots(hidden: &Hidden, value: &mut Value) {
    walk(value, &mut |map| {
        if text(map, "id").is_some_and(|id| hidden.bot(id)) {
            replace(map, "latest_checkpoint", Value::Null);
            replace(map, "attention", Value::Null);
            replace(map, "unread", false.into());
        }
    });
}

/// Folder access: the folder and what is asked stay, the bot's words do not.
pub(super) fn access(value: &mut Value) {
    walk(value, &mut |map| {
        replace(map, "reason", "".into());
    });
}

/// Every summary below `value`; for the answer to compacting a private bot.
pub(super) fn summaries(value: &mut Value) {
    walk(value, &mut |map| {
        replace(map, "summary", Value::Null);
    });
}

/// Bot Context: the settings stay, what was learned from the chat does not.
pub(super) fn context(value: &mut Value) {
    if let Some(map) = value.as_object_mut() {
        replace(map, "items", json!([]));
        replace(map, "rendered", "".into());
        replace(map, "rendered_chars", 0.into());
        for key in ["last_error", "progress", "read_messages", "total_messages"] {
            replace(map, key, Value::Null);
        }
        map.insert("private".into(), true.into());
    }
}

/// Refused attempts keep their time and tool; the path or address goes.
pub(super) fn blocked(value: &mut Value) {
    walk(value, &mut |map| replace(map, "detail", "".into()));
}

pub(super) fn workspaces(hidden: &Hidden, value: &mut Value) {
    walk(value, &mut |map| {
        if text(map, "project_id").is_some_and(|id| hidden.project(id)) && map.contains_key("kind") {
            replace(map, "note", "".into());
            if text(map, "kind") != Some("primary") {
                replace(map, "name", "Private".into());
            }
        }
    });
}

/// The name a private bot's schedule is shown under.
pub(super) const SCHEDULE_NAME: &str = "Private schedule";

/// The edit form sends back the stand-ins it was shown; they are not changes.
pub(super) fn drop_schedule_stand_ins(patch: &mut Value) {
    if let Some(map) = patch.as_object_mut() {
        for (key, shown) in [("name", SCHEDULE_NAME), ("prompt", PLACEHOLDER)] {
            if map.get(key).and_then(Value::as_str) == Some(shown) {
                map.remove(key);
            }
        }
    }
}

/// Schedules of a private bot keep their timing; name, prompt and errors go.
pub(super) fn automations(hidden: &Hidden, value: &mut Value) {
    walk(value, &mut |map| {
        let private = text(map, "target_bot_id").is_some_and(|id| hidden.bot(id))
            || text(map, "project_id").is_some_and(|id| hidden.project(id));
        if !private {
            return;
        }
        replace(map, "name", SCHEDULE_NAME.into());
        replace(map, "prompt", PLACEHOLDER.into());
        for key in ["last_run", "recent_runs"] {
            if let Some(runs) = map.get_mut(key) {
                walk(runs, &mut |run| replace(run, "error", Value::Null));
            }
        }
        map.insert("private".into(), true.into());
    });
}

/// Messages of a visible session that a hidden one sent into it.
pub(super) fn messages_from_hidden(hidden: &Hidden, value: &mut Value) {
    let Some(messages) = value.as_array_mut() else {
        return;
    };
    for message in messages.iter_mut().filter_map(Value::as_object_mut) {
        if !text(message, "origin_session_id").is_some_and(|id| hidden.session_text(id)) {
            continue;
        }
        replace(message, "content", PLACEHOLDER.into());
        replace(message, "thinking", Value::Null);
        replace(message, "tool_calls", json!([]));
        replace(message, "origin_title", Value::Null);
    }
}
