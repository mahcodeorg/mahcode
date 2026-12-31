//! Deleting a workspace and removing a project: nothing goes before the daemon answers, and a
//! lost answer is said, never retried. What was open on the deleted thing closes.

use super::{ActivePage, Request, State};
use crate::model::settings::types::Refusal;
use crate::model::sidebar::api::Want;
use crate::model::sidebar::space;
use crate::model::sidebar::types::WorkspaceKind;
use crate::ui::kit::ToastTone;
use crate::ui::sidebar::space_dialogs::SpaceDialog;

pub(super) const UNKNOWN_DELETE: &str = "The connection was lost, so it is not known whether the workspace was deleted. Check the list before trying again.";
pub(super) const UNKNOWN_REMOVE: &str = "The connection was lost, so it is not known whether the project was removed. Check the list before trying again.";

impl State {
    pub(super) fn drop_draft(&mut self) {
        if let Some(target) = self.new_sessions.target.take() {
            self.new_sessions.texts.remove(&target.key());
            self.attachments.remove(&target.key());
        }
        if self.active_page == ActivePage::NewSession {
            self.active_page = ActivePage::Chat;
            self.picker.open = false;
            self.mark_read_if_unread();
        }
        self.save();
    }

    /// A workspace was deleted, here or elsewhere. Its sessions live on in the primary one, so
    /// their chats stay open there; a draft for it closes.
    pub(in crate::ui) fn forget_workspace(&mut self, workspace_id: &str) {
        if workspace_id.is_empty() {
            return;
        }
        self.workspace_actions
            .gone_workspaces
            .insert(workspace_id.to_owned());
        self.workspace_actions
            .pending
            .retain(|(id, _), _| id != workspace_id);
        let project_id = self.workspace(workspace_id).map(|w| w.project_id.clone());
        let primary = project_id.as_deref().and_then(|p| {
            let own = self.sidebar.store.workspaces_for(p);
            let primary = own.iter().find(|w| w.kind == WorkspaceKind::Primary);
            primary.map(|w| w.id.clone())
        });
        if let Some(project_id) = &project_id {
            let store = &mut self.sidebar.store;
            if let Some(list) = store.workspaces.get_mut(project_id) {
                list.retain(|w| w.id != workspace_id);
                store.revision = store.revision.wrapping_add(1);
            }
        }
        if let Some(primary) = primary {
            let moved: Vec<String> = self
                .overview
                .store
                .sessions()
                .data
                .unwrap_or_default()
                .iter()
                .filter(|s| s.workspace_id.as_deref() == Some(workspace_id))
                .map(|s| s.id.clone())
                .collect();
            for id in moved {
                self.overview
                    .store
                    .set_session_workspace_id(&id, Some(primary.clone()));
            }
        }
        let ui = &mut self.sidebar.store.ui_state;
        if ui.active_workspace_id.as_deref() == Some(workspace_id) {
            ui.active_workspace_id = None;
        }
        if self
            .new_sessions
            .target
            .as_ref()
            .is_some_and(|t| t.workspace_id.as_deref() == Some(workspace_id))
        {
            self.drop_draft();
        }
        // The layout on screen belonged to it: nothing of it is saved any more.
        if self.layout_sync.workspace_id.as_deref() == Some(workspace_id) {
            self.layout_sync.reset();
            self.tab_ui.closed_tabs.clear();
            self.sync_layout_workspace();
        }
        self.forget_gone_spaces();
        self.mark_post_ok_refresh();
    }

    /// A project was removed with `sessions`; its open chats, tabs and draft close.
    fn forget_project(&mut self, project_id: &str, sessions: &[String]) {
        self.workspace_actions
            .gone_projects
            .insert(project_id.to_owned());
        for id in sessions {
            self.finalize_session_delete(id);
        }
        let store = &mut self.sidebar.store;
        store.projects.retain(|p| p.id != project_id);
        store.workspaces.remove(project_id);
        store.revision = store.revision.wrapping_add(1);
        self.forget_gone_spaces();
        self.read_sidebar(Want::Projects);
        self.mark_post_ok_refresh();
    }

