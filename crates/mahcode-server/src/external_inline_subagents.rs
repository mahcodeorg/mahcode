//! Subagents whose activity the engine streams *inline* in the parent's
//! output (Claude Code `Agent`/`Task`): every child event carries the id of
//! the spawning tool call (`parent_tool_use_id`).
//!
//! Each spawning call becomes a real child session (same UX as native and
//! Antigravity children). Child text and tool calls are republished as live
//! child-session events and persisted per step. A child finishes when its
//! foreground tool result arrives, or — for background launches — when the
//! engine reports the task finished.

use std::collections::HashMap;

use mahcode_core::{SessionId, SystemEvent};

use crate::AppState;
use crate::external_stream::ExternalChild;
use crate::external_subagents::{finish_child_session, start_child_session};
use crate::external_turn::TurnAccum;

/// Engine reply to a background launch (the result arrives later).
const ASYNC_LAUNCH_PREFIX: &str = "Async agent launched";

struct InlineChild {
    child_id: SessionId,
    accum: TurnAccum,
    background: bool,
}

/// Running inline children of one parent session, keyed by spawning call id.
pub struct InlineSubagents {
    parent: SessionId,
    children: HashMap<String, InlineChild>,
}

/// Child description from the spawning tool's input.
pub fn child_from_input(input: &serde_json::Value) -> ExternalChild {
    let text = |key: &str| input.get(key).and_then(serde_json::Value::as_str).map(str::to_string);
    ExternalChild {
        conversation_id: None,
        role: text("description"),
        type_name: text("subagent_type"),
        prompt: text("prompt"),
    }
}

/// Card output for a spawning call: shaped like a native background spawn so
/// every client links the card to the child, with the engine's text kept.
pub fn spawn_output(child_id: SessionId, report: &str) -> String {
    serde_json::json!({
        "status": "spawned",
        "mode": "background",
        "child_session_id": child_id.to_string(),
        "report": report,
    })
    .to_string()
}

impl InlineSubagents {
    pub fn new(parent: SessionId) -> Self {
        Self { parent, children: HashMap::new() }
    }

    pub fn has_running(&self) -> bool {
        !self.children.is_empty()
    }

    pub fn child_of(&self, call_id: &str) -> Option<SessionId> {
        self.children.get(call_id).map(|c| c.child_id)
    }

    /// Create the child session for spawning call `call_id`.
    pub fn spawn(&mut self, state: &AppState, call_id: &str, input: &serde_json::Value, model: Option<&str>) -> SessionId {
        if let Some(existing) = self.child_of(call_id) {
            return existing;
        }
        let child_id = SessionId::new();
        start_child_session(state, self.parent, child_id, &child_from_input(input), model, None, Some(call_id));
        self.children.insert(
            call_id.to_string(),
            InlineChild { child_id, accum: TurnAccum::default(), background: false },
        );
        child_id
    }

    /// The child runs in the background; its tool result is only a receipt.
    pub fn mark_background(&mut self, call_id: &str) {
        if let Some(child) = self.children.get_mut(call_id) {
            child.background = true;
        }
    }

    /// Tool result of a spawning call. Returns the card output to publish,
    /// and finishes the child unless it continues in the background.
    pub fn spawn_result(&mut self, state: &AppState, call_id: &str, output: &str, is_error: bool) -> Option<String> {
        let child = self.children.get_mut(call_id)?;
        let child_id = child.child_id;
        if output.trim_start().starts_with(ASYNC_LAUNCH_PREFIX) {
            child.background = true;
        }
        if is_error || !child.background {
            self.finish(state, call_id, !is_error, Some(output.to_string()));
        }
        Some(spawn_output(child_id, output))
    }

    pub fn content(&mut self, state: &AppState, scope: &str, delta: String, thinking: bool) {
        let Some(child) = self.children.get_mut(scope) else { return };
        child.accum.split_after_tools(state, child.child_id, &delta);
        let session_id = child.child_id;
        let message_id = child.accum.message_id;
        let event = if thinking {
            child.accum.thinking.push_str(&delta);
            SystemEvent::ThinkingDelta { session_id, message_id, delta }
        } else {
            child.accum.content.push_str(&delta);
            SystemEvent::TokenDelta { session_id, message_id, delta }
        };
        let _ = state.event_bus.publish(event);
    }

    pub fn tool_started(&mut self, state: &AppState, scope: &str, call_id: String, tool_name: String, parameters: serde_json::Value) {
        if let Some(child) = self.children.get_mut(scope) {
            child.accum.tool_started(state, child.child_id, call_id, tool_name, parameters);
        }
    }

    pub fn tool_finished(&mut self, state: &AppState, scope: &str, call_id: String, output: String, is_error: bool) {
        if let Some(child) = self.children.get_mut(scope) {
            let name = child
                .accum
                .tool_calls
                .iter()
                .find(|t| t.id == call_id)
                .map(|t| t.name.clone())
                .unwrap_or_else(|| "tool".into());
            child.accum.tool_finished(state, child.child_id, call_id, name, output, is_error, None);
        }
    }

    /// Persist the child's last step and report it finished.
    pub fn finish(&mut self, state: &AppState, call_id: &str, success: bool, summary: Option<String>) {
        let Some(mut child) = self.children.remove(call_id) else { return };
        child.accum.flush(state, child.child_id);
        finish_child_session(state, self.parent, child.child_id, success, summary);
    }

    /// Close every child still running (parent cancelled or engine exited).
    pub fn finish_all(&mut self, state: &AppState, success: bool, reason: Option<&str>) {
        let ids: Vec<String> = self.children.keys().cloned().collect();
        for id in ids {
            self.finish(state, &id, success, reason.map(str::to_string));
        }
    }
}

#[cfg(test)]
#[path = "external_inline_subagents_tests.rs"]
mod external_inline_subagents_tests;
