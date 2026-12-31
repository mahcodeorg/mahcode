//! State, hydration, event buffering, 250 ms completion reload, and 4 s attached-session
//! polling for the read-only child overlay (`useChildSession.ts`).

use rune::Tx;

use super::events::{apply_child_event, register_transcript_children};
use crate::model::overview::types::Session;
use crate::model::subagent::ChildStatus;
use crate::model::transcript::Transcript;
use crate::model::types::{Message, Page, Role};
use crate::model::wire::Event;
use crate::ui::state::{Chat, ChildRef, Request, State};
use crate::ui::transcript::rail::RailState;

/// The view retained while a connection to the same server is being replaced.
pub(in crate::ui) struct Reconnect {
    root: String,
    stack: Vec<ChildRef>,
    log: crate::model::child_event_log::ChildEventLog,
}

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
    pub(super) status_during_read: bool,
    pub reload_at: Option<f64>,
    pub poll_at: Option<f64>,
    pub(super) completed_at: Option<std::time::Instant>,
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
            status_during_read: false,
            reload_at: None,
            poll_at: None,
            completed_at: None,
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
        self.reopen_child = None;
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

    pub(super) fn request_child_page(&mut self, replace_only_when_persisted: bool) {
        let Some(overlay) = self.child_overlay.as_mut() else {
            return;
        };
        self.child_request_seq += 1;
        overlay.seq = self.child_request_seq;
        overlay.chat.loading = false;
        overlay.load_error = None;
        overlay.status_during_read = false;
        let session_id = overlay.session_id.clone();
        let seq = overlay.seq;
        self.ask(Request::ChildSession {
            session_id,
            generation: self.generation,
            seq,
            replace_only_when_persisted,
        });
    }

    pub(in crate::ui) fn take_child_reconnect(&mut self) -> Option<Reconnect> {
        if self.child_stack.is_empty() {
            return self.reopen_child.take();
        }
        let root = self.chat_id()?;
        Some(Reconnect {
            root,
            stack: std::mem::take(&mut self.child_stack),
            log: std::mem::take(&mut self.child_log),
        })
    }

    pub(in crate::ui) fn reopen_child_when_ready(&mut self) {
        let Some(saved) = &self.reopen_child else {
            return;
        };
        if self.reopen_managed.is_some() || self.chat_id().as_deref() != Some(&saved.root) {
            return;
        }
        if let Some(saved) = self.reopen_child.take() {
            self.child_log = saved.log;
            self.child_stack = saved.stack;
            self.start_top_child_overlay(None);
        }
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
                if let Some(mut session) = session {
                    if overlay.status_during_read
                        && let Some(live) = &overlay.record
                    {
                        session.status.clone_from(&live.status);
                        session
                            .status_changed_at
                            .clone_from(&live.status_changed_at);
                    }
                    overlay.record = Some(*session);
                }
                let persisted = page.messages.iter().any(|m| m.role == Role::Assistant);
                let fallback = self.child_stack.last().and_then(|c| c.status);
                let running = overlay.status(fallback) == ChildStatus::Running;
                overlay.chat.running = running;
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
                overlay.chat.rebuild_rows(
                    &session_id,
                    &self.bots,
                    &self.outbox,
                    &self.overview.store,
                );
                register_transcript_children(&mut self.child_log, &session_id, &overlay.chat);
                if persisted && !running {
                    self.child_log.discard_events(&session_id);
                }
            }
            Err(err) => {
                overlay.load_error = Some(err);
            }
        }
    }
}
