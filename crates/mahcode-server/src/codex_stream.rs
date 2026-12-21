//! Codex CLI `codex exec --json` parser.
//!
//! Shape (Codex CLI 0.16x), one JSON object per line:
//! - `{"type":"thread.started","thread_id":…}` — conversation id.
//! - `{"type":"item.started"|"item.updated"|"item.completed","item":{"id":"item_0","type":…}}`
//!   where `item.type` is `agent_message`, `reasoning`, `command_execution`,
//!   `file_change`, `mcp_tool_call`, `collab_tool_call` (subagents, see
//!   [`crate::codex_collab`]), `web_search`, `todo_list` or `error`.
//!   Text items arrive whole on `item.completed` (no partial deltas).
//! - `{"type":"turn.completed","usage":{…}}` / `{"type":"turn.failed","error":{"message":…}}`.
//!
//! Item ids restart at `item_0` in every `codex exec` process, so the turn
//! namespaces them before they reach the global `tool_calls` table
//! (see [`crate::external_events::TurnState`]). Tool calls are emitted under
//! the Claude Code tool names (`Bash`, `TodoWrite`, `WebSearch`) so every
//! client renders them with its native cards.

use mahcode_core::TokenUsage;
use serde_json::{Value, json};

use crate::external_stream::ExternalEngineEvent;

fn str_field<'a>(value: &'a Value, key: &str) -> Option<&'a str> {
    value.get(key).and_then(Value::as_str)
}

fn usage_from(value: &Value) -> TokenUsage {
    let n = |key: &str| value.get(key).and_then(Value::as_u64).unwrap_or(0);
    TokenUsage {
        input_tokens: n("input_tokens"),
        output_tokens: n("output_tokens"),
        reasoning_tokens: n("reasoning_output_tokens"),
        cache_read_tokens: n("cached_input_tokens"),
        cache_write_tokens: n("cache_write_input_tokens"),
        cost_nanos: 0,
        list_cost_nanos: 0,
        ..Default::default()
    }
}

/// Strip Codex's login-shell wrapper (`/bin/zsh -lc 'cmd'`) so the card shows
/// the command the model actually asked for.
pub fn unwrap_shell_command(command: &str) -> String {
    let Some((shell, rest)) = command.split_once(" -lc ").or_else(|| command.split_once(" -c ")) else {
        return command.to_string();
    };
    if !shell.ends_with("sh") {
        return command.to_string();
    }
    let rest = rest.trim();
    match rest.strip_prefix('\'').and_then(|r| r.strip_suffix('\'')) {
        Some(inner) => inner.replace("'\\''", "'"),
        None => rest.strip_prefix('"').and_then(|r| r.strip_suffix('"')).unwrap_or(rest).to_string(),
    }
}

/// `(tool name, arguments)` for a tool-like item, `None` for text items.
fn tool_of(item: &Value) -> Option<(String, Value)> {
    match str_field(item, "type")? {
        "command_execution" => {
            let command = unwrap_shell_command(str_field(item, "command").unwrap_or(""));
            Some(("Bash".into(), json!({ "command": command })))
        }
        "file_change" => Some(("apply_patch".into(), json!({ "changes": item.get("changes").cloned().unwrap_or(json!([])) }))),
        "mcp_tool_call" => {
            let server = str_field(item, "server").unwrap_or("mcp");
            let tool = str_field(item, "tool").unwrap_or("tool");
            Some((format!("mcp__{server}__{tool}"), item.get("arguments").cloned().unwrap_or(json!({}))))
        }
        "web_search" => Some(("WebSearch".into(), json!({ "query": str_field(item, "query").unwrap_or("") }))),
        "todo_list" => {
            let todos: Vec<Value> = item
                .get("items")
                .and_then(Value::as_array)
                .map(|items| {
                    items
                        .iter()
                        .map(|t| {
                            let done = t.get("completed").and_then(Value::as_bool).unwrap_or(false);
                            json!({
                                "content": str_field(t, "text").unwrap_or(""),
                                "status": if done { "completed" } else { "pending" },
                            })
                        })
                        .collect()
                })
                .unwrap_or_default();
            Some(("TodoWrite".into(), json!({ "todos": todos })))
        }
        _ => None,
    }
}

