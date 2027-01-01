//! Hand off to a new session (`/handoff`): the dialog that picks the model, the run this window
//! started, and what the daemon says about runs started anywhere.

pub mod card;
pub mod dialog;

use std::collections::{HashMap, HashSet};
use std::sync::mpsc::Sender;

use super::ActivePage;
use super::kit::picker::PickerState;
use super::state::{Request, State};
use crate::model::actions::{Command, Outcome};
use crate::model::compaction::{ModelRetry, SummaryProgress};
use crate::model::handoff::{
    HandoffPreference, HandoffRecord, PresetSection, StreamEvent, handoff_preset,
    is_external_cli_model,
};
use crate::model::overview::api::Want;
use crate::model::overview::types::Session;
use crate::model::types::Model;

/// A hand off the daemon is running, whoever started it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Active {
    /// Empty until the daemon has said which model writes it.
    pub model: String,
    pub override_current: bool,
    pub since_ms: Option<i64>,
}

/// The run started here.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Run {
    pub seq: u64,
    pub session_id: String,
    pub model: String,
    pub override_current: bool,
    pub progress: SummaryProgress,
    /// The stream has said something: a relay keeps it back until the end.
    pub streamed: bool,
    pub finishing: bool,
    pub started_ms: i64,
    pub error: Option<String>,
}

pub struct Dialog {
    pub session_id: String,
    ticket: u64,
    /// The native models, in the catalog's order.
    pub models: Vec<Model>,
    pub selected: Option<String>,
    pub override_current: bool,
    /// `None` until the daemon has said which utility model this chat uses.
    pub section: Option<PresetSection>,
    pub private_model: Option<String>,
    /// A model picked by hand is never replaced by a late answer.
    picked: bool,
}

#[derive(Default)]
pub struct HandoffUi {
    pub dialog: Option<Dialog>,
    pub picker: PickerState,
    pub run: Option<Run>,
    pub active: HashMap<String, Active>,
    /// Sessions whose record is being read; an event meanwhile outdates the answer.
    wanted: HashSet<String>,
    seq: u64,
}

fn now_ms() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

impl State {
    pub fn connect_actions(&mut self, tx: Sender<Command>) {
        self.actions = Some(tx);
    }

    pub fn session_locked(&self, session_id: &str) -> bool {
        self.handoff_locked(session_id) || self.combine.job(session_id).is_some()
    }

    /// The chat takes nothing while it is handed off, or while a failure is on screen.
    pub fn handoff_locked(&self, session_id: &str) -> bool {
        self.handoff.active.contains_key(session_id)
            || self
                .handoff
                .run
                .as_ref()
                .is_some_and(|r| r.session_id == session_id)
    }

    /// Closes what belongs to a chat that is no longer in front (`SessionPane.tsx` resets on a
    /// session change).
    pub(super) fn sync_handoff(&mut self) -> bool {
        let front = self.chat_id();
        let mut changed = false;
        if self
            .handoff
            .run
            .as_ref()
            .is_some_and(|r| Some(&r.session_id) != front.as_ref())
        {
            self.handoff.run = None;
            changed = true;
        }
        if self
            .handoff
            .dialog
            .as_ref()
            .is_some_and(|d| Some(&d.session_id) != front.as_ref())
        {
            self.close_handoff_dialog();
            changed = true;
        }
        changed
    }

    /// Opens the dialog for the open chat and asks which utility model it uses.
    pub fn open_handoff(&mut self) {
        let Some(session_id) = self.chat_id() else {
            return;
        };
        let models: Vec<Model> = self
            .choices
            .iter()
            .filter(|m| !is_external_cli_model(&m.id))
            .cloned()
            .collect();
        let usable = |id: &str| self.handoff_usable(id);
        let selected = self
            .app_prefs
            .handoff_model
            .clone()
            .filter(|m| usable(m))
            .or_else(|| self.session_model(&session_id).filter(|m| usable(m)))
            .or_else(|| models.first().map(|m| m.id.clone()));
        self.handoff.seq += 1;
        let ticket = self.handoff.seq;
        self.handoff.picker = PickerState::default();
        self.handoff.dialog = Some(Dialog {
            session_id: session_id.clone(),
            ticket,
            models,
            selected,
            override_current: false,
            section: None,
            private_model: None,
            picked: false,
        });
        self.ask(Request::HandoffModel { session_id, ticket });
    }

    fn handoff_usable(&self, id: &str) -> bool {
        !is_external_cli_model(id) && self.models.iter().any(|m| m.id == id)
    }

