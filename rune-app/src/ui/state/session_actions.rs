//! Optimistic session menu actions (rename, archive, move, read/unread, fork, delete, bulk delete)
//! with per-session sequence guards, last-confirmed rollback, and list-arrival overlays.

use std::collections::{HashMap, HashSet};

use super::State;
use crate::model::overview::api::Want;
use crate::model::overview::types::Session;
use crate::ui::kit::ToastTone;

#[derive(Clone, Debug, Default)]
pub struct ConfirmedOverlay {
    pub title: Option<Option<String>>,
    pub pinned_at: Option<Option<String>>,
    pub archived_at: Option<Option<String>>,
    pub workspace_id: Option<Option<String>>,
    pub unread: Option<(bool, Option<bool>)>,
}

pub type ReadPendingMap = HashMap<String, (u64, (bool, Option<bool>), bool)>;

#[derive(Debug, Default)]
pub struct SessionActionState {
    pub seq: u64,
    /// `(seq, last_confirmed, optimistic)`
    pub read_pending: ReadPendingMap,
    pub rename_pending: HashMap<String, (u64, Option<String>, Option<String>)>,
    pub archive_pending: HashMap<String, (u64, Option<String>, Option<String>)>,
    pub move_pending: HashMap<String, (u64, Option<String>, Option<String>)>,
    pub delete_pending: HashSet<String>,
    pub bulk_delete_pending: HashMap<u64, BulkDeleteBatch>,
    pub fork_pending: HashSet<u64>,
    pub recent_confirmed: HashMap<String, ConfirmedOverlay>,
    pub recent_deleted: HashSet<String>,
    pub clear_recent_after: usize,
}

#[derive(Debug)]
pub struct BulkDeleteBatch {
    pub total: usize,
    pub remaining: usize,
    pub failed: usize,
    pub last_error: Option<String>,
    pub pending: HashSet<String>,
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
        self.recent_confirmed.clear();
        self.recent_deleted.clear();
        self.clear_recent_after = 0;
    }

    fn next_seq(&mut self) -> u64 {
        self.seq = self.seq.wrapping_add(1);
        self.seq
    }

    pub fn is_pending_delete(&self, session_id: &str) -> bool {
        self.delete_pending.contains(session_id)
            || self
                .bulk_delete_pending
                .values()
                .any(|b| b.pending.contains(session_id))
    }
}

impl State {
    pub fn is_session_hidden(&self, session_id: &str) -> bool {
        self.session_actions.is_pending_delete(session_id)
            || self.session_actions.recent_deleted.contains(session_id)
    }

    pub(in crate::ui) fn mark_post_ok_refresh(&mut self) {
        self.session_actions.clear_recent_after = self.session_actions.clear_recent_after.max(1);
        self.request(Want::Sessions);
    }

