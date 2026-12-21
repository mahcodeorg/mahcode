//! Wire protocol for external CLI engines driven in print mode with
//! `--input-format stream-json --output-format stream-json`.
//!
//! The dispatcher keeps the engine process alive for the whole turn (and any
//! steering follow-ups) by writing one NDJSON user message per prompt to
//! stdin, and translates each NDJSON stdout line into an
//! [`ExternalEngineEvent`]. Everything engine-specific about the wire format
//! lives here so adding another engine (e.g. Claude Code) means adding an
//! encoder/parser pair, not touching the dispatcher.

use mahcode_core::TokenUsage;
use serde::Deserialize;

use crate::dispatch_external::ExternalEngineKind;

/// One child launched by an engine-native subagent tool (`invoke_subagent`).
#[derive(Debug, PartialEq, Eq, Clone, Default)]
pub struct ExternalChild {
    /// Engine conversation id of the child; known once the launch is DONE.
    pub conversation_id: Option<String>,
    pub role: Option<String>,
    pub type_name: Option<String>,
    pub prompt: Option<String>,
}

impl ExternalChild {
    /// Display label used for the subagent card.
    pub fn label(&self) -> String {
        self.role
            .clone()
            .or_else(|| self.type_name.clone())
            .unwrap_or_else(|| "subagent".to_string())
    }
}

/// Last known state of one Codex collab agent (`agents_states[thread_id]`).
/// `status` is Codex's snake_case `CollabAgentStatus` (`pending_init`,
/// `running`, `interrupted`, `completed`, `errored`, `shutdown`, `not_found`).
#[derive(Debug, PartialEq, Eq, Clone)]
pub struct CodexAgentState {
    pub thread_id: String,
    pub status: String,
    /// Final message (`completed`) or error text (`errored`).
    pub message: Option<String>,
}

/// One live usage window from Claude Code's `rate_limit_event`
/// (`unifiedWindows.<name>`): used fraction (0..1) and reset unix seconds.
#[derive(Debug, PartialEq, Clone)]
pub struct RateLimitWindow {
    pub name: String,
    pub utilization: f64,
    pub resets_at: Option<i64>,
}

/// Parsed event from an external engine's NDJSON stream.
#[derive(Debug, PartialEq, Clone)]
pub enum ExternalEngineEvent {
    /// Live subscription usage (side information; never touches the turn).
    RateLimit {
        windows: Vec<RateLimitWindow>,
    },
    /// Prompt size of the session's own latest model call (never a
    /// subagent's); the turn's `result.usage` sums every call instead.
    ContextTokens {
        tokens: u64,
    },
    Init {
        conversation_id: Option<String>,
    },
    ToolStarted {
        step_index: usize,
        tool_name: String,
        parameters: serde_json::Value,
    },
    ToolCompleted {
        step_index: usize,
        tool_name: String,
        output: String,
        duration_seconds: Option<f64>,
        parameters: Option<serde_json::Value>,
    },
    /// A tool or subagent step ended in the engine's `ERROR` state.
    ToolFailed {
        step_index: usize,
        tool_name: String,
        error: String,
    },
    /// A subagent launch step started (children have no ids yet).
    SubagentStarted {
        step_index: usize,
        tool_name: String,
        children: Vec<ExternalChild>,
    },
    /// A subagent launch step finished: children carry their conversation ids.
    SubagentLaunched {
        step_index: usize,
        tool_name: String,
        children: Vec<ExternalChild>,
        duration_seconds: Option<f64>,
    },
    /// The engine injected a system message (e.g. a subagent went idle).
    SystemMessage {
        step_index: usize,
    },
    ThinkingDelta {
        delta: String,
    },
    ContentDelta {
        delta: String,
    },
    Result {
        response: String,
        status: String,
        usage: Option<TokenUsage>,
    },
    /// The session's model began generating a tool call (arguments still
    /// streaming); `CallStarted` with the same id follows.
    CallPending {
        call_id: String,
        tool_name: String,
    },
    /// A tool call with an engine-assigned id. `scope` is the id of the
    /// subagent call whose child produced it (`None` = the session itself).
    CallStarted {
        call_id: String,
        tool_name: String,
        parameters: serde_json::Value,
        scope: Option<String>,
    },
    CallFinished {
        call_id: String,
        output: String,
        is_error: bool,
        scope: Option<String>,
    },
    /// Assistant text / thinking produced inside a subagent child.
    ScopedContent {
        scope: String,
        delta: String,
    },
    ScopedThinking {
        scope: String,
        delta: String,
    },
    /// The subagent started by `call_id` runs in the background as engine
    /// task `task_id` (when the engine reports one).
    TaskStarted {
        call_id: String,
        task_id: Option<String>,
    },
    /// The engine's full list of live background task ids; a known task
    /// missing from it has ended (fallback when its notification is lost).
    BackgroundTasks {
        task_ids: Vec<String>,
    },
    /// The subagent started by `call_id` finished.
    TaskFinished {
        call_id: String,
        success: bool,
        summary: Option<String>,
        /// Raw engine status, e.g. `completed`, `failed`, `killed`.
        status: Option<String>,
    },
    /// A Codex `spawn_agent` collab call finished: one child per receiver
    /// thread id (none when the spawn failed). `output` is the card text.
    CodexAgentSpawned {
        call_id: String,
        thread_ids: Vec<String>,
        prompt: Option<String>,
        output: String,
        is_error: bool,
    },
    /// Codex reported child agent states (`agents_states` of a finished
    /// collab call). `closed` = the call was `close_agent`, so a child still
    /// reported as working has been shut down by its parent.
    CodexAgentsUpdated {
        states: Vec<CodexAgentState>,
        closed: bool,
    },
}

