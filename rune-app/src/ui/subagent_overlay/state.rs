//! State, hydration, event buffering, 250 ms completion reload, and 4 s attached-session
//! polling for the read-only child overlay (`useChildSession.ts`).

use rune::{Tx, WakeKey};

use crate::model::child_event_log::event_session_id;
use crate::model::overview::types::Session;
use crate::model::subagent::{ChildLink, ChildStatus};
use crate::model::transcript::Transcript;
use crate::model::types::{Message, Page, Role, ToolCall};
use crate::model::wire::Event;
use crate::ui::state::{Chat, ChildKind, ChildRef, Request, State};
use crate::ui::transcript::rail::RailState;

const RELOAD_DELAY_SECS: f64 = 0.25;
const ATTACHED_POLL_SECS: f64 = 4.0;
const CHILD_OVERLAY_WAKE: WakeKey = WakeKey::new(0x6368_696c_646f_u64);

/// Live state for the currently displayed top of `State::child_stack`.
pub struct ChildOverlayState {
    pub session_id: String,
    pub seq: u64,
    pub chat: Chat,
    pub rail: RailState,
    pub record: Option<Session>,
    pub finished: Option<bool>,
    pub load_error: Option<String>,
    opened_at: u64,
    pub live_events: usize,
    pub reload_at: Option<f64>,
    pub poll_at: Option<f64>,
    reload_pending: bool,
}

impl ChildOverlayState {
    fn new(session_id: String, seq: u64, opened_at: u64) -> Self {
        Self {
            session_id,
            seq,
            chat: Chat::default(),
            rail: RailState::default(),
            record: None,
            finished: None,
            load_error: None,
            opened_at,
            live_events: 0,
            reload_at: None,
            poll_at: None,
            reload_pending: false,
        }
    }

    pub fn status(&self, fallback: Option<ChildStatus>) -> ChildStatus {
        child_status(self.record.as_ref(), self.finished, fallback)
    }
}

pub fn should_replay_log(messages: &[Message], session: Option<&Session>) -> bool {
    session.is_none_or(|s| s.status != "completed" && s.status != "faulted")
        && !messages.iter().any(|m| m.role == Role::Assistant)
}

pub fn child_status(
    record: Option<&Session>,
    finished: Option<bool>,
    fallback: Option<ChildStatus>,
) -> ChildStatus {
    if let Some(success) = finished {
        return if success {
            ChildStatus::Completed
        } else {
            ChildStatus::Failed
        };
    }
    match record.map(|r| r.status.as_str()) {
        Some("running") => ChildStatus::Running,
        Some("faulted") => ChildStatus::Failed,
        Some("completed" | "idle") => ChildStatus::Completed,
        _ => fallback.unwrap_or(ChildStatus::Unknown),
    }
}

pub fn elapsed_ms(record: Option<&Session>, status: ChildStatus, now_ms: i64) -> Option<i64> {
    let start = record
        .and_then(|r| chrono::DateTime::parse_from_rfc3339(&r.created_at).ok())
        .map(|dt| dt.timestamp_millis())?;
    let end = if status == ChildStatus::Running {
        now_ms
    } else {
        record
            .and_then(|r| r.status_changed_at.as_deref())
            .and_then(|s| chrono::DateTime::parse_from_rfc3339(s).ok())
            .map(|dt| dt.timestamp_millis())?
    };
    Some((end - start).max(0))
}

impl State {
    /// Opens a child/attached session from the main transcript (replaces any open stack).
    pub fn open_child_from_main(&mut self, child: ChildRef, tx: &mut Tx) {
        self.child_stack.clear();
        if let Some(parent) = self.chat_id() {
            self.child_log.register(&parent, &child.session_id);
        }
        self.child_stack.push(child);
        self.start_top_child_overlay(Some(tx));
    }

    /// Opens a nested child/attached session from `depth` in the overlay stack.
    pub fn open_child_at(&mut self, depth: usize, child: ChildRef, tx: &mut Tx) {
        let keep = (depth + 1).min(self.child_stack.len());
        self.child_stack.truncate(keep);
        if self
            .child_stack
            .last()
            .is_some_and(|top| top.session_id == child.session_id)
        {
            return;
        }
        if let Some(parent) = self.child_stack.last() {
            self.child_log
                .register(&parent.session_id, &child.session_id);
        }
        self.child_stack.push(child);
        self.start_top_child_overlay(Some(tx));
    }