    /// Re-applies pending optimistic values and recently-confirmed values over a newly arrived
    /// `Want::Sessions` list, so stale list fetches cannot undo in-flight or just-confirmed edits.
    pub(in crate::ui) fn on_sessions_list_arrived(&mut self) {
        self.keep_new_sessions();
        for sid in &self.session_actions.recent_deleted {
            self.overview.store.remove_session(sid);
        }
        for (sid, ov) in &self.session_actions.recent_confirmed {
            if let Some(title) = &ov.title {
                self.overview.store.set_session_title(sid, title.clone());
            }
            if let Some(pinned_at) = &ov.pinned_at {
                self.overview
                    .store
                    .set_session_pinned_at(sid, pinned_at.clone());
            }
            if let Some(archived_at) = &ov.archived_at {
                self.overview
                    .store
                    .set_session_archived_at(sid, archived_at.clone());
            }
            if let Some(workspace_id) = &ov.workspace_id {
                self.overview
                    .store
                    .set_session_workspace_id(sid, workspace_id.clone());
            }
            if let Some((unread, marked)) = ov.unread {
                self.overview.store.set_session_unread(sid, unread, marked);
            }
        }
        for (sid, (_, _, opt)) in &self.pin_pending {
            self.overview.store.set_session_pinned_at(sid, opt.clone());
        }
        for (sid, (_, _, opt)) in &self.session_actions.read_pending {
            self.overview
                .store
                .set_session_unread(sid, *opt, Some(*opt));
        }
        for (sid, (_, _, opt)) in &self.session_actions.rename_pending {
            self.overview.store.set_session_title(sid, opt.clone());
        }
        for (sid, (_, _, opt)) in &self.session_actions.archive_pending {
            self.overview
                .store
                .set_session_archived_at(sid, opt.clone());
        }
        for (sid, (_, _, opt)) in &self.session_actions.move_pending {
            self.overview
                .store
                .set_session_workspace_id(sid, opt.clone());
        }
        if self.session_actions.clear_recent_after > 0 {
            self.session_actions.clear_recent_after -= 1;
            if self.session_actions.clear_recent_after == 0 {
                self.session_actions.recent_confirmed.clear();
                self.session_actions.recent_deleted.clear();
            }
        }
    }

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
        let optimistic = Some(new_title.clone());
        self.overview
            .store
            .set_session_title(session_id, optimistic.clone());
        let seq = self.session_actions.next_seq();
        let confirmed = match self.session_actions.rename_pending.get(session_id) {
            Some((_, prev, _)) => prev.clone(),
            None => prev_title,
        };
        self.session_actions
            .rename_pending
            .insert(session_id.to_owned(), (seq, confirmed, optimistic));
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
            .set_session_archived_at(session_id, optimistic.clone());
        let seq = self.session_actions.next_seq();
        let confirmed = match self.session_actions.archive_pending.get(session_id) {
            Some((_, prev, _)) => prev.clone(),
            None => prev_archived_at,
        };
        self.session_actions
            .archive_pending
            .insert(session_id.to_owned(), (seq, confirmed, optimistic));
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
            Some((_, prev, _)) => *prev,
            None => (prev_unread, prev_marked),
        };
        self.session_actions
            .read_pending
            .insert(session_id.to_owned(), (seq, confirmed, make_unread));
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
        let optimistic = Some(workspace_id.to_owned());
        self.overview
            .store
            .set_session_workspace_id(session_id, optimistic.clone());
        if self.focused_session_id() == Some(session_id) {
            self.sync_layout_workspace();
        }
        let seq = self.session_actions.next_seq();
        let confirmed = match self.session_actions.move_pending.get(session_id) {
            Some((_, prev, _)) => prev.clone(),
            None => prev_ws,
        };
        self.session_actions
            .move_pending
            .insert(session_id.to_owned(), (seq, confirmed, optimistic));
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
        if self.overview.store.session(session_id).is_none() {
            return;
        }
        // Only hide the row while the request runs; tabs, pins, drafts and attachments stay intact
        // until the daemon confirms.
        self.session_actions
            .delete_pending
            .insert(session_id.to_owned());
        self.sidebar.session_selection.selected.remove(session_id);
        if self.sidebar.session_selection.anchor.as_deref() == Some(session_id) {
            self.sidebar.session_selection.anchor = None;
        }
        self.ask(crate::ui::Request::DeleteSession {
            session_id: session_id.to_owned(),
            bulk_id: None,
        });
    }

    pub fn bulk_delete_sessions(&mut self, session_ids: &[String]) {
        self.end_touch_session_selection();
        let ids: Vec<String> = session_ids
            .iter()
            .filter(|id| self.overview.store.session(id).is_some())
            .cloned()
            .collect();
        if ids.is_empty() {
            return;
        }
        let pending: HashSet<String> = ids.iter().cloned().collect();
        for id in &ids {
            self.sidebar.session_selection.selected.remove(id);
            if self.sidebar.session_selection.anchor.as_deref() == Some(id.as_str()) {
                self.sidebar.session_selection.anchor = None;
            }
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
                pending,
            },
        );
        for id in ids {
            self.ask(crate::ui::Request::DeleteSession {
                session_id: id,
                bulk_id: Some(bulk_id),
            });
        }
    }

    pub(in crate::ui) fn remove_deleted_session_record(&mut self, session_id: &str) {
        self.overview.store.remove_session(session_id);
        self.session_actions
            .recent_deleted
            .insert(session_id.to_owned());
        self.session_actions.clear_recent_after = self.session_actions.clear_recent_after.max(1);
    }

    pub(in crate::ui) fn finalize_session_delete(&mut self, session_id: &str) {
        self.on_session_deleted(session_id, false);
        self.forget_session(session_id);
        self.remove_deleted_session_record(session_id);
        self.sidebar.session_selection.selected.remove(session_id);
        if self.sidebar.session_selection.anchor.as_deref() == Some(session_id) {
            self.sidebar.session_selection.anchor = None;
        }
        self.request(Want::Sessions);
    }

    pub(super) fn on_session_renamed(
        &mut self,
        session_id: String,
        seq: u64,
        result: Result<Box<Session>, String>,
    ) {
        let Some((expected, confirmed, _)) =
            self.session_actions.rename_pending.get_mut(&session_id)
        else {
            return;
        };
        if *expected != seq {
            if let Ok(updated) = result {
                *confirmed = updated.title;
            }
            return;
        }
        let Some((_, prev_title, _)) = self.session_actions.rename_pending.remove(&session_id)
        else {
            return;
        };
        match result {
            Ok(updated) => {
                let title = updated.title;
                self.overview
                    .store
                    .set_session_title(&session_id, title.clone());
                self.session_actions
                    .recent_confirmed
                    .entry(session_id)
                    .or_default()
                    .title = Some(title);
                self.mark_post_ok_refresh();
            }
            Err(err) => {
                self.overview
                    .store
                    .set_session_title(&session_id, prev_title);
                self.request(Want::Sessions);
                self.show_toast(format!("Could not rename session: {err}"), ToastTone::Error);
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
        let Some((expected, confirmed, _)) =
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
        let Some((_, prev_archived_at, _)) =
            self.session_actions.archive_pending.remove(&session_id)
        else {
            return;
        };
        match result {
            Ok(updated) => {
                let archived_at = updated.archived_at;
                self.overview
                    .store
                    .set_session_archived_at(&session_id, archived_at.clone());
                self.session_actions
                    .recent_confirmed
                    .entry(session_id)
                    .or_default()
                    .archived_at = Some(archived_at);
                self.mark_post_ok_refresh();
            }
            Err(err) => {
                self.overview
                    .store
                    .set_session_archived_at(&session_id, prev_archived_at);
                let verb = if archived { "archive" } else { "unarchive" };
                self.request(Want::Sessions);
                self.show_toast(format!("Could not {verb} session: {err}"), ToastTone::Error);
            }
        }
    }

    pub(super) fn on_session_read_set(
        &mut self,
        session_id: String,
        unread: bool,
        seq: u64,
        result: Result<(), String>,
    ) {
        let Some((expected, confirmed, _)) = self.session_actions.read_pending.get_mut(&session_id)
        else {
            return;
        };
        if *expected != seq {
            if result.is_ok() {
                *confirmed = (unread, Some(unread));
            }
            return;
        }
        let Some((_, (prev_unread, prev_marked), _)) =
            self.session_actions.read_pending.remove(&session_id)
        else {
            return;
        };
        match result {
            Ok(()) => {
                self.session_actions
                    .recent_confirmed
                    .entry(session_id)
                    .or_default()
                    .unread = Some((unread, Some(unread)));
                self.mark_post_ok_refresh();
            }
            Err(err) => {
                self.overview
                    .store
                    .set_session_unread(&session_id, prev_unread, prev_marked);
                self.request(Want::Sessions);
                self.show_toast(
                    format!("Could not update read state: {err}"),
                    ToastTone::Error,
                );
            }
        }
    }

    pub(super) fn on_session_moved(
        &mut self,
        session_id: String,
        seq: u64,
        result: Result<Box<Session>, String>,
    ) {
        let Some((expected, confirmed, _)) = self.session_actions.move_pending.get_mut(&session_id)
        else {
            return;
        };
        if *expected != seq {
            if let Ok(updated) = result {
                *confirmed = updated.workspace_id;
            }
            return;
        }
        let Some((_, prev_ws, _)) = self.session_actions.move_pending.remove(&session_id) else {
            return;
        };
        match result {
            Ok(updated) => {
                let workspace_id = updated.workspace_id;
                self.overview
                    .store
                    .set_session_workspace_id(&session_id, workspace_id.clone());
                if self.focused_session_id() == Some(session_id.as_str()) {
                    self.sync_layout_workspace();
                }
                self.session_actions
                    .recent_confirmed
                    .entry(session_id)
                    .or_default()
                    .workspace_id = Some(workspace_id);
                self.mark_post_ok_refresh();
            }
            Err(err) => {
                self.overview
                    .store
                    .set_session_workspace_id(&session_id, prev_ws);
                if self.focused_session_id() == Some(session_id.as_str()) {
                    self.sync_layout_workspace();
                }
                self.request(Want::Sessions);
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
            batch.pending.remove(&session_id);
            match result {
                Ok(()) => self.finalize_session_delete(&session_id),
                Err(err) => {
                    batch.failed += 1;
                    batch.last_error = Some(err);
                    self.request(Want::Sessions);
                }
            }
            if batch.remaining > 0 {
                self.session_actions.bulk_delete_pending.insert(id, batch);
                return;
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

        if !self.session_actions.delete_pending.remove(&session_id) {
            return;
        }
        match result {
            Ok(()) => self.finalize_session_delete(&session_id),
            Err(err) => {
                self.request(Want::Sessions);
                self.show_toast(format!("Could not delete session: {err}"), ToastTone::Error);
            }
        }
    }
}
