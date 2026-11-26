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
//! 4. Detects completion and publishes [`SystemEvent::SubagentCompleted`]:
//!    - deterministically from the child's own transcript: its latest step is
//!      a `PLANNER_RESPONSE` (status `DONE`) with no tool calls, no tool call
//!      is in flight and every background task it launched (`GENERIC`
//!      "running as a background task with task id: X") has been reported
//!      finished (`SYSTEM_MESSAGE` `[Message] sender=X ... finished`);
//!    - from the parent's transcript ("Subagent <id> has gone idle");
//!    - as a fallback, a child `send_message` followed by the child going
//!      quiet for [`MESSAGE_SETTLE`].
//!
//!    If the engine later wakes a completed child (e.g. a `send_message` from
//!    the parent), [`ExternalSubagentTracker::wake`] sets it back to `Running`
//!    and tails new steps appended after the wake.

use std::collections::{HashMap, HashSet};
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::PathBuf;
use std::time::{Duration, Instant};

use mahcode_core::{MessageId, Session, SessionId, SessionStatus, SystemEvent};

use crate::AppState;
use crate::antigravity_history::TranscriptStep;
use crate::antigravity_tasks::{is_restart_notice, parse_task_completions, parse_task_notice};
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

/// A report about an engine child found in a parent `SYSTEM_MESSAGE` step.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ParentNotice {
    /// "Subagent <id> has gone idle": the child finished its work.
    Idle { id: String, summary: String },
    /// `[Message] sender=<id> content=...`: a `send_message` from the child.
    /// It may be a progress update, so it does not end the child by itself.
    Message { id: String, content: String },
}

/// Every child idle notice and child `send_message` delivery in `content`.
pub fn parse_parent_notices(content: &str) -> Vec<ParentNotice> {
    let mut found = parse_idle_notices(content);
    found.extend(parse_message_notices(content));
    found
}

/// Text after `marker` in `segment`, without a trailing `</SYSTEM_MESSAGE>`.
fn field_text(segment: &str, marker: &str) -> String {
    segment
        .find(marker)
        .map(|i| segment[i + marker.len()..].trim())
        .unwrap_or("")
        .trim_end_matches("</SYSTEM_MESSAGE>")
        .trim()
        .to_string()
}

fn parse_idle_notices(content: &str) -> Vec<ParentNotice> {
    const MARKER: &str = "Subagent ";
    const IDLE: &str = " has gone idle.";
    let mut found = Vec::new();
    let mut rest = content;
    while let Some(start) = rest.find(MARKER) {
        let after = &rest[start + MARKER.len()..];
        let Some(end) = after.find(IDLE) else { break };
        let id = after[..end].trim();
        let tail = &after[end + IDLE.len()..];
        let segment = &tail[..tail.find(MARKER).unwrap_or(tail.len())];
        if uuid::Uuid::parse_str(id).is_ok() {
            let summary = field_text(segment, "most recent response:");
            found.push(ParentNotice::Idle { id: id.to_string(), summary });
        }
        rest = tail;
    }
    found
}

