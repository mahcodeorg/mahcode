//! Claude Code `--output-format stream-json --verbose --include-partial-messages`
//! parser.
//!
//! Shape (Claude Code 2.x):
//! - `{"type":"system","subtype":"init","session_id":…}` — conversation id.
//! - `{"type":"stream_event","event":{content_block_delta…},"parent_tool_use_id":null}`
//!   — live text/thinking of the session itself; `content_block_start` of a
//!   `tool_use` block marks a tool call whose input is still being generated.
//! - `{"type":"assistant","message":{"content":[…]},"parent_tool_use_id":…}` —
//!   complete blocks; `tool_use` starts a call. Text of the session itself
//!   already streamed as partials, so only scoped (subagent) text is taken here.
//! - `{"type":"user","message":{"content":[{"type":"tool_result",…}]}}` — results.
//! - `{"type":"system","subtype":"task_started"|"task_notification",…}` —
//!   background subagent lifecycle, keyed by the spawning `tool_use_id`
//!   (`task_started` also names the engine `task_id`).
//! - `{"type":"system","subtype":"background_tasks_changed","tasks":[{"task_id":…}]}`
//!   — the live background task list.
//! - `{"type":"result","subtype":"success","is_error":false,"result":…,"usage":…}`.

use mahcode_core::TokenUsage;
use serde_json::Value;

use crate::external_stream::{ExternalEngineEvent, RateLimitWindow};

/// Tool names Claude Code uses to launch a subagent.
pub fn is_claude_subagent_tool(name: &str) -> bool {
    matches!(name, "Agent" | "Task")
}

fn str_field<'a>(value: &'a Value, key: &str) -> Option<&'a str> {
    value.get(key).and_then(Value::as_str)
}

/// Text of a `tool_result` content (string or list of text blocks).
fn result_text(content: Option<&Value>) -> String {
    match content {
        Some(Value::String(text)) => text.clone(),
        Some(Value::Array(blocks)) => blocks
            .iter()
            .filter_map(|b| str_field(b, "text"))
            .collect::<Vec<_>>()
            .join("\n"),
        Some(other) if !other.is_null() => other.to_string(),
        _ => String::new(),
    }
}

fn usage_from(value: &Value) -> TokenUsage {
    let n = |key: &str| value.get(key).and_then(Value::as_u64).unwrap_or(0);
    TokenUsage {
        input_tokens: n("input_tokens"),
        output_tokens: n("output_tokens"),
        reasoning_tokens: value
            .pointer("/output_tokens_details/thinking_tokens")
            .and_then(Value::as_u64)
            .unwrap_or(0),
        cache_read_tokens: n("cache_read_input_tokens"),
        cache_write_tokens: n("cache_creation_input_tokens"),
        cost_nanos: 0,
        list_cost_nanos: 0,
        ..Default::default()
    }
}

/// Context window the engine reports in `result.modelUsage`. The map is keyed
/// by model and cannot tell the session's own model from a subagent's, so the
/// largest `contextWindow` wins: a subagent never needs a bigger window than
/// the session that launched it, and over-reporting only under-fills the gauge.
fn model_context_window(result: &Value) -> Option<u64> {
    result
        .get("modelUsage")?
        .as_object()?
        .values()
        .filter_map(|m| m.get("contextWindow").and_then(Value::as_u64))
        .filter(|w| *w > 0)
        .max()
}

/// Parse one NDJSON line from Claude Code into engine events.
pub fn parse_claude_line(line: &str) -> Vec<ExternalEngineEvent> {
    let Ok(value) = serde_json::from_str::<Value>(line.trim()) else {
        return Vec::new();
    };
    let scope = str_field(&value, "parent_tool_use_id").map(str::to_string);
    match str_field(&value, "type").unwrap_or("") {
        "system" => parse_system(&value),
        "stream_event" if scope.is_none() => parse_partial(value.get("event").unwrap_or(&Value::Null)),
        "assistant" => parse_assistant(&value, scope),
        "user" => parse_tool_results(&value, scope),
        "rate_limit_event" => parse_rate_limit(&value).into_iter().collect(),
        "result" => {
            let failed = value.get("is_error").and_then(Value::as_bool).unwrap_or(false)
                || str_field(&value, "subtype").is_some_and(|s| s != "success");
            vec![ExternalEngineEvent::Result {
                response: str_field(&value, "result").unwrap_or("").to_string(),
                status: if failed { "ERROR" } else { "SUCCESS" }.to_string(),
                usage: value.get("usage").map(|u| {
                    let mut usage = usage_from(u);
                    usage.context_window = model_context_window(&value);
                    usage
                }),
            }]
        }
        _ => Vec::new(),
    }
}

