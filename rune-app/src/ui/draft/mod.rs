//! A new session before its first message (`useSessionDraft.ts`, `DraftSessionPane.tsx`). It
//! lives only here: it has no session id, so nothing that asks the daemon about a chat, saves a
//! layout or marks as read can name it. The first send creates the session, gives it the chosen
//! model and sends the message.

pub mod empty;
pub mod tab;
mod view;

use std::collections::HashMap;

use rune::{TextEdit, Tx};

pub(super) use view::view;

use super::State;
use super::state::{ActivePage, Request};
use crate::model::create::api::SessionFailure;
use crate::model::create::{DRAFT_KEY_PREFIX, Target, pick_default_model};
use crate::model::overview::api::Want;
use crate::model::overview::types::Session;

/// A first message on its way: what was pressed send on, and which request will answer.
#[derive(Clone, Debug)]
pub struct Pending {
    pub token: u64,
    pub target: Target,
    pub text: String,
    pub model: Option<String>,
}

/// The drafts of the connected server. Everything but the text is kept by [`Target::key`] while a
/// creation runs, also with the draft out of sight.
#[derive(Default)]
pub struct NewSessions {
    /// The draft the main area shows while [`ActivePage::NewSession`] is on.
    pub target: Option<Target>,
    /// Unsent first messages.
    pub texts: HashMap<String, TextEdit>,
    /// The model chosen in the shown draft.
    pub picked: Option<String>,
    /// The permission mode chosen in the shown draft (`None` = inherit default).
    pub permission_mode: Option<crate::model::permissions::PermissionMode>,
    pub focused: bool,
    pub pending: HashMap<String, Pending>,
    /// Sessions that were made but did not get their message yet.
    pub created: HashMap<String, String>,
    /// Why the last try failed.
    pub failed: HashMap<String, String>,
    /// Made here a moment ago: a sessions list asked for before that does not hold them yet.
    recent: Vec<(Session, u8)>,
    /// Sessions whose first message has no history to ask about.
    fresh: Vec<String>,
    /// Never goes back, so a late answer cannot match a newer request.
    token: u64,
    spare: TextEdit,
}

impl NewSessions {
    pub(super) fn next_token(&mut self) -> u64 {
        self.token += 1;
        self.token
    }

    /// Lets go of one server's drafts.
    pub(super) fn reset(&mut self) {
        *self = Self {
            token: self.token,
            ..Self::default()
        };
    }

    /// The unsent texts as the saved drafts hold them.
    pub(super) fn saved_texts(&self) -> impl Iterator<Item = (String, String)> {
        self.texts
            .iter()
            .filter(|(_, t)| !t.text.is_empty())
            .map(|(k, t)| (k.clone(), t.text.clone()))
    }

    /// Takes the draft texts out of the saved drafts.
    pub(super) fn restore_texts(&mut self, drafts: &mut HashMap<String, String>) {
        drafts.retain(|key, text| {
            let mine = key.starts_with(DRAFT_KEY_PREFIX);
            if mine {
                self.texts
                    .insert(key.clone(), TextEdit::new(std::mem::take(text)));
            }
            !mine
        });
    }

    /// The same server again: the answers on their way are lost with the old connection.
    pub(super) fn carried_over(mut self) -> Self {
        for (key, _) in self.pending.drain() {
            self.failed.insert(
                key,
                "The connection was restarted before the session was confirmed.".to_owned(),
            );
        }
        self.recent.clear();
        self
    }
}

impl State {
    /// The draft in the main area, if one is shown.
    pub fn new_session_target(&self) -> Option<&Target> {
        self.new_sessions
            .target
            .as_ref()
            .filter(|_| self.active_page == ActivePage::NewSession)
    }

    /// What attached files belong to: the shown draft or the open chat. A draft's key stays in
    /// the app; its files go up under the session once there is one.
    pub(super) fn attach_key(&self) -> Option<String> {
        self.new_session_target()
            .map(Target::key)
            .or_else(|| self.chat_id())
    }

    /// The workspace's primary one, else its first (`primaryWorkspace`).
    fn draft_in_project(&self, project_id: &str) -> Target {
        let own = self.sidebar.store.workspaces_for(project_id);
        let primary = own
            .iter()
            .find(|w| w.kind == crate::model::sidebar::types::WorkspaceKind::Primary)
            .or_else(|| own.first());
        Target {
            workspace_id: primary.map(|w| w.id.clone()),
            project_id: Some(project_id.to_owned()),
        }
    }