/// Parse one stdout line of `engine` into zero or more events.
pub fn parse_engine_line(engine: ExternalEngineKind, line: &str) -> Vec<ExternalEngineEvent> {
    match engine {
        ExternalEngineKind::Antigravity => parse_external_stream_line(line).into_iter().collect(),
        ExternalEngineKind::ClaudeCode => crate::claude_stream::parse_claude_line(line),
        ExternalEngineKind::Codex => crate::codex_stream::parse_codex_line(line),
    }
}

#[derive(Deserialize)]
struct RawEvent {
    event: Option<String>,
    conversation_id: Option<String>,
    step_update: Option<RawStepUpdate>,
    result: Option<RawResult>,
}

#[derive(Deserialize)]
struct RawStepUpdate {
    step_index: Option<usize>,
    step_type: Option<String>,
    state: Option<String>,
    tool_name: Option<String>,
    tool_info: Option<RawToolInfo>,
    subagent_info: Option<RawSubagentInfo>,
    text_delta: Option<String>,
    thought: Option<String>,
    duration_seconds: Option<f64>,
    error: Option<serde_json::Value>,
}

#[derive(Deserialize)]
struct RawToolInfo {
    parameters: Option<serde_json::Value>,
    output: Option<String>,
}

#[derive(Deserialize)]
struct RawSubagentInfo {
    #[serde(default)]
    subagents: Vec<RawSubagent>,
}

#[derive(Deserialize)]
struct RawSubagent {
    type_name: Option<String>,
    role: Option<String>,
    initial_prompt: Option<String>,
    conversation_id: Option<String>,
}

#[derive(Deserialize)]
struct RawResult {
    response: Option<String>,
    status: Option<String>,
    usage: Option<RawUsage>,
}

#[derive(Deserialize)]
struct RawUsage {
    input_tokens: Option<u64>,
    output_tokens: Option<u64>,
    thinking_tokens: Option<u64>,
    cache_read_tokens: Option<u64>,
    cache_write_tokens: Option<u64>,
}

/// Encode one user prompt as a stdin NDJSON line (newline included). Codex
/// reads its prompt as plain text until EOF.
pub fn encode_user_message(engine: ExternalEngineKind, text: &str) -> String {
    if engine == ExternalEngineKind::Codex {
        return text.to_string();
    }
    let message = serde_json::json!({ "role": "user", "content": text });
    let value = match engine {
        ExternalEngineKind::Antigravity => serde_json::json!({ "event": "user", "message": message }),
        ExternalEngineKind::ClaudeCode => serde_json::json!({ "type": "user", "message": message }),
        ExternalEngineKind::Codex => unreachable!("codex prompts are plain text"),
    };
    format!("{value}\n")
}

/// Claude Code stream-json control request that stops the current turn
/// (like pressing Esc): the running foreground tool is cancelled, the
/// process and its background shells/agents keep running, and queued user
/// messages are answered right away. `request_id` must be unique per process.
pub fn encode_interrupt_request(request_id: &str) -> String {
    let value = serde_json::json!({
        "type": "control_request",
        "request_id": request_id,
        "request": { "subtype": "interrupt" },
    });
    format!("{value}\n")
}

/// Stable, globally unique tool-call id for an engine step. Step indices
/// restart at 0 in every engine conversation while `tool_calls.id` is a global
/// primary key, so ids are namespaced by the conversation.
pub fn engine_call_id(engine: ExternalEngineKind, conversation_id: &str, step_index: usize) -> String {
    let short: String = conversation_id.chars().filter(|c| *c != '-').take(8).collect();
    if short.is_empty() {
        format!("{}-{step_index}", engine.binary_name())
    } else {
        format!("{}-{short}-{step_index}", engine.binary_name())
    }
}

