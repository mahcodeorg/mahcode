//! Tool-name normalization, JSON-string argument parsing, argument summaries,
//! and reconstructing in-flight tool calls from loaded transcript messages.

use std::borrow::Cow;

use serde_json::Value;

use super::activity::RunningTool;
use super::types::{Message, Role};

const SUMMARY_KEYS: &[&str] = &[
    "command",
    "file_path",
    "path",
    "filePath",
    "pattern",
    "query",
    "url",
    "description",
    "prompt",
    "Prompt",
    "question",
    "agent",
    "name",
    "title",
    "action",
];

/// Strips an `mcp__<server>__` prefix from a tool name when present.
pub fn strip_mcp_prefix(name: &str) -> &str {
    if let Some(rest) = name.strip_prefix("mcp__")
        && let Some((_, tool)) = rest.split_once("__")
        && !tool.is_empty()
    {
        return tool;
    }
    name
}

/// Parses `args` when it arrived as a JSON-encoded string.
pub fn parse_args(args: &Value) -> Cow<'_, Value> {
    if let Some(s) = args.as_str()
        && let Ok(parsed) = serde_json::from_str::<Value>(s)
    {
        return Cow::Owned(parsed);
    }
    Cow::Borrowed(args)
}

pub fn is_command_tool(name: &str) -> bool {
    let bare = strip_mcp_prefix(name);
    matches!(
        bare.to_ascii_lowercase().as_str(),
        "shell" | "bash" | "exec_command" | "shell_command" | "local_shell" | "execute_command"
    )
}

pub fn display_name(name: &str) -> String {
    if is_command_tool(name) {
        return "command".to_owned();
    }
    let bare = strip_mcp_prefix(name);
    let mut chars = bare.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
        None => "tool".to_owned(),
    }
}

pub fn is_subagent_tool(name: &str) -> bool {
    let bare = strip_mcp_prefix(name);
    matches!(
        bare.to_ascii_lowercase().as_str(),
        "subagent" | "task" | "agent" | "delegate"
    )
}

pub fn command_of_value(name: &str, args: &Value) -> Option<String> {
    if !is_command_tool(name) {
        return None;
    }
    let parsed = parse_args(args);
    let obj = parsed.as_object()?;
    let cmd = obj
        .get("command")
        .or_else(|| obj.get("cmd"))
        .and_then(Value::as_str)?
        .trim();
    (!cmd.is_empty()).then(|| cmd.to_owned())
}

fn truncate_single_line(text: &str, max: usize) -> String {
    let single = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if single.chars().count() > max && max > 0 {
        let mut out: String = single.chars().take(max - 1).collect();
        out.push('…');
        out
    } else {
        single
    }
}

/// One-line argument summary matching `summarizeToolArgs` in `frontend/src/lib/format.ts`.
pub fn summarize_tool_args(args: &Value, max: usize) -> String {
    let parsed = parse_args(args);
    match parsed.as_ref() {
        Value::Null => String::new(),
        Value::String(s) => truncate_single_line(s, max),
        Value::Object(obj) => {
            for key in SUMMARY_KEYS {
                if let Some(s) = obj.get(*key).and_then(Value::as_str)
                    && !s.trim().is_empty()
                {
                    return truncate_single_line(s, max);
                }
            }
            if let Some(s) = obj
                .values()
                .find_map(Value::as_str)
                .filter(|s| !s.trim().is_empty())
            {
                return truncate_single_line(s, max);
            }
            truncate_single_line(&parsed.to_string(), max)
        }
        other => truncate_single_line(&other.to_string(), max),
    }
}

/// Pretty-prints JSON values and JSON-encoded strings for the expanded details drawer.
pub fn pretty_json(value: &Value) -> String {
    let parsed = parse_args(value);
    match parsed.as_ref() {
        Value::String(s) => s.clone(),
        other => serde_json::to_string_pretty(other).unwrap_or_else(|_| other.to_string()),
    }
}

/// Extracts the subagent display name from a tool call's arguments.
pub fn subagent_name_of(args: &Value) -> Option<String> {
    let parsed = parse_args(args);
    let obj = parsed.as_object()?;
    for key in ["agent", "subagent_type", "name", "description"] {
        if let Some(s) = obj.get(key).and_then(Value::as_str)
            && !s.trim().is_empty()
        {
            return Some(s.trim().to_owned());
        }
    }
    None
}

/// Rebuilds the list of in-flight tool calls from loaded messages, mirroring `runningCards`
/// in `frontend/src/session/activity.ts`:
/// - all unfinished calls in the current turn (since the last user message),
/// - plus unfinished calls from earlier turns that a steered message left running.
pub fn running_tools_from_messages(
    messages: &[Message],
    existing: &[RunningTool],
) -> Vec<RunningTool> {
    let mut found = Vec::new();
    let mut earlier = false;
    for msg in messages.iter().rev() {
        if msg.role == Role::User {
            earlier = true;
            continue;
        }
        if msg.role != Role::Assistant {
            continue;
        }
        let msg_ms = chrono::DateTime::parse_from_rfc3339(&msg.created_at)
            .ok()
            .map(|dt| dt.timestamp_millis());
        for call in &msg.tool_calls {
            let completed = call.result.is_some() || call.is_error;
            if completed || (earlier && call.result.is_some()) {
                continue;
            }
            let started_at_ms = existing
                .iter()
                .find(|t| t.call_id == call.id)
                .and_then(|t| t.started_at_ms)
                .or(msg_ms);
            let is_subagent = is_subagent_tool(&call.tool_name);
            let subagent_name = subagent_name_of(&call.arguments);
            found.push(RunningTool {
                call_id: call.id.clone(),
                name: call.tool_name.clone(),
                args: call.arguments.clone(),
                started_at_ms,
                is_subagent,
                subagent_name,
            });
        }
    }
    found.reverse();
    found
}