    /// Pops the top overlay level and returns focus to the row that opened it.
    pub fn pop_child_overlay(&mut self, tx: &mut Tx) {
        let Some(popped) = self.child_stack.pop() else {
            return;
        };
        if self.child_stack.is_empty() {
            self.child_overlay = None;
            if let Some(opener) = popped.opener_key {
                tx.focus(opener, true);
            }
        } else {
            self.start_top_child_overlay(Some(tx));
        }
    }

    /// Closes the entire overlay stack (e.g. backdrop click, chat/tab/page/server switch).
    pub fn close_all_child_overlays(&mut self, tx: Option<&mut Tx>) {
        let opener = self.child_stack.first().and_then(|c| c.opener_key.clone());
        self.child_stack.clear();
        self.child_overlay = None;
        if let Some(tx) = tx
            && let Some(opener) = opener
        {
            tx.focus(opener, true);
        }
    }

    /// Retries loading the currently open child overlay after a failed fetch.
    pub fn retry_child_overlay(&mut self) {
        self.request_child_page(false);
    }

    fn request_child_page(&mut self, replace_only_when_persisted: bool) {
        let Some(overlay) = self.child_overlay.as_mut() else {
            return;
        };
        self.child_request_seq += 1;
        overlay.seq = self.child_request_seq;
        overlay.chat.loading = false;
        overlay.load_error = None;
        let session_id = overlay.session_id.clone();
        let seq = overlay.seq;
        self.ask(Request::ChildSession {
            session_id,
            generation: self.generation,
            seq,
            replace_only_when_persisted,
        });
    }

    /// Reloads the currently open child overlay (used on reconnect).
    pub(in crate::ui) fn reload_child_overlay(&mut self) {
        if self.child_stack.is_empty() {
            return;
        }
        if self.child_overlay.is_some() {
            self.retry_child_overlay();
        } else {
            self.start_top_child_overlay(None);
        }
    }

    /// Opens an attached session as the main page and closes the overlay stack.
    pub fn open_attached_session(&mut self, session_id: &str) {
        self.close_all_child_overlays(None);
        if self.overview.store.session(session_id).is_some() {
            self.open_managed(session_id);
        } else {
            self.open_unlisted(session_id);
            self.request(crate::model::overview::api::Want::Sessions);
        }
    }

    pub(in crate::ui) fn load_child_older(&mut self, session_id: &str) -> bool {
        let Some(overlay) = self
            .child_overlay
            .as_mut()
            .filter(|o| o.session_id == session_id)
        else {
            return false;
        };
        let chat = &mut overlay.chat;
        if chat.loading || chat.error.is_some() || !chat.transcript.has_more {
            return false;
        }
        let Some(before) = chat.transcript.oldest_id().map(str::to_owned) else {
            return false;
        };
        chat.loading = true;
        let seq = overlay.seq;
        self.ask(Request::ChildOlder {
            session_id: session_id.to_owned(),
            before,
            generation: self.generation,
            seq,
        });
        true
    }

    pub(in crate::ui) fn apply_child_older(
        &mut self,
        session_id: &str,
        generation: u64,
        seq: u64,
        result: Result<Page, String>,
    ) {
        let Some(overlay) = self.child_overlay.as_mut().filter(|o| {
            self.generation == generation && o.seq == seq && o.session_id == session_id
        }) else {
            return;
        };
        let chat = &mut overlay.chat;
        chat.loading = false;
        match result {
            Ok(page) => {
                chat.subagents_dirty = true;
                chat.transcript.prepend_older(page);
                chat.rebuild_rows(session_id, &self.bots, &self.outbox, &self.overview.store);
                register_transcript_children(&mut self.child_log, session_id, chat);
            }
            Err(error) => chat.error = Some(error),
        }
    }

    fn start_top_child_overlay(&mut self, tx: Option<&mut Tx>) {
        let Some(top) = self.child_stack.last().cloned() else {
            self.child_overlay = None;
            return;
        };
        let mut overlay =
            ChildOverlayState::new(top.session_id.clone(), 0, self.child_log.cursor());
        overlay.record = self.overview.store.session(&top.session_id).cloned();
        let running = overlay.status(top.status) == ChildStatus::Running;
        overlay.chat.running = running;
        self.child_overlay = Some(overlay);
        if let Some(tx) = tx {
            tx.focus("subagent-overlay-panel", false);
        }
        self.request_child_page(false);
        self.ask(Request::Processes {
            session_id: top.session_id,
        });
    }

