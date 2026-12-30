//! Workspace and project actions (`useSidebarActions.ts`): edits show at once and go back when
//! refused, a list read before an edit does not undo it, a delete or removal is shown only once
//! the daemon answered, and nothing is ever sent twice by itself.

use std::collections::{HashMap, HashSet};

use serde_json::{Value, json};

use super::workspace_removal::{UNKNOWN_DELETE, UNKNOWN_REMOVE};
use super::{Request, State};
use crate::model::sidebar::api::Want;
use crate::model::sidebar::order::OrderMove;
use crate::model::sidebar::space;
use crate::model::sidebar::types::Workspace;
use crate::ui::kit::ToastTone;
use crate::ui::sidebar::space_dialogs::SpaceDialog;

/// One editable field of a workspace.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Field {
    Name,
    Note,
    Pinned,
    Archived,
    Order,
}

#[derive(Clone, Debug, PartialEq)]
pub enum FieldValue {
    Name(Option<String>),
    Note(String),
    Pinned(Option<String>),
    Archived(Option<String>),
    Order(Option<i64>),
}

impl FieldValue {
    fn field(&self) -> Field {
        match self {
            FieldValue::Name(_) => Field::Name,
            FieldValue::Note(_) => Field::Note,
            FieldValue::Pinned(_) => Field::Pinned,
            FieldValue::Archived(_) => Field::Archived,
            FieldValue::Order(_) => Field::Order,
        }
    }

    fn of(workspace: &Workspace, field: Field) -> Self {
        match field {
            Field::Name => FieldValue::Name(workspace.display_name.clone()),
            Field::Note => FieldValue::Note(workspace.note.clone()),
            Field::Pinned => FieldValue::Pinned(workspace.pinned_at.clone()),
            Field::Archived => FieldValue::Archived(workspace.archived_at.clone()),
            Field::Order => FieldValue::Order(workspace.sort_order),
        }
    }

    fn put(&self, workspace: &mut Workspace) {
        match self {
            FieldValue::Name(v) => workspace.display_name.clone_from(v),
            FieldValue::Note(v) => workspace.note.clone_from(v),
            FieldValue::Pinned(v) => workspace.pinned_at.clone_from(v),
            FieldValue::Archived(v) => workspace.archived_at.clone_from(v),
            FieldValue::Order(v) => workspace.sort_order = *v,
        }
    }

    /// The `PATCH` body that sets this value.
    fn body(&self) -> Value {
        match self {
            FieldValue::Name(v) => json!({ "display_name": v }),
            FieldValue::Note(v) => json!({ "note": v }),
            FieldValue::Pinned(v) => json!({ "pinned": v.is_some() }),
            FieldValue::Archived(v) => json!({ "archived": v.is_some() }),
            FieldValue::Order(v) => json!({ "sort_order": v }),
        }
    }
}

#[derive(Debug)]
pub(super) struct Pending {
    seq: u64,
    confirmed: FieldValue,
    optimistic: FieldValue,
}

/// One "Move up" or "Move down": all of its writes stand or fall together.
#[derive(Debug, Default)]
struct Move {
    /// `(workspace, order before, request)`.
    writes: Vec<(String, Option<i64>, u64)>,
    waiting: HashSet<u64>,
    failed: Option<String>,
}

#[derive(Debug, Default)]
pub struct WorkspaceActionState {
    /// Never goes back, so a late answer cannot match a newer request.
    pub(super) seq: u64,
    pub(super) pending: HashMap<(String, Field), Pending>,
    moves: Vec<Move>,
    /// Writes that only put an order back; their answer means "read again".
    restoring: HashMap<u64, String>,
    /// Confirmed a moment ago; a list read before that may arrive still.
    recent: HashMap<(String, Field), FieldValue>,
    pub(super) deleting: HashMap<u64, String>,
    pub(super) removing: HashMap<u64, String>,
    /// Deleted ids are never used again.
    pub(super) gone_workspaces: HashSet<String>,
    /// Removed, until a list without it arrives.
    pub(super) gone_projects: HashSet<String>,
}

impl WorkspaceActionState {
    pub fn reset(&mut self) {
        *self = Self {
            seq: self.seq,
            ..Self::default()
        };
    }

    pub(super) fn next_seq(&mut self) -> u64 {
        self.seq += 1;
        self.seq
    }

    pub fn delete_token(&self, workspace_id: &str) -> Option<u64> {
        let found = self.deleting.iter().find(|(_, id)| *id == workspace_id);
        found.map(|(token, _)| *token)
    }

    pub fn remove_token(&self, project_id: &str) -> Option<u64> {
        let found = self.removing.iter().find(|(_, id)| *id == project_id);
        found.map(|(token, _)| *token)
    }
}

impl State {
    pub fn workspace(&self, workspace_id: &str) -> Option<&Workspace> {
        let lists = self.sidebar.store.workspaces.values();
        lists.flatten().find(|w| w.id == workspace_id)
    }

