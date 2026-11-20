//! Live tracking of subagents launched *inside* an external engine
//! (Antigravity `invoke_subagent`).
//!
//! The engine runs children in its own process and only streams the parent
//! conversation. To give these children the same UX as native subagents the
//! tracker:
//! 1. Persists each child as a real mahcode child session (parent link,
//!    `agy:<conversation>` external id), so sidebar, WebSocket routing,
//!    history sync and the read-only overlay work unchanged.
//! 2. Publishes [`SystemEvent::SubagentSpawned`] / `SessionStatusChanged`.
//! 3. Tails each running child's on-disk transcript and republishes its steps
//!    as live child-session events (tool cards, content, thinking).
//! 4. Detects completion from the parent's transcript ("Subagent <id> has
//!    gone idle") and publishes [`SystemEvent::SubagentCompleted`].

use std::collections::HashMap;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::PathBuf;

use mahcode_core::{MessageId, Session, SessionId, SessionStatus, SystemEvent};

use crate::AppState;
use crate::antigravity_history::TranscriptStep;
use crate::dispatch_external::ExternalEngineKind;
use crate::external_stream::{ExternalChild, engine_call_id};

/// Incremental reader of an append-only NDJSON file.
#[derive(Debug, Default)]
pub struct TranscriptTail {
    path: Option<PathBuf>,
    offset: u64,
    partial: String,
}

impl TranscriptTail {
    pub fn new(path: Option<PathBuf>) -> Self {
        Self { path, offset: 0, partial: String::new() }
    }

    /// Start reading from the current end of the file (skip history).
    pub fn at_end(path: Option<PathBuf>) -> Self {
        let offset = path
            .as_ref()
            .and_then(|p| std::fs::metadata(p).ok())
            .map(|m| m.len())
            .unwrap_or(0);
        Self { path, offset, partial: String::new() }
    }

    /// Complete lines appended since the previous call.
    pub fn read_new_lines(&mut self) -> Vec<String> {
        let Some(path) = self.path.as_ref() else { return Vec::new() };
        let Ok(mut file) = File::open(path) else { return Vec::new() };
        let len = file.metadata().map(|m| m.len()).unwrap_or(0);
        if len < self.offset {
            // Truncated or rewritten: start over.
            self.offset = 0;
            self.partial.clear();
        }
        if len == self.offset || file.seek(SeekFrom::Start(self.offset)).is_err() {
            return Vec::new();
        }
        let mut bytes = Vec::new();
        if file.read_to_end(&mut bytes).is_err() {
            return Vec::new();
        }
        self.offset += bytes.len() as u64;
        self.partial.push_str(&String::from_utf8_lossy(&bytes));
        let mut lines = Vec::new();
        while let Some(pos) = self.partial.find('\n') {
            let line: String = self.partial.drain(..=pos).collect();
            let line = line.trim();
            if !line.is_empty() {
                lines.push(line.to_string());
            }
        }
        lines
    }
}

/// `(child conversation id, last response)` from an engine idle notice or
/// inter-agent `send_message` delivery in the parent transcript.
pub fn parse_idle_notice(content: &str) -> Vec<(String, String)> {
    const MARKER: &str = "Subagent ";
    const IDLE: &str = " has gone idle.";
    const RESPONSE: &str = "most recent response:";
    const MSG_MARKER: &str = "[Message] ";
    const SENDER: &str = "sender=";
    const MSG_CONTENT: &str = "content=";
    let mut found = Vec::new();
    let mut rest = content;
    while let Some(start) = rest.find(MARKER) {
        let after = &rest[start + MARKER.len()..];
        let Some(end) = after.find(IDLE) else { break };
        let id = after[..end].trim();
        let tail = &after[end + IDLE.len()..];
        let next = tail.find(MARKER).unwrap_or(tail.len());
        let segment = &tail[..next];
        let summary = segment
            .find(RESPONSE)
            .map(|i| segment[i + RESPONSE.len()..].trim())
            .unwrap_or("")
            .trim_end_matches("</SYSTEM_MESSAGE>")
            .trim()
            .to_string();
        if uuid::Uuid::parse_str(id).is_ok() {
            found.push((id.to_string(), summary));
        }
        rest = tail;
    }
    let mut msg_rest = content;
    while let Some(start) = msg_rest.find(MSG_MARKER) {
        let after = &msg_rest[start + MSG_MARKER.len()..];
        let next = after.find(MSG_MARKER).unwrap_or(after.len());
        let segment = &after[..next];
        if let Some(sender_pos) = segment.find(SENDER) {
            let after_sender = &segment[sender_pos + SENDER.len()..];
            let id = after_sender.split_whitespace().next().unwrap_or("");
            if uuid::Uuid::parse_str(id).is_ok() {
                let summary = segment
                    .find(MSG_CONTENT)
                    .map(|i| segment[i + MSG_CONTENT.len()..].trim())
                    .unwrap_or("")
                    .trim_end_matches("</SYSTEM_MESSAGE>")
                    .trim()
                    .to_string();
                found.push((id.to_string(), summary));
            }
        }
        msg_rest = &after[next..];
    }
    found
}