    pub(in crate::ui) fn apply_child_reply(
        &mut self,
        session_id: String,
        generation: u64,
        seq: u64,
        replace_only_when_persisted: bool,
        result: Result<(Page, Option<Box<Session>>), String>,
    ) {
        if generation != self.generation {
            return;
        }
        let Some(overlay) = self.child_overlay.as_mut() else {
            return;
        };
        if overlay.session_id != session_id || overlay.seq != seq {
            return;
        }
        match result {
            Ok((page, session)) => {
                overlay.load_error = None;
                if let Some(sess) = session {
                    overlay.record = Some(*sess);
                }
                let persisted = page.messages.iter().any(|m| m.role == Role::Assistant);
                let fallback = self.child_stack.last().and_then(|c| c.status);
                let running = overlay.status(fallback) == ChildStatus::Running;
                if !replace_only_when_persisted || persisted {
                    overlay.chat.subagents_dirty = true;
                    if overlay.chat.loaded {
                        // An offline gap cannot be replayed. Keep the streamed step and
                        // merge the daemon's history until it supplies the finished answer.
                        overlay.chat.transcript.refresh(page, running || !persisted);
                    } else {
                        let replay_from =
                            if should_replay_log(&page.messages, overlay.record.as_ref()) {
                                0
                            } else {
                                overlay.opened_at
                            };
                        overlay.chat.transcript = Transcript::from_page(page);
                        let stored: std::collections::HashSet<_> = overlay
                            .chat
                            .transcript
                            .messages
                            .iter()
                            .filter(|m| m.role == Role::Assistant)
                            .map(|m| m.id.clone())
                            .collect();
                        for event in self.child_log.events_since(&session_id, replay_from) {
                            if matches!(event, Event::TokenDelta { message_id, .. }
                                | Event::ThinkingDelta { message_id, .. } if stored.contains(message_id))
                            {
                                continue;
                            }
                            apply_child_event(&mut overlay.chat, &session_id, event);
                        }
                        overlay.chat.loaded = true;
                    }
                }
                overlay.chat.running = running;
                overlay.chat.rebuild_rows(
                    &session_id,
                    &self.bots,
                    &self.outbox,
                    &self.overview.store,
                );
                register_transcript_children(&mut self.child_log, &session_id, &overlay.chat);
            }
            Err(err) => {
                overlay.load_error = Some(err);
            }
        }
    }

    pub(in crate::ui) fn handle_child_socket_event(&mut self, event: &Event) -> bool {
        self.child_log.record(event);
        let Some(overlay) = self.child_overlay.as_mut() else {
            return false;
        };
        let target_id = &overlay.session_id;

        if let Event::SubagentCompleted {
            child_session_id,
            success,
            ..
        } = event
            && child_session_id == target_id
        {
            overlay.finished = Some(*success);
            overlay.reload_pending = true;
        } else if let Event::SessionStatusChanged { session_id, status } = event
            && session_id == target_id
        {
            if status == "running" {
                overlay.finished = None;
            }
            if let Some(rec) = overlay.record.as_mut() {
                rec.status = status.clone();
            }
        } else if let Event::SessionStatusChanged { session_id, status } = event {
            return crate::ui::live::child_status::update(
                &mut overlay.chat,
                session_id,
                status,
                chrono::Utc::now().timestamp_millis(),
            );
        } else if event_session_id(event) == Some(target_id.as_str()) {
            overlay.live_events += 1;
        } else if !matches!(
            event,
            Event::SubagentSpawned {
                parent_session_id, ..
            } | Event::SubagentCompleted {
                parent_session_id, ..
            } if parent_session_id == target_id
        ) {
            return false;
        }

        if overlay.chat.loaded {
            apply_child_event(&mut overlay.chat, target_id, event);
        }
        let fallback = self.child_stack.last().and_then(|c| c.status);
        overlay.chat.running = overlay.status(fallback) == ChildStatus::Running;
        if !overlay.chat.running {
            overlay.chat.activity_retry = None;
            overlay.chat.retrying = None;
        }
        true
    }

