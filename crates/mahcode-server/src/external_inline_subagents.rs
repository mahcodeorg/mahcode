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
use crate::claude_stream::is_claude_subagent_tool;
use crate::external_stream::ExternalChild;
use crate::external_subagents::{finish_child_session, start_child_session};
use crate::external_turn::TurnAccum;

/// Engine reply to a background launch (the result arrives later).
const ASYNC_LAUNCH_PREFIX: &str = "Async agent launched";

struct InlineChild {
    child_id: SessionId,
    /// Session the child reports to: the root session, or the child session
    /// whose own `Agent`/`Task` call spawned it (nested subagent).
    parent: SessionId,
    accum: TurnAccum,
    background: bool,
    /// Engine task id of a background launch (`task_started.task_id`).
    task_id: Option<String>,
}

/// Running inline children of one parent session, keyed by spawning call id.
/// Nested children (spawned inside a child) live in the same map: every
/// engine event names its spawning call id directly as its scope.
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
        self.spawn_under(state, self.parent, call_id, input, model)
    }

    fn spawn_under(
        &mut self,
        state: &AppState,
        parent: SessionId,
        call_id: &str,
        input: &serde_json::Value,
        model: Option<&str>,
    ) -> SessionId {
        if let Some(existing) = self.child_of(call_id) {
            return existing;
        }
        let child_id = SessionId::new();
        start_child_session(state, parent, child_id, &child_from_input(input), model, None, Some(call_id));
        let background = input.get("run_in_background").and_then(serde_json::Value::as_bool).unwrap_or(false);
        self.children.insert(
            call_id.to_string(),
            InlineChild { child_id, parent, accum: TurnAccum::default(), background, task_id: None },
        );
        child_id
    }

    /// Create a child for an engine that names its children itself (`key`,
    /// e.g. a Codex thread id) rather than by the spawning call; `call_id`
    /// links the child to its card. The child runs in the background until
    /// [`Self::finish`] with the same `key`.
    pub fn spawn_keyed(
        &mut self,
        state: &AppState,
        key: &str,
        call_id: Option<&str>,
        child: &ExternalChild,
        child_id: SessionId,
    ) -> SessionId {
        if let Some(existing) = self.child_of(key) {
            return existing;
        }
        start_child_session(state, self.parent, child_id, child, None, None, call_id);
        let accum = TurnAccum::default();
        self.children.insert(key.to_string(), InlineChild { child_id, parent: self.parent, accum, background: true, task_id: None });
        child_id
    }

    /// Record the engine task id (`task_started.task_id`) of the child.
    /// The engine raises task events for foreground children too, so this
    /// does not decide background mode: the spawn input or the receipt does.
    pub fn set_task_id(&mut self, call_id: &str, task_id: Option<String>) {
        if let Some(child) = self.children.get_mut(call_id)
            && task_id.is_some()
        {
            child.task_id = task_id;
        }
    }

    /// `true` when `call_id` is a running child that continues in the background.
    pub fn is_background(&self, call_id: &str) -> bool {
        self.children.get(call_id).is_some_and(|c| c.background)
    }

    /// `true` when `call_id` is a running background child of the root
    /// session itself: its end makes the engine start a wake turn.
    pub fn is_background_root_child(&self, call_id: &str) -> bool {
        self.children.get(call_id).is_some_and(|c| c.background && c.parent == self.parent)
    }

    /// Fallback for a lost `task_notification`: finish every background
    /// child whose known task id is no longer in the engine's live list.
    pub fn reconcile_background(&mut self, state: &AppState, live_task_ids: &[String]) {
        let ended: Vec<String> = self
            .children
            .iter()
            .filter(|(_, c)| c.background)
            .filter(|(_, c)| c.task_id.as_ref().is_some_and(|t| !live_task_ids.contains(t)))
            .map(|(call_id, _)| call_id.clone())
            .collect();
        for call_id in ended {
            self.finish(state, &call_id, true, None);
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

    /// A tool call inside child `scope`. A subagent tool also spawns a
    /// nested child session under that child.
    pub fn tool_started(&mut self, state: &AppState, scope: &str, call_id: String, tool_name: String, parameters: serde_json::Value) {
        let Some(child) = self.children.get_mut(scope) else { return };
        let child_id = child.child_id;
        let spawns = is_claude_subagent_tool(&tool_name);
        child.accum.tool_started(state, child_id, call_id.clone(), tool_name, parameters.clone());
        if spawns {
            self.spawn_under(state, child_id, &call_id, &parameters, None);
        }
    }

    /// A tool result inside child `scope`; the result of a nested spawning
    /// call finishes (or backgrounds) the nested child like `spawn_result`.
    pub fn tool_finished(&mut self, state: &AppState, scope: &str, call_id: String, output: String, is_error: bool) {
        if !self.children.contains_key(scope) {
            return;
        }
        let output = self.spawn_result(state, &call_id, &output, is_error).unwrap_or(output);
        let Some(child) = self.children.get_mut(scope) else { return };
        let name = child
            .accum
            .tool_calls
            .iter()
            .find(|t| t.id == call_id)
            .map(|t| t.name.clone())
            .unwrap_or_else(|| "tool".into());
        child.accum.tool_finished(state, child.child_id, call_id, name, output, is_error, None);
    }

    /// Persist the child's last step and report it finished.
    pub fn finish(&mut self, state: &AppState, call_id: &str, success: bool, summary: Option<String>) {
        let Some(mut child) = self.children.remove(call_id) else { return };
        child.accum.flush(state, child.child_id);
        finish_child_session(state, child.parent, child.child_id, success, summary);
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
