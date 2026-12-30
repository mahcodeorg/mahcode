//! Optimistic session menu actions (rename, archive, move, read/unread, fork, delete, bulk delete)
//! with per-session sequence guards and last-confirmed rollback.

use std::collections::{HashMap, HashSet};

use serde_json::Value;

use super::State;
use crate::model::overview::types::Session;
use crate::ui::kit::ToastTone;

#[derive(Debug, Default)]
pub struct SessionActionState {
    pub seq: u64,
    pub read_pending: HashMap<String, (u64, (bool, Option<bool>))>,
    pub rename_pending: HashMap<String, (u64, Option<String>)>,
    pub archive_pending: HashMap<String, (u64, Option<String>)>,
    pub move_pending: HashMap<String, (u64, Option<String>)>,
    pub delete_pending: HashMap<String, Session>,
    pub bulk_delete_pending: HashMap<u64, BulkDeleteBatch>,
    pub fork_pending: HashSet<u64>,
}

#[derive(Debug)]
pub struct BulkDeleteBatch {
    pub total: usize,
    pub remaining: usize,
    pub failed: usize,
    pub last_error: Option<String>,
    pub removed: HashMap<String, Session>,
    pub restored: Vec<Session>,
}

impl SessionActionState {
    pub fn reset(&mut self) {
        self.read_pending.clear();
        self.rename_pending.clear();
        self.archive_pending.clear();
        self.move_pending.clear();
        self.delete_pending.clear();
        self.bulk_delete_pending.clear();
        self.fork_pending.clear();
    }

    fn next_seq(&mut self) -> u64 {
        self.seq = self.seq.wrapping_add(1);
        self.seq
    }
}

impl State {
    pub fn rename_session(&mut self, session_id: &str, title: &str) {
        let trimmed = title.trim();
        if trimmed.is_empty() {
            return;
        }
        let Some(prev_title) = self
            .overview
            .store
            .session(session_id)
            .map(|s| s.title.clone())
        else {
            return;
        };
        if prev_title.as_deref().map(str::trim) == Some(trimmed) {
            return;
        }
        let new_title = trimmed.to_owned();
        self.overview
            .store
            .set_session_title(session_id, Some(new_title.clone()));
        let seq = self.session_actions.next_seq();
        let confirmed = match self.session_actions.rename_pending.get(session_id) {
            Some((_, prev)) => prev.clone(),
            None => prev_title,
        };
        self.session_actions
            .rename_pending
            .insert(session_id.to_owned(), (seq, confirmed));
        self.ask(crate::ui::Request::RenameSession {
            session_id: session_id.to_owned(),
            title: new_title,
            seq,
        });
    }

    pub fn toggle_archive_session(&mut self, session_id: &str) {
        let Some(prev_archived_at) = self
            .overview
            .store
            .session(session_id)
            .map(|s| s.archived_at.clone())
        else {
            return;
        };
        let archive = prev_archived_at.is_none();
        let optimistic = archive.then(|| chrono::Utc::now().to_rfc3339());
        self.overview
            .store
            .set_session_archived_at(session_id, optimistic);
        let seq = self.session_actions.next_seq();
        let confirmed = match self.session_actions.archive_pending.get(session_id) {
            Some((_, prev)) => prev.clone(),
            None => prev_archived_at,
        };
        self.session_actions
            .archive_pending
            .insert(session_id.to_owned(), (seq, confirmed));
        self.ask(crate::ui::Request::ArchiveSession {
            session_id: session_id.to_owned(),
            archived: archive,
            seq,
        });
    }

    pub fn toggle_read_session(&mut self, session_id: &str) {
        let Some((prev_unread, prev_marked)) = self
            .overview
            .store
            .session(session_id)
            .map(|s| (s.unread, s.marked_unread))
        else {
            return;
        };
        let make_unread = !prev_unread;
        self.overview
            .store
            .set_session_unread(session_id, make_unread, Some(make_unread));
        let seq = self.session_actions.next_seq();
        let confirmed = match self.session_actions.read_pending.get(session_id) {
            Some((_, prev)) => *prev,
            None => (prev_unread, prev_marked),
        };
        self.session_actions
            .read_pending
            .insert(session_id.to_owned(), (seq, confirmed));
        self.ask(crate::ui::Request::SetSessionRead {
            session_id: session_id.to_owned(),
            unread: make_unread,
            seq,
        });
    }

