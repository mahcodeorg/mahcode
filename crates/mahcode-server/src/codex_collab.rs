//! Codex CLI multi-agent ("collab") support.
//!
//! Wire shape, verified against openai/codex `codex-rs/exec/src/exec_events.rs`
//! and `event_processor_with_jsonl_output.rs` (main @ 9f2b874, 2026-11-20):
//!
//! ```text
//! {"type":"item.started"|"item.completed","item":{"id":"item_3",
//!   "type":"collab_tool_call",
//!   "tool":"spawn_agent"|"send_input"|"wait"|"close_agent",
//!   "sender_thread_id":"…","receiver_thread_ids":["…"],
//!   "prompt":"…"|null,
//!   "agents_states":{"<thread id>":{"status":"running","message":null}},
//!   "status":"in_progress"|"completed"|"failed"}}
//! ```
//!
//! - `spawn_agent` starts with no receivers; its completion names the new
//!   child thread (a UUID) in `receiver_thread_ids` / `agents_states`.
//! - `wait` (also used for `resume_agent`) completes with the last known
//!   state of each awaited child; `completed` carries the child's final
//!   message, `errored` its error text.
//! - `close_agent` completes with the child's state *before* the close.
//!
//! Children are keyed by Codex thread id (not call id). `codex exec --json`
//! only streams the primary thread's items (`should_process_notification` in
//! `codex-rs/exec/src/lib.rs`), so a child session holds its prompt and its
//! final message only, never its own tool calls. Children from an earlier
//! `codex exec` process (waited on after a resume) are not tracked again.

use mahcode_core::SessionId;
use serde_json::{Value, json};

use crate::AppState;
use crate::external_events::TurnState;
use crate::external_inline_subagents::spawn_output;
use crate::external_stream::{CodexAgentState, ExternalChild, ExternalEngineEvent};

const CLOSED_REASON: &str = "Stopped: closed by the parent agent.";

fn str_field<'a>(value: &'a Value, key: &str) -> Option<&'a str> {
    value.get(key).and_then(Value::as_str)
}

fn receivers(item: &Value) -> Vec<String> {
    item.get("receiver_thread_ids")
        .and_then(Value::as_array)
        .map(|ids| ids.iter().filter_map(Value::as_str).map(str::to_string).collect())
        .unwrap_or_default()
}

/// `agents_states`, ordered like `receiver_thread_ids` (then the rest).
fn states(item: &Value, receivers: &[String]) -> Vec<CodexAgentState> {
    let Some(map) = item.get("agents_states").and_then(Value::as_object) else {
        return Vec::new();
    };
    let mut keys: Vec<&String> = receivers.iter().filter(|r| map.contains_key(*r)).collect();
    keys.extend(map.keys().filter(|k| !receivers.contains(k)));
    keys.into_iter()
        .map(|thread_id| CodexAgentState {
            thread_id: thread_id.clone(),
            status: str_field(&map[thread_id], "status").unwrap_or("").to_string(),
            message: str_field(&map[thread_id], "message").map(str::to_string),
        })
        .collect()
}

/// Short card label from the child's prompt (first line, 60 chars).
fn description(prompt: &str) -> String {
    let line = prompt.lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or("Codex agent");
    let mut short: String = line.chars().take(60).collect();
    if line.chars().count() > 60 {
        short.push('…');
    }
    short
}

fn states_text(states: &[CodexAgentState], fallback: &str) -> String {
    if states.is_empty() {
        return fallback.to_string();
    }
    states
        .iter()
        .map(|s| match s.message.as_deref().filter(|m| !m.is_empty()) {
            Some(message) => format!("{}: {}\n{message}", s.thread_id, s.status),
            None => format!("{}: {}", s.thread_id, s.status),
        })
        .collect::<Vec<_>>()
        .join("\n\n")
}