    pub(super) fn handoff_preference_read(
        &mut self,
        ticket: u64,
        result: Result<HandoffPreference, String>,
    ) {
        if self.handoff.dialog.as_ref().map(|d| d.ticket) != Some(ticket) {
            return;
        }
        let picked = self.handoff.dialog.as_ref().is_some_and(|d| d.picked);
        let preset = handoff_preset(
            result.as_ref().map_err(|_| ()),
            |m| self.handoff_usable(m),
            picked,
            self.app_prefs.handoff_model.is_some(),
        );
        let remember = (preset.section == PresetSection::General)
            .then(|| preset.select.clone().flatten())
            .flatten();
        if let Some(dialog) = self.handoff.dialog.as_mut() {
            dialog.section = Some(preset.section);
            dialog.private_model = preset.private_model;
            if let Some(select) = preset.select {
                dialog.selected = select;
            }
        }
        if let Some(model) = remember {
            self.remember_handoff_model(model);
        }
    }

    fn remember_handoff_model(&mut self, model: String) {
        self.app_prefs.handoff_model = Some(model);
        self.save();
    }

    pub fn pick_handoff_model(&mut self, model: String) {
        if let Some(dialog) = self.handoff.dialog.as_mut() {
            dialog.picked = true;
            dialog.selected = Some(model);
        }
    }

    pub fn toggle_handoff_override(&mut self) {
        if let Some(dialog) = self.handoff.dialog.as_mut() {
            dialog.override_current = !dialog.override_current;
        }
    }

    pub fn close_handoff_dialog(&mut self) {
        self.handoff.dialog = None;
        self.handoff.picker = PickerState::default();
    }

    /// Starts the run and closes the dialog; the card in the chat shows the rest.
    pub fn confirm_handoff(&mut self) {
        let Some(dialog) = self.handoff.dialog.as_ref() else {
            return;
        };
        if self.combine.job(&dialog.session_id).is_some() {
            self.close_handoff_dialog();
            return;
        }
        let (Some(model), Some(section)) = (dialog.selected.clone(), dialog.section) else {
            return;
        };
        let (session_id, override_current) = (dialog.session_id.clone(), dialog.override_current);
        if section == PresetSection::General {
            self.remember_handoff_model(model.clone());
        }
        self.close_handoff_dialog();
        self.handoff.seq += 1;
        let seq = self.handoff.seq;
        if let Some(chat) = self.chats.get_mut(&session_id) {
            chat.summary_progress = SummaryProgress::default();
        }
        self.handoff.run = Some(Run {
            seq,
            session_id: session_id.clone(),
            model: model.clone(),
            override_current,
            progress: SummaryProgress::default(),
            streamed: false,
            finishing: false,
            started_ms: now_ms(),
            error: None,
        });
        let sent = self.actions.as_ref().is_some_and(|tx| {
            tx.send(Command::Handoff {
                session_id,
                seq,
                model,
                override_current,
            })
            .is_ok()
        });
        if !sent && let Some(run) = self.handoff.run.as_mut() {
            run.error = Some("Not connected; the handoff was not started.".to_owned());
        }
    }

    pub fn dismiss_handoff_error(&mut self) {
        self.handoff.run = None;
    }

    pub fn apply_action(&mut self, outcome: Outcome) {
        match outcome {
            Outcome::Handoff {
                session_id,
                seq,
                event,
            } => self.handoff_stream_event(&session_id, seq, event),
            Outcome::Git {
                session_id,
                seq,
                result,
            } => self.git_done(&session_id, seq, result),
        }
    }

    fn handoff_stream_event(&mut self, source: &str, seq: u64, event: StreamEvent) {
        self.sync_handoff();
        // The new session is wanted even when the card is gone.
        if let StreamEvent::Done { session } = event {
            self.handed_off(source, seq, *session);
            return;
        }
        let Some(run) = self.handoff.run.as_mut().filter(|r| r.seq == seq) else {
            return;
        };
        match event {
            StreamEvent::Status { stage, model } => {
                if stage == "streaming" {
                    if let Some(model) = model {
                        run.model = model;
                    }
                } else {
                    run.finishing = true;
                }
            }
            StreamEvent::Thinking { delta } => {
                run.streamed = true;
                run.progress.add_output(&delta, true, None);
            }
            StreamEvent::Delta { delta } => {
                run.streamed = true;
                run.progress.add_output(&delta, false, None);
            }
            StreamEvent::Queued { waiting } => {
                run.streamed = true;
                run.progress.queued = waiting;
            }
            StreamEvent::Retry {
                attempt,
                max_retries,
                retry_in_seconds,
                error,
                discard,
            } => {
                run.streamed = true;
                if discard {
                    run.progress = SummaryProgress::default();
                }
                run.progress.retry = Some(ModelRetry {
                    attempt,
                    max_retries,
                    retry_in_seconds,
                    error,
                });
            }
            StreamEvent::Error { message } => {
                run.error = Some(if message.is_empty() {
                    "Handoff failed".to_owned()
                } else {
                    message
                });
            }
            StreamEvent::Done { .. } => {}
        }
    }