    pub fn move_session_to_workspace(&mut self, session_id: &str, workspace_id: &str) {
        let Some(prev_ws) = self
            .overview
            .store
            .session(session_id)
            .map(|s| s.workspace_id.clone())
        else {
            return;
        };
        if prev_ws.as_deref() == Some(workspace_id) {
            return;
        }
        self.overview
            .store
            .set_session_workspace_id(session_id, Some(workspace_id.to_owned()));
        if self.focused_session_id() == Some(session_id) {
            self.sync_layout_workspace();
        }
        let seq = self.session_actions.next_seq();
        let confirmed = match self.session_actions.move_pending.get(session_id) {
            Some((_, prev)) => prev.clone(),
            None => prev_ws,
        };
        self.session_actions
            .move_pending
            .insert(session_id.to_owned(), (seq, confirmed));
        self.ask(crate::ui::Request::MoveSession {
            session_id: session_id.to_owned(),
            workspace_id: workspace_id.to_owned(),
            seq,
        });
    }

    pub fn fork_session(&mut self, session_id: &str) {
        let seq = self.session_actions.next_seq();
        self.session_actions.fork_pending.insert(seq);
        self.ask(crate::ui::Request::ForkSession {
            session_id: session_id.to_owned(),
            seq,
        });
    }

    pub fn delete_session_now(&mut self, session_id: &str) {
        let Some(saved) = self.overview.store.session(session_id).cloned() else {
            return;
        };
        self.remove_session_locally(session_id);
        self.session_actions
            .delete_pending
            .insert(session_id.to_owned(), saved);
        self.ask(crate::ui::Request::DeleteSession {
            session_id: session_id.to_owned(),
            bulk_id: None,
        });
    }

    pub fn bulk_delete_sessions(&mut self, session_ids: &[String]) {
        let mut removed = HashMap::new();
        let mut ids = Vec::new();
        for id in session_ids {
            if let Some(saved) = self.overview.store.session(id).cloned() {
                removed.insert(id.clone(), saved);
                ids.push(id.clone());
            }
        }
        if ids.is_empty() {
            return;
        }
        for id in &ids {
            self.remove_session_locally(id);
        }
        let total = ids.len();
        let bulk_id = self.session_actions.next_seq();
        self.session_actions.bulk_delete_pending.insert(
            bulk_id,
            BulkDeleteBatch {
                total,
                remaining: total,
                failed: 0,
                last_error: None,
                removed,
                restored: Vec::new(),
            },
        );
        for id in ids {
            self.ask(crate::ui::Request::DeleteSession {
                session_id: id,
                bulk_id: Some(bulk_id),
            });
        }
    }

    fn remove_session_locally(&mut self, session_id: &str) {
        self.on_session_deleted(session_id, false);
        self.forget_session(session_id);
        self.overview.store.remove_session(session_id);
        self.sidebar.session_selection.selected.remove(session_id);
        if self.sidebar.session_selection.anchor.as_deref() == Some(session_id) {
            self.sidebar.session_selection.anchor = None;
        }
    }

    pub(super) fn on_session_renamed(
        &mut self,
        session_id: String,
        seq: u64,
        result: Result<Box<Session>, String>,
    ) {
        let Some((expected, confirmed)) = self.session_actions.rename_pending.get_mut(&session_id)
        else {
            return;
        };
        if *expected != seq {
            if let Ok(updated) = result {
                *confirmed = updated.title;
            }
            return;
        }
        let Some((_, prev_title)) = self.session_actions.rename_pending.remove(&session_id) else {
            return;
        };
        match result {
            Ok(updated) => {
                self.overview
                    .store
                    .set_session_title(&session_id, updated.title);
            }
            Err(err) => {
                self.overview
                    .store
                    .set_session_title(&session_id, prev_title);
                self.show_toast(
                    format!("Could not rename session: {err}"),
                    ToastTone::Error,
                );
            }
        }
    }

    pub(super) fn on_session_archived(
        &mut self,
        session_id: String,
        archived: bool,
        seq: u64,
        result: Result<Box<Session>, String>,
    ) {
        let Some((expected, confirmed)) =
            self.session_actions.archive_pending.get_mut(&session_id)
        else {
            return;
        };
        if *expected != seq {
            if let Ok(updated) = result {
                *confirmed = updated.archived_at;
            }
            return;
        }
        let Some((_, prev_archived_at)) =
            self.session_actions.archive_pending.remove(&session_id)
        else {
            return;
        };
        match result {
            Ok(updated) => {
                self.overview
                    .store
                    .set_session_archived_at(&session_id, updated.archived_at);
            }
            Err(err) => {
                self.overview
                    .store
                    .set_session_archived_at(&session_id, prev_archived_at);
                let verb = if archived { "archive" } else { "unarchive" };
                self.show_toast(
                    format!("Could not {verb} session: {err}"),
                    ToastTone::Error,
                );
            }
        }
    }