/// Translate one child transcript step into live events for the child view.
/// `message_id` is the current assistant message of the child, replaced on
/// every model response.
pub fn child_step_events(
    engine: ExternalEngineKind,
    child: SessionId,
    conversation_id: &str,
    step: &TranscriptStep,
    message_id: &mut MessageId,
) -> Vec<SystemEvent> {
    let mut events = Vec::new();
    match step.step_type.as_deref().unwrap_or("") {
        "PLANNER_RESPONSE" => {
            *message_id = MessageId::new();
            if let Some(thinking) = step.thinking.as_ref().filter(|t| !t.is_empty()) {
                events.push(SystemEvent::ThinkingDelta {
                    session_id: child,
                    message_id: *message_id,
                    delta: thinking.clone(),
                });
            }
            if let Some(content) = step.content.as_ref().filter(|c| !c.is_empty()) {
                events.push(SystemEvent::TokenDelta {
                    session_id: child,
                    message_id: *message_id,
                    delta: content.clone(),
                });
            }
            for (idx, call) in step.tool_calls.iter().flatten().enumerate() {
                events.push(SystemEvent::ToolStarted {
                    session_id: child,
                    message_id: *message_id,
                    call_id: engine_call_id(engine, conversation_id, step.step_index + 1 + idx),
                    tool_name: call.name.clone(),
                    arguments: Some(call.args.clone()),
                });
            }
        }
        "GENERIC" => {
            events.push(SystemEvent::ToolCompleted {
                session_id: child,
                message_id: *message_id,
                call_id: engine_call_id(engine, conversation_id, step.step_index),
                is_error: step.status.as_deref() == Some("ERROR"),
                output: step.content.clone(),
            });
        }
        _ => {}
    }
    events
}

struct RunningChild {
    conversation_id: String,
    tail: TranscriptTail,
    message_id: MessageId,
}

/// Per-turn registry of an external parent's running engine children.
pub struct ExternalSubagentTracker {
    engine: ExternalEngineKind,
    parent: SessionId,
    parent_tail: TranscriptTail,
    running: HashMap<SessionId, RunningChild>,
}

impl ExternalSubagentTracker {
    pub fn new(engine: ExternalEngineKind, parent: SessionId) -> Self {
        Self {
            engine,
            parent,
            parent_tail: TranscriptTail::default(),
            running: HashMap::new(),
        }
    }

    pub fn has_running(&self) -> bool {
        !self.running.is_empty()
    }

    /// Point completion detection at the parent conversation's transcript,
    /// skipping notices that predate this turn.
    pub fn watch_parent(&mut self, conversation_id: &str) {
        if let Some(path) = transcript_path_for_tail(conversation_id) {
            self.watch_parent_at(path);
        }
    }

    /// Watch an explicit parent transcript file (from its current end).
    pub fn watch_parent_at(&mut self, path: PathBuf) {
        if self.parent_tail.path.is_none() {
            self.parent_tail = TranscriptTail::at_end(Some(path));
        }
    }

    /// Register launched children: persist child sessions and announce them.
    pub fn register(&mut self, state: &AppState, call_id: &str, children: &[ExternalChild], model: Option<&str>) {
        for (idx, child) in children.iter().enumerate() {
            let Some(conv) = child.conversation_id.as_deref() else { continue };
            let Ok(uuid) = uuid::Uuid::parse_str(conv) else { continue };
            let child_id = SessionId(uuid);
            if self.running.contains_key(&child_id) {
                continue;
            }
            let external_id = format!("{}{conv}", self.engine.prefix());
            start_child_session(state, self.parent, child_id, child, model, Some(&external_id), (idx == 0).then_some(call_id));
            self.running.insert(
                child_id,
                RunningChild {
                    conversation_id: conv.to_string(),
                    tail: TranscriptTail::new(transcript_path_for_tail(conv)),
                    message_id: MessageId::new(),
                },
            );
        }
    }