    fn change_workspace(&mut self, workspace_id: &str, change: impl FnOnce(&mut Workspace)) {
        let store = &mut self.sidebar.store;
        let lists = store.workspaces.values_mut();
        if let Some(workspace) = lists.flatten().find(|w| w.id == workspace_id) {
            change(workspace);
            store.revision = store.revision.wrapping_add(1);
        }
    }

    /// Shows `value` at once and sends it; returns the request's number.
    fn send_field(&mut self, workspace_id: &str, value: FieldValue) -> Option<u64> {
        let workspace = self.workspace(workspace_id)?;
        let field = value.field();
        let key = (workspace_id.to_owned(), field);
        let confirmed = match self.workspace_actions.pending.get(&key) {
            Some(pending) => pending.confirmed.clone(),
            None => FieldValue::of(workspace, field),
        };
        let seq = self.workspace_actions.next_seq();
        self.workspace_actions.recent.remove(&key);
        self.change_workspace(workspace_id, |w| value.put(w));
        let patch = value.body();
        self.workspace_actions.pending.insert(
            key,
            Pending {
                seq,
                confirmed,
                optimistic: value,
            },
        );
        self.ask(Request::PatchWorkspace {
            workspace_id: workspace_id.to_owned(),
            patch,
            seq,
        });
        Some(seq)
    }

    pub fn rename_workspace(&mut self, workspace_id: &str, name: &str) {
        let name = Some(name.trim().to_owned()).filter(|n| !n.is_empty());
        self.send_field(workspace_id, FieldValue::Name(name));
    }

    pub fn set_workspace_note(&mut self, workspace_id: &str, note: &str) {
        self.send_field(workspace_id, FieldValue::Note(note.trim().to_owned()));
    }

    pub fn toggle_pin_workspace(&mut self, workspace_id: &str) {
        let Some(workspace) = self.workspace(workspace_id) else {
            return;
        };
        let pinned = workspace.pinned_at.is_none();
        let at = pinned.then(|| chrono::Utc::now().to_rfc3339());
        self.send_field(workspace_id, FieldValue::Pinned(at));
    }

    pub fn toggle_archive_workspace(&mut self, workspace_id: &str) {
        let Some(workspace) = self.workspace(workspace_id) else {
            return;
        };
        let archive = workspace.archived_at.is_none();
        let at = archive.then(|| chrono::Utc::now().to_rfc3339());
        self.send_field(workspace_id, FieldValue::Archived(at));
    }

    pub fn move_workspace(&mut self, mv: &OrderMove) {
        let Some(project_id) = self.workspace(&mv.id).map(|w| w.project_id.clone()) else {
            return;
        };
        let writes: Vec<(String, Option<i64>, i64)> =
            space::plan_move(self.sidebar.store.workspaces_for(&project_id), mv)
                .into_iter()
                .map(|(w, order)| (w.id.clone(), w.sort_order, order))
                .collect();
        let mut batch = Move::default();
        for (id, before, order) in writes {
            if let Some(seq) = self.send_field(&id, FieldValue::Order(Some(order))) {
                batch.writes.push((id, before, seq));
                batch.waiting.insert(seq);
            }
        }
        if !batch.writes.is_empty() {
            self.workspace_actions.moves.push(batch);
        }
    }

    pub(super) fn on_workspace_patched(
        &mut self,
        workspace_id: String,
        seq: u64,
        result: Result<Box<Workspace>, String>,
    ) {
        if let Some(project_id) = self.workspace_actions.restoring.remove(&seq) {
            self.read_sidebar(Want::Workspaces(project_id));
            return;
        }
        let key = self
            .workspace_actions
            .pending
            .iter()
            .find(|((id, _), p)| *id == workspace_id && p.seq == seq)
            .map(|(key, _)| key.clone());
        let in_move = self
            .workspace_actions
            .moves
            .iter()
            .position(|m| m.waiting.contains(&seq));
        if let Some(at) = in_move {
            let batch = &mut self.workspace_actions.moves[at];
            batch.waiting.remove(&seq);
            if let Err(error) = &result {
                batch.failed.get_or_insert_with(|| error.clone());
            }
        }
        match key {
            Some(key) => {
                let Some(pending) = self.workspace_actions.pending.remove(&key) else {
                    return;
                };
                match result {
                    Ok(saved) => {
                        let value = FieldValue::of(&saved, key.1);
                        self.change_workspace(&workspace_id, |w| value.put(w));
                        self.workspace_actions.recent.insert(key, value);
                        self.reread_workspace(&workspace_id);
                    }
                    Err(error) => {
                        self.change_workspace(&workspace_id, |w| pending.confirmed.put(w));
                        self.reread_workspace(&workspace_id);
                        // A move says it once, when all its writes are back.
                        if in_move.is_none() {
                            let message = format!("Could not update workspace: {error}");
                            self.show_toast(message, ToastTone::Error);
                        }
                    }
                }
            }
            // An older write of a field that was changed again: what it saved is now confirmed.
            None => {
                if let Ok(saved) = result {
                    for ((id, field), pending) in &mut self.workspace_actions.pending {
                        if *id == workspace_id {
                            pending.confirmed = FieldValue::of(&saved, *field);
                        }
                    }
                }
            }
        }
        self.finish_moves();
    }