    /// The new session opens only when the chat it came from is still in front: whoever moved
    /// on keeps their page.
    fn handed_off(&mut self, source: &str, seq: u64, session: Session) {
        if self.handoff.run.as_ref().is_some_and(|r| r.seq == seq) {
            self.handoff.run = None;
        }
        self.handoff.active.remove(source);
        self.handoff.wanted.remove(source);
        self.mark_handing_off();
        let id = session.id.clone();
        self.overview.store.upsert_session(session);
        self.request(Want::Sessions);
        if id == source {
            if self.chats.contains_key(&id) {
                self.reload(&id);
            }
            return;
        }
        let front = self.chat_id().as_deref() == Some(source)
            && self.active_page == ActivePage::Chat
            && self.new_session_target().is_none()
            && !self.has_open_dialog()
            && !self.overlay_open();
        if front {
            self.open_listed(&id);
        }
    }

    pub(super) fn handoff_started(
        &mut self,
        session_id: &str,
        model: String,
        override_current: bool,
    ) {
        self.handoff.wanted.remove(session_id);
        self.handoff.active.insert(
            session_id.to_owned(),
            Active {
                model,
                override_current,
                since_ms: Some(now_ms()),
            },
        );
        if let Some(chat) = self.chats.get_mut(session_id) {
            chat.summary_progress = SummaryProgress::default();
        }
        self.mark_handing_off();
    }

    pub(super) fn handoff_finished(&mut self, session_id: &str) {
        self.handoff.wanted.remove(session_id);
        self.handoff.active.remove(session_id);
        if let Some(chat) = self.chats.get_mut(session_id) {
            chat.summary_progress = SummaryProgress::default();
        }
        self.mark_handing_off();
    }

    /// Reads whether the session is being handed off: on opening it and after a reconnect.
    pub(super) fn ask_handoff(&mut self, session_id: &str) {
        self.handoff.wanted.insert(session_id.to_owned());
        self.ask(Request::HandoffRecord {
            session_id: session_id.to_owned(),
        });
    }

    /// Events were missed: asks again about the open chat and every run it knew of.
    pub(super) fn handoffs_reconnected(&mut self) {
        let mut ids: Vec<String> = self.handoff.active.keys().cloned().collect();
        if let Some(id) = self.chat_id()
            && !ids.contains(&id)
        {
            ids.push(id);
        }
        for id in ids {
            self.ask_handoff(&id);
        }
    }

    pub(super) fn handoff_record_read(
        &mut self,
        session_id: &str,
        result: Result<HandoffRecord, String>,
    ) {
        if !self.handoff.wanted.remove(session_id) {
            return;
        }
        let Ok(record) = result else {
            return;
        };
        let Some(handoff) = record.handoff else {
            self.handoff.active.remove(session_id);
            self.mark_handing_off();
            return;
        };
        let snapshot = record.summary_progress;
        let elapsed = snapshot.as_ref().and_then(|s| s.handoff_ms);
        let known = self.handoff.active.get(session_id).and_then(|a| a.since_ms);
        self.handoff.active.insert(
            session_id.to_owned(),
            Active {
                model: handoff.model,
                override_current: handoff.override_current,
                since_ms: elapsed.map(|ms| now_ms() - ms).or(known).or(Some(now_ms())),
            },
        );
        if let (Some(chat), Some(snapshot)) = (self.chats.get_mut(session_id), &snapshot) {
            chat.summary_progress = SummaryProgress::from_snapshot(snapshot);
        }
        self.mark_handing_off();
    }

    /// The sessions list names runs no event has told of; each is checked against its record.
    pub(super) fn handoffs_listed(&mut self) {
        let listed: Vec<String> = self
            .overview
            .store
            .sessions()
            .data
            .unwrap_or_default()
            .iter()
            .filter(|s| s.activity.as_deref() == Some("handoff"))
            .map(|s| s.id.clone())
            .collect();
        for id in listed {
            if !self.handoff.active.contains_key(&id) && !self.handoff.wanted.contains(&id) {
                self.handoff.active.insert(id.clone(), Active::default());
                self.ask_handoff(&id);
            }
        }
        self.mark_handing_off();
    }

    /// Copies what is known onto the rows that draw it.
    pub(super) fn mark_handing_off(&mut self) {
        for bot in &mut self.bots {
            bot.handing_off = self.handoff.active.contains_key(&bot.session_id);
        }
        let ids: Vec<String> = self
            .overview
            .store
            .sessions()
            .data
            .unwrap_or_default()
            .iter()
            .filter(|s| s.handing_off != self.handoff.active.contains_key(&s.id))
            .map(|s| s.id.clone())
            .collect();
        for id in ids {
            let on = self.handoff.active.contains_key(&id);
            if let Some(session) = self.overview.store.session_mut(&id) {
                session.handing_off = on;
            }
        }
    }
}