/// `rate_limit_info.unifiedWindows` → windows; malformed entries are skipped
/// and an event without any usable window is dropped.
fn parse_rate_limit(value: &Value) -> Option<ExternalEngineEvent> {
    let mut windows: Vec<RateLimitWindow> = value
        .pointer("/rate_limit_info/unifiedWindows")
        .and_then(Value::as_object)
        .map(|map| {
            map.iter()
                .filter_map(|(name, w)| {
                    let utilization = w.get("utilization").and_then(Value::as_f64).filter(|u| u.is_finite())?;
                    Some(RateLimitWindow {
                        name: name.clone(),
                        utilization: utilization.clamp(0.0, 1.0),
                        resets_at: w.get("resetsAt").and_then(Value::as_i64),
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    windows.sort_by(|a, b| a.name.cmp(&b.name));
    (!windows.is_empty()).then_some(ExternalEngineEvent::RateLimit { windows })
}

fn parse_system(value: &Value) -> Vec<ExternalEngineEvent> {
    let call_id = || str_field(value, "tool_use_id").map(str::to_string);
    match str_field(value, "subtype").unwrap_or("") {
        "init" => vec![ExternalEngineEvent::Init {
            conversation_id: str_field(value, "session_id").map(str::to_string),
        }],
        "task_started" => call_id()
            .map(|call_id| ExternalEngineEvent::TaskStarted {
                call_id,
                task_id: str_field(value, "task_id").map(str::to_string),
            })
            .into_iter()
            .collect(),
        "background_tasks_changed" => background_tasks(value).into_iter().collect(),
        "task_notification" => call_id()
            .map(|call_id| {
                let summary = value
                    .pointer("/handback_report/text")
                    .and_then(Value::as_str)
                    .or_else(|| str_field(value, "summary"))
                    .map(|s| s.trim().to_string())
                    .filter(|s| !s.is_empty());
                ExternalEngineEvent::TaskFinished {
                    call_id,
                    success: str_field(value, "status") == Some("completed"),
                    summary,
                    status: str_field(value, "status").map(str::to_string),
                }
            })
            .into_iter()
            .collect(),
        _ => Vec::new(),
    }
}

/// `background_tasks_changed.tasks[].task_id`; dropped when `tasks` is
/// missing so a malformed line never ends a running task.
fn background_tasks(value: &Value) -> Option<ExternalEngineEvent> {
    let tasks = value.get("tasks")?.as_array()?;
    let task_ids = tasks.iter().filter_map(|t| str_field(t, "task_id")).map(str::to_string).collect();
    Some(ExternalEngineEvent::BackgroundTasks { task_ids })
}

fn parse_partial(event: &Value) -> Vec<ExternalEngineEvent> {
    if str_field(event, "type") == Some("content_block_start") {
        let block = event.get("content_block").unwrap_or(&Value::Null);
        return match (str_field(block, "type"), str_field(block, "id"), str_field(block, "name")) {
            (Some("tool_use"), Some(id), Some(name)) => {
                vec![ExternalEngineEvent::CallPending { call_id: id.to_string(), tool_name: name.to_string() }]
            }
            _ => Vec::new(),
        };
    }
    if str_field(event, "type") != Some("content_block_delta") {
        return Vec::new();
    }
    let Some(delta) = event.get("delta") else { return Vec::new() };
    match str_field(delta, "type") {
        Some("text_delta") => str_field(delta, "text")
            .filter(|t| !t.is_empty())
            .map(|t| vec![ExternalEngineEvent::ContentDelta { delta: t.to_string() }])
            .unwrap_or_default(),
        Some("thinking_delta") => str_field(delta, "thinking")
            .filter(|t| !t.is_empty())
            .map(|t| vec![ExternalEngineEvent::ThinkingDelta { delta: t.to_string() }])
            .unwrap_or_default(),
        _ => Vec::new(),
    }
}

fn blocks(value: &Value) -> &[Value] {
    value
        .pointer("/message/content")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or(&[])
}

fn parse_assistant(value: &Value, scope: Option<String>) -> Vec<ExternalEngineEvent> {
    let mut events = Vec::new();
    if scope.is_none()
        && let Some(usage) = value.pointer("/message/usage")
    {
        let call = usage_from(usage);
        if call.prompt_tokens() > 0 {
            events.push(ExternalEngineEvent::ContextTokens { tokens: call.prompt_tokens() });
        }
    }
    for block in blocks(value) {
        match str_field(block, "type") {
            Some("tool_use") => {
                let (Some(id), Some(name)) = (str_field(block, "id"), str_field(block, "name")) else {
                    continue;
                };
                events.push(ExternalEngineEvent::CallStarted {
                    call_id: id.to_string(),
                    tool_name: name.to_string(),
                    parameters: block.get("input").cloned().unwrap_or_else(|| serde_json::json!({})),
                    scope: scope.clone(),
                });
            }
            Some("text") => {
                if let (Some(scope), Some(text)) = (scope.as_ref(), str_field(block, "text").filter(|t| !t.is_empty())) {
                    events.push(ExternalEngineEvent::ScopedContent { scope: scope.clone(), delta: text.to_string() });
                }
            }
            Some("thinking") => {
                if let (Some(scope), Some(text)) = (scope.as_ref(), str_field(block, "thinking").filter(|t| !t.is_empty())) {
                    events.push(ExternalEngineEvent::ScopedThinking { scope: scope.clone(), delta: text.to_string() });
                }
            }
            _ => {}
        }
    }
    events
}

fn parse_tool_results(value: &Value, scope: Option<String>) -> Vec<ExternalEngineEvent> {
    blocks(value)
        .iter()
        .filter(|b| str_field(b, "type") == Some("tool_result"))
        .filter_map(|b| {
            Some(ExternalEngineEvent::CallFinished {
                call_id: str_field(b, "tool_use_id")?.to_string(),
                output: result_text(b.get("content")),
                is_error: b.get("is_error").and_then(Value::as_bool).unwrap_or(false),
                scope: scope.clone(),
            })
        })
        .collect()
}

#[cfg(test)]
#[path = "claude_stream_tests.rs"]
mod claude_stream_tests;