    pub fn open_draft_in_project(&mut self, project_id: &str) {
        let target = self.draft_in_project(project_id);
        self.open_draft(target, None);
    }

    pub fn open_draft_in_workspace(&mut self, workspace_id: &str, model: Option<String>) {
        let project_id = self
            .sidebar
            .store
            .workspaces
            .values()
            .flatten()
            .find(|w| w.id == workspace_id)
            .map(|w| w.project_id.clone());
        let target = Target {
            workspace_id: Some(workspace_id.to_owned()),
            project_id,
        };
        self.open_draft(target, model);
    }

    /// Shows the draft over the chat, which keeps its place underneath.
    fn open_draft(&mut self, target: Target, model: Option<String>) {
        self.composer_menu.close_for_chat_switch();
        self.reopen_managed = None;
        self.reset_drawer();
        self.app_settings.open = false;
        self.overview.list_open = false;
        self.overview.sheet.close_now();
        self.telemetry.close();
        self.close_compaction_live();
        self.close_process_log();
        self.close_status_bar_overlays();
        self.picker.open = false;
        self.permission_picker.open = false;
        self.composer_more = None;
        self.session_card.close_overlays();
        self.composer_dragging = false;
        self.sidebar.menu = None;
        self.sidebar.session_menu = None;
        self.sidebar.space_menu = None;
        self.tab_ui.menu = None;
        self.tab_ui.new_menu = false;
        if self.new_sessions.target.as_ref() != Some(&target) {
            self.new_sessions.permission_mode = None;
        }
        if self.new_sessions.target.as_ref() != Some(&target) || model.is_some() {
            self.new_sessions.picked = model;
        }
        self.new_sessions.target = Some(target);
        self.active_page = ActivePage::NewSession;
    }

    /// Back to what lies under the draft; its text stays.
    pub fn close_draft(&mut self) {
        if self.active_page == ActivePage::NewSession {
            self.active_page = ActivePage::Chat;
            self.picker.open = false;
            self.permission_picker.open = false;
            self.composer_more = None;
            self.session_card.close_overlays();
            self.count_session_in_front();
            self.mark_read_if_unread();
        }
    }

    /// The model the shown draft will start with.
    pub fn draft_model(&self) -> Option<String> {
        self.new_sessions
            .picked
            .clone()
            .or_else(|| pick_default_model(self.last_model.as_deref(), &self.models))
    }

    /// [`State::draft_model`] borrowed, for the picker.
    pub(super) fn draft_model_ref(&self) -> Option<&str> {
        let id = self.draft_model()?;
        self.models
            .iter()
            .find(|m| m.id == id)
            .map(|m| m.id.as_str())
            .or(self.new_sessions.picked.as_deref())
    }

    pub(super) fn pick_draft_model(&mut self, model: String) {
        self.new_sessions.picked = Some(model.clone());
        self.last_model = Some(model);
        self.save();
    }

    /// The shown draft's text field.
    pub(super) fn draft_edit(&mut self) -> &mut TextEdit {
        let fresh = &mut self.new_sessions;
        match &fresh.target {
            Some(target) => fresh.texts.entry(target.key()).or_default(),
            None => &mut fresh.spare,
        }
    }

    /// The draft's text, without making an entry for it.
    pub fn draft_text(&self) -> &TextEdit {
        self.new_sessions
            .target
            .as_ref()
            .and_then(|t| self.new_sessions.texts.get(&t.key()))
            .unwrap_or(&self.new_sessions.spare)
    }

    /// Creates the session and sends the first message to it. One request at a time.
    pub fn send_draft(&mut self) {
        let Some(target) = self.new_session_target().cloned() else {
            return;
        };
        let key = target.key();
        let text = self.draft_text().text.trim().to_owned();
        if self.lost
            || self.new_sessions.pending.contains_key(&key)
            || self.has_preparing_attachments(&key)
            || (text.is_empty() && self.attachments_of(&key).is_empty())
        {
            return;
        }
        if !text.is_empty() {
            super::composer_menu::history::push(self, &key, &text);
        }
        let model = self.draft_model();
        let permission_mode = self.new_sessions.permission_mode;
        let token = self.new_sessions.next_token();
        self.new_sessions.failed.remove(&key);
        let existing = self.new_sessions.created.get(&key).cloned();
        self.new_sessions.pending.insert(
            key.clone(),
            Pending {
                token,
                target: target.clone(),
                text,
                model: model.clone(),
            },
        );
        self.ask(Request::CreateSession {
            key,
            token,
            target,
            model,
            permission_mode,
            existing,
        });
    }