    pub(in crate::ui) fn rebuild_child_overlay(&mut self) {
        if let Some(overlay) = self.child_overlay.as_mut() {
            let links_changed = overlay.chat.subagents_dirty;
            overlay.chat.rebuild_rows(
                &overlay.session_id,
                &self.bots,
                &self.outbox,
                &self.overview.store,
            );
            if links_changed {
                register_transcript_children(
                    &mut self.child_log,
                    &overlay.session_id,
                    &overlay.chat,
                );
            }
        }
    }

    pub(in crate::ui) fn poll_child_overlay(&mut self, clock: f64, tx: &mut Tx) -> bool {
        let Some(top) = self.child_stack.last().cloned() else {
            return false;
        };
        let Some(overlay) = self.child_overlay.as_mut() else {
            return false;
        };
        if std::mem::take(&mut overlay.reload_pending) {
            // The first frame after receipt supplies a fresh Rune clock.
            overlay.reload_at = Some(clock + RELOAD_DELAY_SECS);
        }
        let mut reload = false;
        let mut poll = false;

        if let Some(due) = overlay.reload_at {
            if clock >= due {
                overlay.reload_at = None;
                reload = true;
            } else {
                tx.wake_at_key(CHILD_OVERLAY_WAKE, due);
            }
        }

        let running = overlay.status(top.status) == ChildStatus::Running;
        if top.kind == ChildKind::Attached && running && overlay.live_events == 0 {
            let due = *overlay.poll_at.get_or_insert(clock + ATTACHED_POLL_SECS);
            if clock >= due {
                overlay.poll_at = Some(clock + ATTACHED_POLL_SECS);
                poll = true;
                tx.wake_at_key(CHILD_OVERLAY_WAKE, clock + ATTACHED_POLL_SECS);
            } else {
                tx.wake_at_key(CHILD_OVERLAY_WAKE, due);
            }
        } else {
            overlay.poll_at = None;
        }
        if reload || poll {
            self.request_child_page(reload && !poll);
        }
        reload || poll
    }
}