/// Events for one `collab_tool_call` item. The card of a `spawn_agent` call
/// is `Agent` (with `description`/`prompt`, like Claude's) so clients render
/// it as a subagent; the others keep their Codex tool names.
pub fn parse_collab(phase: &str, item: &Value) -> Vec<ExternalEngineEvent> {
    let id = str_field(item, "id").unwrap_or("item").to_string();
    let tool = str_field(item, "tool").unwrap_or("collab");
    let prompt = str_field(item, "prompt").map(str::to_string);
    let receivers = receivers(item);
    let (tool_name, parameters) = match tool {
        "spawn_agent" => {
            let text = prompt.clone().unwrap_or_default();
            ("Agent".to_string(), json!({ "description": description(&text), "prompt": text }))
        }
        other => {
            let mut args = json!({ "receiver_thread_ids": receivers });
            if let Some(p) = &prompt {
                args["prompt"] = json!(p);
            }
            (other.to_string(), args)
        }
    };
    let mut events = vec![ExternalEngineEvent::CallStarted { call_id: id.clone(), tool_name, parameters, scope: None }];
    if phase != "item.completed" {
        return events;
    }
    let failed = str_field(item, "status") == Some("failed");
    let states = states(item, &receivers);
    if tool == "spawn_agent" {
        let is_error = failed || receivers.is_empty();
        let output = if is_error {
            states_text(&states, "Codex could not spawn the agent.")
        } else {
            format!("Spawned Codex agent {}", receivers.join(", "))
        };
        events.push(ExternalEngineEvent::CodexAgentSpawned { call_id: id, thread_ids: receivers, prompt, output, is_error });
    } else {
        let output = states_text(&states, if failed { "failed" } else { "completed" });
        events.push(ExternalEngineEvent::CallFinished { call_id: id, output, is_error: failed, scope: None });
    }
    if !states.is_empty() {
        events.push(ExternalEngineEvent::CodexAgentsUpdated { states, closed: tool == "close_agent" });
    }
    events
}

/// Child session id: the Codex thread UUID itself, else a fresh id.
fn child_session_id(thread_id: &str) -> SessionId {
    uuid::Uuid::parse_str(thread_id).map(SessionId).unwrap_or_else(|_| SessionId::new())
}

impl TurnState {
    /// A `spawn_agent` call finished: start one child per thread and publish
    /// the card with the native spawned shape so clients link the child.
    pub(crate) fn codex_agent_spawned(
        &mut self,
        state: &AppState,
        call_id: String,
        thread_ids: Vec<String>,
        prompt: Option<String>,
        output: String,
        is_error: bool,
    ) {
        let session_id = self.session_id;
        let text = prompt.clone().unwrap_or_default();
        if !self.accum.tool_calls.iter().any(|t| t.id == call_id) {
            let args = json!({ "description": description(&text), "prompt": text });
            self.accum.tool_started(state, session_id, call_id.clone(), "Agent".into(), args);
        }
        let child = ExternalChild { conversation_id: None, role: Some(description(&text)), type_name: None, prompt };
        let mut first = None;
        for (idx, thread_id) in thread_ids.iter().enumerate() {
            let link = (idx == 0).then_some(call_id.as_str());
            let child_id = self.inline.spawn_keyed(state, thread_id, link, &child, child_session_id(thread_id));
            first.get_or_insert(child_id);
        }
        let output = match first {
            Some(child_id) => spawn_output(child_id, &output),
            None => output,
        };
        self.accum.tool_finished(state, session_id, call_id, "Agent".into(), output, is_error, None);
    }

    /// Apply reported child states: terminal ones finish their child (a
    /// completed child keeps its final message in its own transcript).
    pub(crate) fn codex_agents_updated(&mut self, state: &AppState, states: Vec<CodexAgentState>, closed: bool) {
        for agent in states {
            let message = agent.message.filter(|m| !m.trim().is_empty());
            let (success, summary) = match agent.status.as_str() {
                "completed" => (true, message),
                "errored" => (false, message.or_else(|| Some("Codex agent errored.".into()))),
                "not_found" => (false, Some("Codex agent not found.".into())),
                "interrupted" | "shutdown" => (false, message.or_else(|| Some(CLOSED_REASON.into()))),
                _ if closed => (false, Some(CLOSED_REASON.into())),
                _ => continue,
            };
            if self.inline.child_of(&agent.thread_id).is_none() {
                continue;
            }
            if success && let Some(text) = &summary {
                self.inline.content(state, &agent.thread_id, text.clone(), false);
            }
            self.inline.finish(state, &agent.thread_id, success, summary);
        }
    }
}