    fn draft_failed(&mut self, key: &str, why: String) {
        let shown = self.new_session_target().is_some_and(|t| t.key() == key);
        if !shown {
            self.show_toast(why.clone(), super::kit::ToastTone::Error);
        }
        self.new_sessions.failed.insert(key.to_owned(), why);
    }

    /// The session is ready for its first message, or it is not. The message goes out even when
    /// the person has moved on, as in the web app, but only a draft still in sight opens the chat.
    pub(super) fn session_created(
        &mut self,
        key: String,
        token: u64,
        result: Result<Box<Session>, SessionFailure>,
        tx: Option<&mut Tx>,
    ) {
        if self
            .new_sessions
            .pending
            .get(&key)
            .is_none_or(|p| p.token != token)
        {
            return;
        }
        let Some(pending) = self.new_sessions.pending.remove(&key) else {
            return;
        };
        let session = match result {
            Ok(session) => *session,
            Err(failure) => {
                match failure.created {
                    Some(id) => self.new_sessions.created.insert(key.clone(), id),
                    None => self.new_sessions.created.remove(&key),
                };
                // The session may exist by now: the menu should say so.
                self.request(Want::Sessions);
                let why = format!("Could not start the session: {}", failure.message);
                self.draft_failed(&key, why);
                return;
            }
        };
        let id = session.id.clone();
        self.overview.store.upsert_session(session.clone());
        self.new_sessions.recent.retain(|(s, _)| s.id != id);
        self.new_sessions.recent.push((session, 1));
        self.request(Want::Sessions);
        if !self.online || self.link.is_none() {
            self.new_sessions.created.insert(key.clone(), id);
            self.draft_failed(&key, "Not connected: could not send the message".to_owned());
            return;
        }
        self.new_sessions.created.remove(&key);
        let here = self.new_session_target() == Some(&pending.target);
        let typed = self
            .new_sessions
            .texts
            .remove(&key)
            .map(|mut t| std::mem::take(&mut t.text))
            .unwrap_or_default();
        // What was typed while the session was being made stays in its box.
        let rest = if typed.trim() == pending.text {
            String::new()
        } else {
            typed
        };
        let has_files = self.attachments.contains_key(&key);
        if let Some(files) = self.attachments.remove(&key) {
            self.attachments.insert(id.clone(), files);
        }
        self.drafts.insert(id.clone(), pending.text.clone());
        self.new_sessions.fresh.push(id.clone());
        if here {
            self.new_sessions.target = None;
            self.open_listed(&id);
        }
        if has_files && !self.attachments_of(&id).is_empty() {
            self.start_send_with_attachments(&id, pending.text);
        } else {
            self.dispatch_message(&id, pending.text.clone(), &pending.text, false);
        }
        if !rest.is_empty() {
            if self.chat_id().as_deref() == Some(id.as_str()) {
                self.draft = TextEdit::new(rest);
            } else {
                self.drafts.insert(id, rest);
            }
        }
        if here && let Some(tx) = tx {
            self.follow(tx);
        }
        self.save();
    }

    /// True once for a session made here: its first message needs no question about history.
    pub(super) fn take_fresh(&mut self, session_id: &str) -> bool {
        let at = self
            .new_sessions
            .fresh
            .iter()
            .position(|id| id == session_id);
        at.map(|at| self.new_sessions.fresh.swap_remove(at))
            .is_some()
    }

    /// A list asked for before a session was made must not take it out of the menu again.
    pub(super) fn keep_new_sessions(&mut self) {
        let mut recent = std::mem::take(&mut self.new_sessions.recent);
        recent.retain_mut(|(session, spare)| {
            if self.overview.store.session(&session.id).is_some() || *spare == 0 {
                return false;
            }
            *spare -= 1;
            self.overview.store.upsert_session(session.clone());
            true
        });
        self.new_sessions.recent = recent;
    }

    /// A deleted session is not used again.
    pub(super) fn forget_new_session(&mut self, session_id: &str) {
        self.new_sessions.recent.retain(|(s, _)| s.id != session_id);
        self.new_sessions.created.retain(|_, id| id != session_id);
    }
}
