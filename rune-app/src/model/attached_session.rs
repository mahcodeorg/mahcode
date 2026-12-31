//! Helpers for sessions an agent spawns with `create_session` (`tools/attachedSession.ts`).

use serde_json::{Map, Value};

use super::overview::types::Session;
use super::subagent::{ChildStatus, child_status_for_session, parse_args};
use super::types::ToolCall;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AttachedSessionInfo {
    pub id: Option<String>,
    pub title: String,
    pub agent: Option<String>,
    pub model: Option<String>,
    pub state: ChildStatus,
}

fn collapse_text(value: Option<&Value>) -> Option<String> {
    let raw = value?.as_str()?;
    let collapsed = raw.split_whitespace().collect::<Vec<_>>().join(" ");
    (!collapsed.is_empty()).then_some(collapsed)
}

fn has_id(obj: &Map<String, Value>) -> bool {
    obj.get("id").is_some_and(Value::is_string)
        || obj.get("session_id").is_some_and(Value::is_string)
}

fn from_items(items: &[Value]) -> Option<Map<String, Value>> {
    for item in items {
        let Some(text) = item
            .as_object()
            .and_then(|o| o.get("text"))
            .and_then(Value::as_str)
        else {
            continue;
        };
        if let Some(parsed) = session_record_from_output(Some(text)) {
            return Some(parsed);
        }
    }
    None
}

fn from_object(obj: &Map<String, Value>) -> Option<Map<String, Value>> {
    if let Some(items) = obj.get("content").and_then(Value::as_array)
        && let Some(found) = from_items(items)
    {
        return Some(found);
    }
    if has_id(obj) {
        return Some(obj.clone());
    }
    None
}

/// Created session record embedded in a `create_session` tool output.
/// Tolerates plain JSON, JSON wrapped in prose, and MCP `content` envelopes.
pub fn session_record_from_output(output: Option<&str>) -> Option<Map<String, Value>> {
    let text = output?.trim();
    if text.is_empty() {
        return None;
    }
    if let Ok(direct) = serde_json::from_str::<Value>(text) {
        match direct {
            Value::Array(arr) => {
                if let Some(found) = from_items(&arr) {
                    return Some(found);
                }
            }
            Value::Object(obj) => {
                if let Some(found) = from_object(&obj) {
                    return Some(found);
                }
            }
            _ => {}
        }
    }
    let start = text.find('{')?;
    let end = text.rfind('}')?;
    if end <= start {
        return None;
    }
    let Value::Object(obj) = serde_json::from_str::<Value>(&text[start..=end]).ok()? else {
        return None;
    };
    from_object(&obj)
}

fn is_uuid(s: &str) -> bool {
    let bytes = s.as_bytes();
    if bytes.len() != 36 {
        return false;
    }
    bytes.iter().enumerate().all(|(i, &b)| {
        if matches!(i, 8 | 13 | 18 | 23) {
            b == b'-'
        } else {
            b.is_ascii_hexdigit()
        }
    })
}

/// Fallback scan for `\"id\":\"<uuid>\"` or `"session_id":"<uuid>"` in unparseable output.
fn scan_id_json(output: &str) -> Option<String> {
    for key in ["id", "session_id"] {
        let mut rest = output;
        while let Some(pos) = rest.find(key) {
            let after_key = &rest[pos + key.len()..];
            // Check opening quote (optionally escaped) before the key.
            let before = &rest[..pos];
            let quoted_before = before.ends_with("\\\"") || before.ends_with('"');
            let after_quote = after_key
                .strip_prefix("\\\"")
                .or_else(|| after_key.strip_prefix('"'));
            if quoted_before
                && let Some(after) = after_quote
                && let Some(colon) = after.trim_start().strip_prefix(':')
            {
                let val = colon.trim_start();
                let inner = val.strip_prefix("\\\"").or_else(|| val.strip_prefix('"'));
                if let Some(inner) = inner
                    && inner.len() >= 36
                    && is_uuid(&inner[..36])
                {
                    let end = &inner[36..];
                    if end.starts_with("\\\"") || end.starts_with('"') {
                        return Some(inner[..36].to_owned());
                    }
                }
            }
            rest = &rest[pos + key.len()..];
        }
    }
    None
}

/// Id of the created session (`id`, falling back to `session_id`); `None` when unknown.
pub fn create_session_id(output: Option<&str>) -> Option<String> {
    if let Some(record) = session_record_from_output(output)
        && let Some(id) =
            collapse_text(record.get("id")).or_else(|| collapse_text(record.get("session_id")))
    {
        return Some(id);
    }
    scan_id_json(output?)
}

/// Row label, model and state for a `create_session` call.
/// Arguments win over the returned record; the live session list wins for status.
pub fn attached_session_info(
    call: &ToolCall,
    running: bool,
    sessions: &[Session],
) -> AttachedSessionInfo {
    let args = parse_args(&call.arguments);
    let record = session_record_from_output(call.result.as_deref());
    let id = create_session_id(call.result.as_deref());
    let live = id
        .as_deref()
        .and_then(|id| sessions.iter().find(|s| s.id == id));

    let title = collapse_text(args.as_ref().and_then(|a| a.get("title")))
        .or_else(|| {
            live.and_then(|s| s.title.as_deref())
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_owned)
        })
        .or_else(|| collapse_text(record.as_ref().and_then(|r| r.get("title"))))
        .unwrap_or_else(|| "Session".to_owned());

    let agent = live
        .map(|s| s.agent.trim())
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .or_else(|| collapse_text(record.as_ref().and_then(|r| r.get("agent"))));

    let model = collapse_text(args.as_ref().and_then(|a| a.get("model")))
        .or_else(|| {
            live.and_then(|s| s.selected_model.as_deref())
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_owned)
        })
        .or_else(|| collapse_text(record.as_ref().and_then(|r| r.get("selected_model"))));

    let state = if let Some(live_state) = child_status_for_session(live.map(|s| s.status.as_str()))
    {
        live_state
    } else if call.is_error {
        ChildStatus::Failed
    } else if running && call.result.is_none() {
        ChildStatus::Running
    } else if let Some(recorded) = child_status_for_session(
        record
            .as_ref()
            .and_then(|r| r.get("status"))
            .and_then(Value::as_str),
    ) {
        recorded
    } else if id.is_some() {
        ChildStatus::Completed
    } else {
        ChildStatus::Unknown
    };

    AttachedSessionInfo {
        id,
        title,
        agent,
        model,
        state,
    }
}