fn apply_child_event(chat: &mut Chat, target_id: &str, event: &Event) {
    let now_ms = chrono::Utc::now().timestamp_millis();
    if matches!(
        event,
        Event::ToolStarted { .. }
            | Event::ToolCompleted { .. }
            | Event::SubagentSpawned { .. }
            | Event::SubagentCompleted { .. }
            | Event::ProviderRetry { .. }
    ) {
        chat.subagents_dirty = true;
    }
    match event {
        Event::ThinkingDelta {
            session_id,
            message_id,
            delta,
        } if session_id == target_id => {
            chat.retrying = None;
            chat.activity_retry = None;
            chat.streaming_message_id = Some(message_id.clone());
            chat.turn_started_at_ms.get_or_insert(now_ms);
            chat.streaming_thinking_len += delta.len();
            let step = chat.transcript.step_mut(message_id, "");
            let thinking = step.thinking.get_or_insert_with(String::new);
            thinking.push_str(delta);
        }
        Event::TokenDelta {
            session_id,
            message_id,
            delta,
        } if session_id == target_id => {
            let step = chat.transcript.step_mut(message_id, "");
            step.content.push_str(delta);
            chat.retrying = None;
            chat.activity_retry = None;
            chat.streaming_message_id = Some(message_id.clone());
            chat.turn_started_at_ms.get_or_insert(now_ms);
            chat.streaming_content_len += delta.len();
        }
        Event::ProviderRetry {
            session_id,
            message_id,
            attempt,
            max_retries,
            error,
            retry_in_seconds,
        } if session_id == target_id => {
            if chat.transcript.contains(message_id) {
                let step = chat.transcript.step_mut(message_id, "");
                step.content.clear();
                step.thinking = None;
                step.tool_calls.clear();
            }
            chat.streaming_message_id = None;
            chat.streaming_content_len = 0;
            chat.streaming_thinking_len = 0;
            chat.activity_retry = Some((
                *attempt,
                *max_retries,
                *retry_in_seconds,
                error.clone(),
                now_ms,
            ));
            chat.retrying = Some(format!(
                "Retry {attempt} of {max_retries} in {retry_in_seconds} s: {error}"
            ));
        }
        Event::ProcessStarted {
            session_id,
            process,
        }
        | Event::ProcessFinished {
            session_id,
            process,
        } if session_id == target_id => {
            chat.record_process(
                process.tool_call_id.as_deref(),
                &process.status,
                process.exit_code,
            );
            crate::model::processes::upsert(&mut chat.processes, process.clone());
        }
        Event::ToolStarted {
            session_id,
            message_id,
            call_id,
            tool_name,
            arguments,
        } if session_id == target_id => {
            let step = chat.transcript.step_mut(message_id, "");
            if let Some(existing) = step.tool_calls.iter_mut().find(|c| c.id == *call_id) {
                if let Some(args) = arguments
                    && !args.is_null()
                {
                    existing.arguments = args.clone();
                }
            } else {
                step.tool_calls.push(ToolCall {
                    id: call_id.clone(),
                    tool_name: tool_name.clone(),
                    arguments: arguments.clone().unwrap_or(serde_json::Value::Null),
                    ..ToolCall::default()
                });
            }
        }
        Event::ToolCompleted {
            session_id,
            call_id,
            is_error,
            output,
            ..
        } if session_id == target_id => {
            chat.transcript
                .complete_tool(call_id, *is_error, output.as_deref());
        }
        Event::SubagentSpawned {
            parent_session_id,
            child_session_id,
            call_id,
            agent,
            model_id,
        } if parent_session_id == target_id => {
            let entry = chat
                .subagents
                .entry(child_session_id.clone())
                .or_insert_with(|| ChildLink {
                    session_id: child_session_id.clone(),
                    agent: None,
                    model: None,
                    status: ChildStatus::Running,
                    summary: None,
                    started_at_ms: Some(now_ms),
                    ended_at_ms: None,
                });
            if !agent.trim().is_empty() {
                entry.agent = Some(agent.clone());
            }
            if model_id.is_some() {
                entry.model = model_id.clone();
            }
            entry.status = ChildStatus::Running;
            if let Some(cid) = call_id {
                chat.subagent_calls
                    .insert(cid.clone(), child_session_id.clone());
                if let Some(call) = chat
                    .transcript
                    .messages
                    .iter_mut()
                    .rev()
                    .flat_map(|m| m.tool_calls.iter_mut())
                    .find(|c| c.id == *cid)
                {
                    call.child_session_id = Some(child_session_id.clone());
                }
            }
        }
        Event::SubagentCompleted {
            parent_session_id,
            child_session_id,
            success,
            summary,
        } if parent_session_id == target_id => {
            let entry = chat
                .subagents
                .entry(child_session_id.clone())
                .or_insert_with(|| ChildLink {
                    session_id: child_session_id.clone(),
                    agent: None,
                    model: None,
                    status: ChildStatus::Unknown,
                    summary: None,
                    started_at_ms: None,
                    ended_at_ms: None,
                });
            entry.status = if *success {
                ChildStatus::Completed
            } else {
                ChildStatus::Failed
            };
            if summary.is_some() {
                entry.summary = summary.clone();
            }
            entry.ended_at_ms = Some(now_ms);
        }
        _ => {}
    }
}

pub(in crate::ui) fn register_transcript_children(
    log: &mut crate::model::child_event_log::ChildEventLog,
    parent: &str,
    chat: &Chat,
) {
    if parent != log.root_session_id() && !log.knows(parent) {
        return;
    }
    for id in chat
        .resolved_subagents
        .values()
        .filter_map(|sub| sub.session_id.as_deref())
    {
        log.register(parent, id);
    }
    for call in chat.transcript.messages.iter().flat_map(|m| &m.tool_calls) {
        if crate::model::tool_label::is_create_session_tool(&call.tool_name)
            && let Some(child) =
                crate::model::attached_session::create_session_id(call.result.as_deref())
        {
            log.register(parent, &child);
        }
    }
}

impl State {
    pub(in crate::ui) fn register_listed_children(&mut self) {
        let sessions = self.overview.store.sessions().data.unwrap_or(&[]);
        // List order is independent of ancestry.
        loop {
            let mut changed = false;
            for session in sessions
                .iter()
                .filter(|session| !self.bots.iter().any(|bot| bot.session_id == session.id))
            {
                for parent in [&session.parent_session_id, &session.owner_session_id]
                    .into_iter()
                    .flatten()
                {
                    changed |= self.child_log.register(parent, &session.id);
                }
            }
            if !changed {
                break;
            }
        }
    }
}