    /// The delete button of the open question.
    pub fn confirm_delete_workspace(&mut self) {
        let Some(SpaceDialog::Delete {
            workspace_id,
            force,
            error,
        }) = &mut self.sidebar.space_dialog
        else {
            return;
        };
        if self.workspace_actions.delete_token(workspace_id).is_some() {
            return;
        }
        *error = None;
        let (workspace_id, force) = (workspace_id.clone(), *force);
        let token = self.workspace_actions.next_seq();
        self.workspace_actions
            .deleting
            .insert(token, workspace_id.clone());
        self.ask(Request::DeleteWorkspace {
            workspace_id,
            force,
            token,
        });
    }

    pub(super) fn on_workspace_delete_reply(
        &mut self,
        workspace_id: String,
        token: u64,
        result: Result<(), Refusal>,
    ) {
        if self.workspace_actions.deleting.remove(&token).is_none() {
            return;
        }
        let shown = matches!(&self.sidebar.space_dialog,
            Some(SpaceDialog::Delete { workspace_id: id, .. }) if *id == workspace_id);
        match result {
            Ok(()) => {
                if shown {
                    self.sidebar.space_dialog = None;
                }
                let project_id = self.workspace(&workspace_id).map(|w| w.project_id.clone());
                self.forget_workspace(&workspace_id);
                if let Some(project_id) = project_id {
                    self.read_sidebar(Want::Workspaces(project_id));
                }
            }
            Err(refusal) => {
                let unreached = refusal.status == 0;
                let message = if unreached {
                    UNKNOWN_DELETE.to_owned()
                } else {
                    refusal.message.clone()
                };
                self.reread_workspace(&workspace_id);
                self.mark_post_ok_refresh();
                if let Some(SpaceDialog::Delete {
                    workspace_id: id,
                    force,
                    error,
                }) = &mut self.sidebar.space_dialog
                    && *id == workspace_id
                {
                    *force |= !unreached && space::is_dirty(&refusal);
                    *error = Some(message);
                } else {
                    let message = format!("Could not delete workspace: {message}");
                    self.show_toast(message, ToastTone::Error);
                }
            }
        }
    }

    /// The remove button of the open question.
    pub fn confirm_remove_project(&mut self) {
        let Some(SpaceDialog::Remove {
            project_id,
            initial,
            error,
        }) = &mut self.sidebar.space_dialog
        else {
            return;
        };
        if self.workspace_actions.remove_token(project_id).is_some() {
            return;
        }
        *error = None;
        let project_id = project_id.clone();
        let sessions = self.overview.store.sessions().data.unwrap_or_default();
        *initial = space::project_stats(sessions.iter(), &project_id).sessions;
        let token = self.workspace_actions.next_seq();
        self.workspace_actions
            .removing
            .insert(token, project_id.clone());
        self.ask(Request::DeleteProject { project_id, token });
    }

    pub(super) fn on_project_delete_reply(
        &mut self,
        project_id: String,
        token: u64,
        result: Result<Vec<String>, Refusal>,
    ) {
        if self.workspace_actions.removing.remove(&token).is_none() {
            return;
        }
        let name = self
            .sidebar
            .store
            .projects
            .iter()
            .find(|p| p.id == project_id)
            .map(|p| p.name.clone())
            .unwrap_or_default();
        let shown = matches!(&self.sidebar.space_dialog,
            Some(SpaceDialog::Remove { project_id: id, .. }) if *id == project_id);
        let close = |s: &mut State| {
            if shown {
                s.sidebar.space_dialog = None;
            }
        };
        match result {
            Ok(sessions) => {
                close(self);
                self.forget_project(&project_id, &sessions);
                self.show_toast(format!("Removed {name}"), ToastTone::Info);
            }
            // Already gone, removed from another client.
            Err(refusal) if refusal.status == 404 => {
                close(self);
                self.forget_project(&project_id, &[]);
            }
            Err(refusal) => {
                let message = match refusal.status {
                    0 => UNKNOWN_REMOVE.to_owned(),
                    409 => format!(
                        "A session in {name} is still running. Stop it, then remove the project."
                    ),
                    405 => "This server cannot remove projects yet; update the mahcode daemon."
                        .to_owned(),
                    _ => format!("Could not remove project: {}", refusal.message),
                };
                self.read_sidebar(Want::Projects);
                self.mark_post_ok_refresh();
                match &mut self.sidebar.space_dialog {
                    Some(SpaceDialog::Remove {
                        project_id: id,
                        error,
                        ..
                    }) if *id == project_id => *error = Some(message),
                    _ => self.show_toast(message, ToastTone::Error),
                }
            }
        }
    }
}