    fn finish_moves(&mut self) {
        let (done, waiting): (Vec<Move>, Vec<Move>) =
            std::mem::take(&mut self.workspace_actions.moves)
                .into_iter()
                .partition(|m| m.waiting.is_empty());
        self.workspace_actions.moves = waiting;
        for batch in done {
            let Some(error) = batch.failed else {
                continue;
            };
            // Put back the whole move, the writes that did land too.
            for (id, before, _) in batch.writes {
                let Some(project_id) = self.workspace(&id).map(|w| w.project_id.clone()) else {
                    continue;
                };
                self.workspace_actions
                    .recent
                    .remove(&(id.clone(), Field::Order));
                self.change_workspace(&id, |w| w.sort_order = before);
                let seq = self.workspace_actions.next_seq();
                self.workspace_actions.restoring.insert(seq, project_id);
                self.ask(Request::PatchWorkspace {
                    workspace_id: id,
                    patch: FieldValue::Order(before).body(),
                    seq,
                });
            }
            let message = format!("Could not reorder workspaces: {error}");
            self.show_toast(message, ToastTone::Error);
        }
    }

    pub(super) fn reread_workspace(&mut self, workspace_id: &str) {
        if let Some(project_id) = self.workspace(workspace_id).map(|w| w.project_id.clone()) {
            self.read_sidebar(Want::Workspaces(project_id));
        }
    }

    /// Keeps edits over a list that was read before them, and takes out what is gone.
    pub(in crate::ui) fn on_spaces_list_arrived(&mut self, want: &Want) {
        match want {
            Want::Projects => {
                let store = &mut self.sidebar.store;
                let listed: HashSet<&str> = store.projects.iter().map(|p| p.id.as_str()).collect();
                let gone = &mut self.workspace_actions.gone_projects;
                gone.retain(|id| listed.contains(id.as_str()));
                store.projects.retain(|p| !gone.contains(&p.id));
            }
            Want::Workspaces(project_id) => {
                let actions = &mut self.workspace_actions;
                let store = &mut self.sidebar.store;
                let Some(list) = store.workspaces.get_mut(project_id) else {
                    return;
                };
                list.retain(|w| !actions.gone_workspaces.contains(&w.id));
                for workspace in list {
                    for ((id, _), value) in &actions.recent {
                        if *id == workspace.id {
                            value.put(workspace);
                        }
                    }
                    for ((id, _), pending) in &actions.pending {
                        if *id == workspace.id {
                            pending.optimistic.put(workspace);
                        }
                    }
                    // One list is enough: the next one was asked for after the answer.
                    actions.recent.retain(|(id, _), _| *id != workspace.id);
                }
            }
            _ => return,
        }
        self.forget_gone_spaces();
    }

    /// Closes the menu and dialogs, and the draft, of what is no longer listed.
    pub(super) fn forget_gone_spaces(&mut self) {
        if !self.sidebar.store.projects_loaded {
            return;
        }
        let projects: HashSet<String> = self
            .sidebar
            .store
            .projects
            .iter()
            .map(|p| p.id.clone())
            .collect();
        let known_project = |id: &str| projects.contains(id);
        let gone_workspace = |s: &State, id: &str| s.workspace(id).is_none();
        if let Some(menu) = &self.sidebar.space_menu {
            let gone = match &menu.target {
                super::super::sidebar::space_menu::Target::Workspace(id) => {
                    gone_workspace(self, id)
                }
                super::super::sidebar::space_menu::Target::Project(id) => !known_project(id),
            };
            if gone {
                self.sidebar.space_menu = None;
            }
        }
        let gone = match &self.sidebar.space_dialog {
            Some(SpaceDialog::Rename { workspace_id, .. })
            | Some(SpaceDialog::Note { workspace_id, .. }) => gone_workspace(self, workspace_id),
            // A question whose request is on its way stays until the answer.
            Some(SpaceDialog::Delete { workspace_id, .. }) => {
                self.workspace_actions.delete_token(workspace_id).is_none()
                    && gone_workspace(self, workspace_id)
            }
            Some(SpaceDialog::Remove { project_id, .. }) => {
                self.workspace_actions.remove_token(project_id).is_none()
                    && !known_project(project_id)
            }
            None => false,
        };
        if gone {
            self.sidebar.space_dialog = None;
        }
        let draft_gone = self
            .new_sessions
            .target
            .as_ref()
            .and_then(|t| t.project_id.as_deref())
            .is_some_and(|id| !known_project(id));
        if draft_gone {
            self.drop_draft();
        }
    }

    /// What to say when the connection is restarted with a delete or removal unanswered.
    pub(super) fn unanswered_removal(&self) -> Option<&'static str> {
        if !self.workspace_actions.deleting.is_empty() {
            Some(UNKNOWN_DELETE)
        } else if !self.workspace_actions.removing.is_empty() {
            Some(UNKNOWN_REMOVE)
        } else {
            None
        }
    }
}