    pub(super) fn on_session_read_set(
        &mut self,
        session_id: String,
        seq: u64,
        result: Result<(), String>,
    ) {
        let Some((expected, confirmed)) = self.session_actions.read_pending.get_mut(&session_id)
        else {
            return;
        };
        if *expected != seq {
            if result.is_ok()
                && let Some(s) = self.overview.store.session(&session_id)
            {
                *confirmed = (s.unread, s.marked_unread);
            }
            return;
        }
        let Some((_, (prev_unread, prev_marked))) =
            self.session_actions.read_pending.remove(&session_id)
        else {
            return;
        };
        if let Err(err) = result {
            self.overview
                .store
                .set_session_unread(&session_id, prev_unread, prev_marked);
            self.show_toast(
                format!("Could not update read state: {err}"),
                ToastTone::Error,
            );
        }
    }

    pub(super) fn on_session_moved(
        &mut self,
        session_id: String,
        seq: u64,
        result: Result<Box<Session>, String>,
    ) {
        let Some((expected, confirmed)) = self.session_actions.move_pending.get_mut(&session_id)
        else {
            return;
        };
        if *expected != seq {
            if let Ok(updated) = result {
                *confirmed = updated.workspace_id;
            }
            return;
        }
        let Some((_, prev_ws)) = self.session_actions.move_pending.remove(&session_id) else {
            return;
        };
        match result {
            Ok(updated) => {
                self.overview
                    .store
                    .set_session_workspace_id(&session_id, updated.workspace_id);
                if self.focused_session_id() == Some(session_id.as_str()) {
                    self.sync_layout_workspace();
                }
            }
            Err(err) => {
                self.overview
                    .store
                    .set_session_workspace_id(&session_id, prev_ws);
                if self.focused_session_id() == Some(session_id.as_str()) {
                    self.sync_layout_workspace();
                }
                self.show_toast(format!("Could not move session: {err}"), ToastTone::Error);
            }
        }
    }

    pub(super) fn on_session_forked(&mut self, seq: u64, result: Result<Box<Session>, String>) {
        if !self.session_actions.fork_pending.remove(&seq) {
            return;
        }
        match result {
            Ok(forked) => {
                let id = forked.id.clone();
                self.overview.store.upsert_session(*forked);
                self.open_listed(&id);
                self.show_toast("Session forked", ToastTone::Info);
            }
            Err(err) => {
                self.show_toast(format!("Could not fork session: {err}"), ToastTone::Error);
            }
        }
    }

    pub(super) fn on_session_deleted_reply(
        &mut self,
        session_id: String,
        bulk_id: Option<u64>,
        result: Result<(), String>,
    ) {
        if let Some(id) = bulk_id {
            let Some(mut batch) = self.session_actions.bulk_delete_pending.remove(&id) else {
                return;
            };
            batch.remaining = batch.remaining.saturating_sub(1);
            let saved = batch.removed.remove(&session_id);
            if let Err(err) = result {
                batch.failed += 1;
                batch.last_error = Some(err);
                if let Some(session) = saved {
                    batch.restored.push(session);
                }
            }
            if batch.remaining > 0 {
                self.session_actions.bulk_delete_pending.insert(id, batch);
                return;
            }
            for session in batch.restored {
                self.overview.store.upsert_session(session);
            }
            if batch.failed > 0 {
                let err = batch.last_error.unwrap_or_default();
                let msg = if batch.total == 1 {
                    format!("Could not delete session: {err}")
                } else {
                    format!(
                        "Could not delete {} of {} sessions: {err}",
                        batch.failed, batch.total
                    )
                };
                self.show_toast(msg, ToastTone::Error);
            }
            return;
        }

        let Some(saved) = self.session_actions.delete_pending.remove(&session_id) else {
            return;
        };
        if let Err(err) = result {
            self.overview.store.upsert_session(saved);
            self.show_toast(
                format!("Could not delete session: {err}"),
                ToastTone::Error,
            );
        }
    }
}

pub(crate) fn _unused_value_check(_: Value) {}