/// `(output, is_error)` of a finished tool-like item.
fn tool_result(item: &Value) -> (String, bool) {
    let failed = str_field(item, "status") == Some("failed");
    match str_field(item, "type").unwrap_or("") {
        "command_execution" => {
            let exit = item.get("exit_code").and_then(Value::as_i64);
            (str_field(item, "aggregated_output").unwrap_or("").to_string(), failed || exit.is_some_and(|c| c != 0))
        }
        "file_change" => {
            let lines: Vec<String> = item
                .get("changes")
                .and_then(Value::as_array)
                .map(|changes| {
                    changes
                        .iter()
                        .map(|c| format!("{} {}", str_field(c, "kind").unwrap_or("update"), str_field(c, "path").unwrap_or("")))
                        .collect()
                })
                .unwrap_or_default();
            (lines.join("\n"), failed)
        }
        "mcp_tool_call" => match item.get("error").filter(|e| !e.is_null()) {
            Some(error) => (str_field(error, "message").map_or_else(|| error.to_string(), str::to_string), true),
            None => (item.get("result").map(mcp_result_text).unwrap_or_default(), failed),
        },
        "todo_list" => ("Todos updated".to_string(), false),
        _ => (String::new(), failed),
    }
}

/// Text blocks of an MCP `CallToolResult`, or its raw JSON.
fn mcp_result_text(result: &Value) -> String {
    let texts: Vec<&str> = result
        .get("content")
        .and_then(Value::as_array)
        .map(|blocks| blocks.iter().filter_map(|b| str_field(b, "text")).collect())
        .unwrap_or_default();
    if texts.is_empty() { result.to_string() } else { texts.join("\n") }
}

fn parse_item(phase: &str, item: &Value) -> Vec<ExternalEngineEvent> {
    let id = str_field(item, "id").unwrap_or("item").to_string();
    match str_field(item, "type").unwrap_or("") {
        "agent_message" if phase == "item.completed" => text_event(item, false),
        "reasoning" if phase == "item.completed" => text_event(item, true),
        "collab_tool_call" => crate::codex_collab::parse_collab(phase, item),
        // This nonfatal CLI warning is diagnostic, not assistant prose. Accept
        // both spellings because Codex versions differ on quoting `features`.
        "error" => {
            let message = str_field(item, "message").unwrap_or("error");
            if message.starts_with("Ignoring unknown features requirement")
                || message.starts_with("Ignoring unknown `features` requirement")
            {
                Vec::new()
            } else {
                vec![ExternalEngineEvent::ContentDelta {
                    delta: format!("\n\n> Codex: {message}\n"),
                }]
            }
        }
        _ => {
            let Some((tool_name, parameters)) = tool_of(item) else {
                return Vec::new();
            };
            // Instant items (web search, file change) may only ever report
            // completion, so a start always precedes the result; the turn
            // ignores a repeated start for a call it already shows.
            let mut events = vec![ExternalEngineEvent::CallStarted { call_id: id.clone(), tool_name, parameters, scope: None }];
            if phase == "item.completed" {
                let (output, is_error) = tool_result(item);
                events.push(ExternalEngineEvent::CallFinished { call_id: id, output, is_error, scope: None });
            }
            events
        }
    }
}

fn text_event(item: &Value, thinking: bool) -> Vec<ExternalEngineEvent> {
    let text = str_field(item, "text").unwrap_or("").to_string();
    if text.is_empty() {
        return Vec::new();
    }
    if thinking {
        vec![ExternalEngineEvent::ThinkingDelta { delta: text }]
    } else {
        vec![ExternalEngineEvent::ContentDelta { delta: text }]
    }
}

/// Parse one JSONL line from `codex exec --json` into engine events.
pub fn parse_codex_line(line: &str) -> Vec<ExternalEngineEvent> {
    let Ok(value) = serde_json::from_str::<Value>(line.trim()) else {
        return Vec::new();
    };
    match str_field(&value, "type").unwrap_or("") {
        "thread.started" => vec![ExternalEngineEvent::Init {
            conversation_id: str_field(&value, "thread_id").map(str::to_string),
        }],
        phase @ ("item.started" | "item.updated" | "item.completed") => {
            value.get("item").map(|item| parse_item(phase, item)).unwrap_or_default()
        }
        "turn.completed" => vec![ExternalEngineEvent::Result {
            response: String::new(),
            status: "SUCCESS".to_string(),
            usage: value.get("usage").map(usage_from),
        }],
        "turn.failed" => vec![ExternalEngineEvent::Result {
            response: value
                .pointer("/error/message")
                .and_then(Value::as_str)
                .map(|m| format!("Codex turn failed: {m}"))
                .unwrap_or_default(),
            status: "ERROR".to_string(),
            usage: None,
        }],
        _ => Vec::new(),
    }
}

#[cfg(test)]
#[path = "codex_stream_tests.rs"]
mod codex_stream_tests;