fn parse_message_notices(content: &str) -> Vec<ParentNotice> {
    const MSG_MARKER: &str = "[Message] ";
    const SENDER: &str = "sender=";
    let mut found = Vec::new();
    let mut rest = content;
    while let Some(start) = rest.find(MSG_MARKER) {
        let after = &rest[start + MSG_MARKER.len()..];
        let next = after.find(MSG_MARKER).unwrap_or(after.len());
        let segment = &after[..next];
        let sender = segment
            .find(SENDER)
            .and_then(|pos| segment[pos + SENDER.len()..].split_whitespace().next())
            .filter(|id| uuid::Uuid::parse_str(id).is_ok());
        if let Some(id) = sender {
            let content = field_text(segment, "content=");
            found.push(ParentNotice::Message { id: id.to_string(), content });
        }
        rest = &after[next..];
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
                images: Vec::new(),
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
    /// Latest `send_message` content from the child (summary candidate).
    last_message: Option<String>,
    /// When the latest `send_message` from the child was delivered.
    message_at: Option<Instant>,
    /// When the child's own transcript last grew (or it was registered).
    last_growth: Instant,
    /// Tool calls the child started (`PLANNER_RESPONSE`) whose result step
    /// (`GENERIC`) has not been written yet: a long tool run writes nothing,
    /// so the child must not settle while one is in flight.
    pending_tools: usize,
    /// Background tasks the child launched that have not reported finishing.
    open_tasks: HashSet<String>,
    /// Content of the latest step when it is a final `PLANNER_RESPONSE`
    /// (status `DONE`, no tool calls); `None` once any other step follows.
    final_response: Option<String>,
    /// `Message` argument of the child's latest `send_message` tool call.
    last_sent: Option<String>,
}

impl RunningChild {
    fn new(conversation_id: &str, transcript: Option<PathBuf>) -> Self {
        Self::with_tail(conversation_id, TranscriptTail::new(transcript))
    }

    /// Track an already-existing child from the current end of its transcript
    /// so earlier turns are not re-streamed.
    fn woken(conversation_id: &str, transcript: Option<PathBuf>) -> Self {
        Self::with_tail(conversation_id, TranscriptTail::at_end(transcript))
    }

    fn with_tail(conversation_id: &str, tail: TranscriptTail) -> Self {
        Self {
            conversation_id: conversation_id.to_string(),
            tail,
            message_id: MessageId::new(),
            last_message: None,
            message_at: None,
            last_growth: Instant::now(),
            pending_tools: 0,
            open_tasks: HashSet::new(),
            final_response: None,
            last_sent: None,
        }
    }

    /// Reset completion markers when the parent sends a new message to an
    /// already-running child so it does not settle on an older report.
    fn mark_woken(&mut self) {
        self.final_response = None;
        self.message_at = None;
        self.last_growth = Instant::now();
    }

    /// Stream new transcript steps as child events; `true` if any were read.
    fn stream(&mut self, state: &AppState, engine: ExternalEngineKind, child_id: SessionId) -> bool {
        let lines = self.tail.read_new_lines();
        if lines.is_empty() {
            return false;
        }
        self.last_growth = Instant::now();
        for line in lines {
            let Ok(step) = serde_json::from_str::<TranscriptStep>(&line) else { continue };
            self.track_step(&step);
            for event in child_step_events(engine, child_id, &self.conversation_id, &step, &mut self.message_id) {
                let _ = state.event_bus.publish(event);
            }
        }
        true
    }

    /// Update tool, background-task and final-response state from one step.
    fn track_step(&mut self, step: &TranscriptStep) {
        let content = step.content.as_deref().unwrap_or("");
        self.final_response = None;
        match step.step_type.as_deref() {
            Some("PLANNER_RESPONSE") => {
                let calls: Vec<_> = step.tool_calls.iter().flatten().collect();
                self.pending_tools = calls.len();
                for call in &calls {
                    let sent = call.args.get("Message").and_then(|m| m.as_str()).map(str::trim);
                    if let Some(sent) = sent.filter(|m| call.name == "send_message" && !m.is_empty()) {
                        self.last_sent = Some(sent.to_string());
                    }
                }
                if calls.is_empty() && step.status.as_deref() == Some("DONE") {
                    self.final_response = Some(content.trim().to_string());
                }
            }
            Some("GENERIC") => {
                self.pending_tools = self.pending_tools.saturating_sub(1);
                if let Some(task) = background_task_id(content) {
                    self.open_tasks.insert(task);
                }
            }
            Some("SYSTEM_MESSAGE") => {
                for done in parse_task_completions(content) {
                    self.open_tasks.remove(&done.full_task_id);
                }
                if is_restart_notice(content) {
                    self.open_tasks.clear();
                }
            }
            _ => {}
        }
    }

    /// The child's own transcript says it is done: final response, no tool
    /// call in flight, no background task still open.
    fn finished(&self) -> bool {
        self.final_response.is_some() && self.pending_tools == 0 && self.open_tasks.is_empty()
    }

    /// What the child reported to the parent: its own last `send_message`,
    /// else the `[Message]` delivery seen in the parent transcript.
    fn reported(&self) -> Option<String> {
        self.last_sent.clone().or_else(|| self.last_message.clone())
    }

    /// Completion summary: the report, else the final response text.
    fn summary(&self) -> Option<String> {
        self.reported()
            .or_else(|| self.final_response.clone().filter(|s| !s.is_empty()))
    }

    fn note_message(&mut self, content: String) {
        if !content.is_empty() {
            self.last_message = Some(content);
        }
        self.message_at = Some(Instant::now());
    }

    /// The child reported via `send_message`, has no tool call in flight nor
    /// open background task, and has been quiet for `settle` since then (no
    /// newer transcript growth): its work is done.
    fn settled(&self, settle: Duration) -> bool {
        self.pending_tools == 0
            && self.open_tasks.is_empty()
            && self.message_at
            .is_some_and(|at| at.max(self.last_growth).elapsed() >= settle)
    }
}

/// Quiet period after a child's `send_message` before it counts as done.
pub const MESSAGE_SETTLE: Duration = Duration::from_secs(15);

/// Per-turn registry of an external parent's running engine children.
pub struct ExternalSubagentTracker {
    engine: ExternalEngineKind,
    parent: SessionId,
    parent_tail: TranscriptTail,
    running: HashMap<SessionId, RunningChild>,
    /// Directory holding Antigravity conversations (`.../brain`).
    brain_root: Option<PathBuf>,
    /// Child quiet period after a `send_message` ([`MESSAGE_SETTLE`]).
    pub message_settle: Duration,
}

impl ExternalSubagentTracker {
    pub fn new(engine: ExternalEngineKind, parent: SessionId) -> Self {
        Self {
            engine,
            parent,
            parent_tail: TranscriptTail::default(),
            running: HashMap::new(),
            brain_root: default_brain_root(parent),
            message_settle: MESSAGE_SETTLE,
        }
    }

    /// Read transcripts from `root` instead of `~/.gemini/.../brain`.
    #[cfg(test)]
    pub fn set_brain_root(&mut self, root: PathBuf) {
        self.brain_root = Some(root);
    }

    pub fn has_running(&self) -> bool {
        !self.running.is_empty()
    }

    /// Point completion detection at the parent conversation's transcript,
    /// skipping notices that predate this turn.
    pub fn watch_parent(&mut self, conversation_id: &str) {
        if let Some(path) = self.transcript_path(conversation_id) {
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
            start_child_session(
                state,
                self.parent,
                child_id,
                child,
                model,
                Some((self.engine, conv)),
                (idx == 0).then_some(call_id),
            );
            let transcript = self.transcript_path(conv);
            self.running.insert(child_id, RunningChild::new(conv, transcript));
        }
    }

    /// Re-open live tracking for an existing child woken by a parent
    /// `send_message`. Returns `Some((child_id, previous_status))` when a
    /// previously idle/completed child was transitioned back to `Running`.
    pub fn wake(&mut self, state: &AppState, recipient: &str) -> Option<(SessionId, SessionStatus)> {
        let child_id = parse_child_id(recipient.trim())?;
        if child_id == self.parent {
            return None;
        }
        if let Some(child) = self.running.get_mut(&child_id) {
            child.mark_woken();
            return None;
        }
        match state.db.get_session(&child_id) {
            Ok(Some(record)) => {
                if record.parent_session_id != Some(self.parent) {
                    return None;
                }
                let prev_status = record.status;
                let conv_id = state
                    .db
                    .engine_binding(&child_id, self.engine.key())
                    .ok()
                    .flatten()
                    .map(|b| b.conversation_id)
                    .or_else(|| {
                        record
                            .inference_session_id
                            .as_deref()
                            .and_then(|id| id.strip_prefix("agy:"))
                            .map(str::to_string)
                    })
                    .unwrap_or_else(|| recipient.trim().to_string());
                let _ = state.db.update_session_status(&child_id, SessionStatus::Running);
                let _ = state.event_bus.publish(SystemEvent::SessionStatusChanged {
                    session_id: child_id,
                    status: SessionStatus::Running,
                });
                let transcript = self.transcript_path(&conv_id);
                self.running.insert(child_id, RunningChild::woken(&conv_id, transcript));
                Some((child_id, prev_status))
            }
            Ok(None) => {
                let conv_id = recipient.trim();
                let transcript = self.transcript_path(conv_id)?;
                if !transcript.exists() {
                    return None;
                }
                let child = ExternalChild {
                    conversation_id: Some(conv_id.to_string()),
                    ..Default::default()
                };
                start_child_session(
                    state,
                    self.parent,
                    child_id,
                    &child,
                    None,
                    Some((self.engine, conv_id)),
                    None,
                );
                self.running.insert(child_id, RunningChild::woken(conv_id, Some(transcript)));
                None
            }
            Err(_) => None,
        }
    }

    /// Revert an optimistic wake when the parent's `send_message` call failed.
    pub fn cancel_wake(&mut self, state: &AppState, child_id: SessionId, prev_status: SessionStatus) {
        if self.running.remove(&child_id).is_none() {
            return;
        }
        let _ = state.db.update_session_status(&child_id, prev_status);
        let _ = state.event_bus.publish(SystemEvent::SessionStatusChanged {
            session_id: child_id,
            status: prev_status,
        });
    }

    /// Stream new child steps, apply parent notices (an idle notice completes
    /// its child; a `send_message` only records it) and complete children
    /// whose transcript shows they finished, or that settled after reporting. Returns `true` when any transcript grew.
    pub fn poll(&mut self, state: &AppState) -> bool {
        let mut grew = false;
        for (child_id, child) in self.running.iter_mut() {
            grew |= child.stream(state, self.engine, *child_id);
        }
        grew |= self.apply_parent_notices(state);
        self.complete_settled(state);
        grew
    }

    /// Apply new parent `SYSTEM_MESSAGE` notices; `true` if the parent
    /// transcript grew.
    fn apply_parent_notices(&mut self, state: &AppState) -> bool {
        let lines = self.parent_tail.read_new_lines();
        let grew = !lines.is_empty();
        for line in lines {
            let Ok(step) = serde_json::from_str::<TranscriptStep>(&line) else { continue };
            if step.step_type.as_deref() != Some("SYSTEM_MESSAGE") {
                continue;
            }
            for notice in parse_parent_notices(step.content.as_deref().unwrap_or("")) {
                self.apply_notice(state, notice);
            }
        }
        grew
    }

    fn apply_notice(&mut self, state: &AppState, notice: ParentNotice) {
        match notice {
            ParentNotice::Idle { id, summary } => {
                let Some(child_id) = parse_child_id(&id) else { return };
                let fallback = self.running.get(&child_id).and_then(RunningChild::reported);
                let summary = Some(summary).filter(|s| !s.is_empty()).or(fallback);
                self.complete(state, child_id, true, summary);
            }
            ParentNotice::Message { id, content } => {
                if let Some(child) = parse_child_id(&id).and_then(|c| self.running.get_mut(&c)) {
                    child.note_message(content);
                }
            }
        }
    }

    /// Complete children that finished (immediately) or settled (fallback).
    fn complete_settled(&mut self, state: &AppState) {
        let done: Vec<(SessionId, Option<String>)> = self
            .running
            .iter()
            .filter(|(_, child)| child.finished() || child.settled(self.message_settle))
            .map(|(id, child)| (*id, child.summary()))
            .collect();
        for (id, summary) in done {
            self.complete(state, id, true, summary);
        }
    }

    /// Close every child still running (parent turn ended or was stopped).
    /// A child that already reported keeps its last message as summary.
    pub fn finish_all(&mut self, state: &AppState, success: bool, reason: Option<&str>) {
        self.poll(state);
        let ids: Vec<SessionId> = self.running.keys().copied().collect();
        for id in ids {
            let last = self.running.get(&id).and_then(RunningChild::reported);
            self.complete(state, id, success, last.or_else(|| reason.map(str::to_string)));
        }
    }

    fn complete(&mut self, state: &AppState, child_id: SessionId, success: bool, summary: Option<String>) {
        let Some(child) = self.running.remove(&child_id) else { return };
        let _ = crate::antigravity_history::sync_antigravity_history(&state.db, &child_id, &child.conversation_id);
        finish_child_session(state, self.parent, child_id, success, summary);
    }

    /// Untruncated transcript path to tail. The file may not exist yet when a
    /// child has just been launched; the tail simply reads nothing until it does.
    fn transcript_path(&self, conversation_id: &str) -> Option<PathBuf> {
        Some(
            self.brain_root
                .as_ref()?
                .join(conversation_id)
                .join(".system_generated/logs/transcript_full.jsonl"),
        )
    }
}

/// Task id announced by a "running as a background task" tool result.
fn background_task_id(content: &str) -> Option<String> {
    if !content.contains("running as a background task") {
        return None;
    }
    parse_task_notice(content).map(|n| n.full_task_id).filter(|id| id.contains('/'))
}

fn parse_child_id(id: &str) -> Option<SessionId> {
    uuid::Uuid::parse_str(id).ok().map(SessionId)
}

/// Persist an engine subagent as a running child session of `parent` and
/// announce it (`SubagentSpawned` + `Running`), linking it to `call_id`'s card.
pub fn start_child_session(
    state: &AppState,
    parent: SessionId,
    child_id: SessionId,
    child: &ExternalChild,
    model: Option<&str>,
    engine_conversation: Option<(ExternalEngineKind, &str)>,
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
    if let Some((engine, conv_id)) = engine_conversation {
        let _ = state.db.bind_engine_conversation(&child_id, engine.key(), conv_id);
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

/// `~/.gemini/antigravity-cli/brain`, where Antigravity keeps conversations.
#[cfg(not(test))]
fn default_brain_root(_parent: SessionId) -> Option<PathBuf> {
    home_brain_root()
}

/// Tests may point a parent session's turn at a temp brain directory
/// ([`TEST_BRAIN_ROOTS`]); everything else uses the real one.
#[cfg(test)]
fn default_brain_root(parent: SessionId) -> Option<PathBuf> {
    let roots = TEST_BRAIN_ROOTS.lock().expect("test brain roots lock poisoned");
    roots.get(&parent).cloned().or_else(home_brain_root)
}

/// Per-parent-session brain directory overrides for end-to-end tests.
#[cfg(test)]
pub static TEST_BRAIN_ROOTS: std::sync::LazyLock<std::sync::Mutex<HashMap<SessionId, PathBuf>>> =
    std::sync::LazyLock::new(Default::default);

fn home_brain_root() -> Option<PathBuf> {
    let home = std::env::var_os("HOME")?;
    Some(PathBuf::from(home).join(".gemini/antigravity-cli/brain"))
}

#[cfg(test)]
#[path = "external_subagents_tests.rs"]
mod external_subagents_tests;