    /// Stream new child steps and complete children the parent reports idle
    /// or that deliver a `send_message` report to the parent.
    pub fn poll(&mut self, state: &AppState) {
        for (child_id, child) in self.running.iter_mut() {
            for line in child.tail.read_new_lines() {
                let Ok(step) = serde_json::from_str::<TranscriptStep>(&line) else { continue };
                for event in child_step_events(self.engine, *child_id, &child.conversation_id, &step, &mut child.message_id) {
                    let _ = state.event_bus.publish(event);
                }
            }
        }
        for line in self.parent_tail.read_new_lines() {
            let Ok(step) = serde_json::from_str::<TranscriptStep>(&line) else { continue };
            if step.step_type.as_deref() != Some("SYSTEM_MESSAGE") {
                continue;
            }
            for (conv, summary) in parse_idle_notice(step.content.as_deref().unwrap_or("")) {
                if let Ok(uuid) = uuid::Uuid::parse_str(&conv) {
                    self.complete(state, SessionId(uuid), true, Some(summary));
                }
            }
        }
    }

    /// Close every child still running (parent turn ended or was stopped).
    pub fn finish_all(&mut self, state: &AppState, success: bool, reason: Option<&str>) {
        self.poll(state);
        let ids: Vec<SessionId> = self.running.keys().copied().collect();
        for id in ids {
            self.complete(state, id, success, reason.map(str::to_string));
        }
    }

    fn complete(&mut self, state: &AppState, child_id: SessionId, success: bool, summary: Option<String>) {
        let Some(child) = self.running.remove(&child_id) else { return };
        let _ = crate::antigravity_history::sync_antigravity_history(&state.db, &child_id, &child.conversation_id);
        finish_child_session(state, self.parent, child_id, success, summary);
    }
}

/// Persist an engine subagent as a running child session of `parent` and
/// announce it (`SubagentSpawned` + `Running`), linking it to `call_id`'s card.
pub fn start_child_session(
    state: &AppState,
    parent: SessionId,
    child_id: SessionId,
    child: &ExternalChild,
    model: Option<&str>,
    external_id: Option<&str>,
    call_id: Option<&str>,
) {
    let mut session = Session::new(child.type_name.clone().unwrap_or_else(|| "subagent".into()), "", Some(parent));
    session.id = child_id;
    session.title = Some(child.label());
    let prompt = child.prompt.as_deref().map(str::trim).unwrap_or("");
    let stored = if prompt.is_empty() {
        state.db.store_background_child_session(&session, model)
    } else {
        state.db.store_background_child_session_with_prompt(&session, model, prompt)
    };
    if let Err(error) = stored {
        tracing::warn!(%child_id, %error, "failed to persist external subagent session");
    }
    if let Some(external_id) = external_id {
        let _ = state.db.update_session_opencode_id(&child_id, external_id);
    }
    let _ = state.event_bus.publish(SystemEvent::SubagentSpawned {
        parent_session_id: parent,
        child_session_id: child_id,
        call_id: call_id.map(str::to_string),
        agent: child.label(),
        model_id: model.map(str::to_string),
    });
    let _ = state.event_bus.publish(SystemEvent::SessionStatusChanged {
        session_id: child_id,
        status: SessionStatus::Running,
    });
}

/// Mark an engine subagent child finished and notify the parent view.
pub fn finish_child_session(state: &AppState, parent: SessionId, child_id: SessionId, success: bool, summary: Option<String>) {
    let status = if success { SessionStatus::Completed } else { SessionStatus::Faulted };
    let outcome = if success { "completed" } else { "stopped" };
    let _ = state.db.finish_session_run(&child_id, status, outcome);
    let _ = state.event_bus.publish(SystemEvent::SessionStatusChanged { session_id: child_id, status });
    let _ = state.event_bus.publish(SystemEvent::SubagentCompleted {
        parent_session_id: parent,
        child_session_id: child_id,
        success,
        summary: summary.filter(|s| !s.is_empty()),
    });
}

/// Untruncated transcript path to tail. The file may not exist yet when a
/// child has just been launched; the tail simply reads nothing until it does.
fn transcript_path_for_tail(conversation_id: &str) -> Option<PathBuf> {
    let home = std::env::var_os("HOME")?;
    Some(
        PathBuf::from(home)
            .join(".gemini/antigravity-cli/brain")
            .join(conversation_id)
            .join(".system_generated/logs/transcript_full.jsonl"),
    )
}

#[cfg(test)]
#[path = "external_subagents_tests.rs"]
mod external_subagents_tests;