fn children_from(info: Option<RawSubagentInfo>) -> Vec<ExternalChild> {
    info.map(|info| info.subagents)
        .unwrap_or_default()
        .into_iter()
        .map(|raw| ExternalChild {
            conversation_id: raw.conversation_id.filter(|id| !id.is_empty()),
            role: raw.role,
            type_name: raw.type_name,
            prompt: raw.initial_prompt,
        })
        .collect()
}

fn error_text(error: Option<serde_json::Value>, output: Option<String>) -> String {
    match error {
        Some(serde_json::Value::String(text)) if !text.is_empty() => text,
        Some(value) if !value.is_null() => value.to_string(),
        _ => output
            .filter(|text| !text.is_empty())
            .unwrap_or_else(|| "Step failed".to_string()),
    }
}

/// Parse a single line of NDJSON from `agy --output-format stream-json`.
pub fn parse_external_stream_line(line: &str) -> Option<ExternalEngineEvent> {
    let trimmed = line.trim();
    if trimmed.is_empty() {
        return None;
    }

    let parsed: RawEvent = serde_json::from_str(trimmed).ok()?;
    match parsed.event.as_deref().unwrap_or("") {
        "init" => Some(ExternalEngineEvent::Init {
            conversation_id: parsed.conversation_id,
        }),
        "step_update" => parse_step(parsed.step_update?),
        "result" => {
            let res = parsed.result?;
            let usage = res.usage.map(|u| TokenUsage {
                input_tokens: u.input_tokens.unwrap_or(0),
                output_tokens: u.output_tokens.unwrap_or(0),
                reasoning_tokens: u.thinking_tokens.unwrap_or(0),
                cache_read_tokens: u.cache_read_tokens.unwrap_or(0),
                cache_write_tokens: u.cache_write_tokens.unwrap_or(0),
                cost_nanos: 0,
                list_cost_nanos: 0,
                ..Default::default()
            });
            Some(ExternalEngineEvent::Result {
                response: res.response.unwrap_or_default(),
                status: res.status.unwrap_or_else(|| "SUCCESS".to_string()),
                usage,
            })
        }
        _ => None,
    }
}

fn parse_step(update: RawStepUpdate) -> Option<ExternalEngineEvent> {
    let step_type = update.step_type.as_deref().unwrap_or("");
    let state = update.state.as_deref().unwrap_or("");
    let step_index = update.step_index.unwrap_or(0);

    match step_type {
        "tool" => {
            let tool_name = update.tool_name.unwrap_or_else(|| "tool".to_string());
            let info = update.tool_info.unwrap_or(RawToolInfo {
                parameters: None,
                output: None,
            });
            match state {
                "ACTIVE" => Some(ExternalEngineEvent::ToolStarted {
                    step_index,
                    tool_name,
                    parameters: info.parameters.unwrap_or_else(|| serde_json::json!({})),
                }),
                "DONE" => Some(ExternalEngineEvent::ToolCompleted {
                    step_index,
                    tool_name,
                    output: info.output.unwrap_or_default(),
                    duration_seconds: update.duration_seconds,
                    parameters: info.parameters,
                }),
                "ERROR" | "CANCELED" | "CANCELLED" => Some(ExternalEngineEvent::ToolFailed {
                    step_index,
                    tool_name,
                    error: error_text(update.error, info.output),
                }),
                _ => None,
            }
        }
        "subagent" => {
            let tool_name = update.tool_name.unwrap_or_else(|| "invoke_subagent".to_string());
            let children = children_from(update.subagent_info);
            match state {
                "ACTIVE" => Some(ExternalEngineEvent::SubagentStarted {
                    step_index,
                    tool_name,
                    children,
                }),
                "DONE" => Some(ExternalEngineEvent::SubagentLaunched {
                    step_index,
                    tool_name,
                    children,
                    duration_seconds: update.duration_seconds,
                }),
                "ERROR" | "CANCELED" | "CANCELLED" => Some(ExternalEngineEvent::ToolFailed {
                    step_index,
                    tool_name,
                    error: error_text(update.error, None),
                }),
                _ => None,
            }
        }
        "system_message" if state == "DONE" => Some(ExternalEngineEvent::SystemMessage { step_index }),
        "agent_response" => {
            if let Some(thought) = update.thought.filter(|t| !t.is_empty()) {
                return Some(ExternalEngineEvent::ThinkingDelta { delta: thought });
            }
            update
                .text_delta
                .filter(|d| !d.is_empty())
                .map(|delta| ExternalEngineEvent::ContentDelta { delta })
        }
        _ => None,
    }
}

#[cfg(test)]
#[path = "external_stream_tests.rs"]
mod external_stream_tests;
