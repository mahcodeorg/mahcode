//! "New workspace" (`sidebar/NewWorkspaceDialog.tsx`, `submitNewWorkspace`).

use rune::{El, ScrollSpec, TextEdit, Tx, col, text};

use super::super::kit::{self, Dialog, Theme, size, space};
use super::super::{Request, State};
use super::form::{self, Entry};
use crate::model::create::api::{CreatedWorkspace, WorkspaceFields};
use crate::model::sidebar::api::Want;

const KEY: &str = "new-workspace";
const PROJECT_KEY: &str = "new-workspace-project";

#[derive(Debug, Default)]
pub struct WorkspaceDialog {
    pub project_id: String,
    pub name: TextEdit,
    pub branch: TextEdit,
    pub base_ref: TextEdit,
    pub note: TextEdit,
    /// The request on its way.
    pub pending: Option<u64>,
    pub error: Option<String>,
    /// The list of projects is open.
    pub choosing: bool,
}

fn trimmed(edit: &TextEdit) -> Option<String> {
    Some(edit.text.trim())
        .filter(|t| !t.is_empty())
        .map(str::to_owned)
}

impl State {
    /// The project of what is in front, which the web starts its dialogs on.
    pub(in crate::ui) fn front_project(&self) -> Option<String> {
        if let Some(target) = self.new_session_target() {
            return target.project_id.clone();
        }
        let id = self.chat_id()?;
        let session = self.overview.store.session(&id)?;
        Some(session.project_id.clone()).filter(|p| !p.is_empty())
    }

    pub fn open_new_workspace(&mut self, project_id: Option<&str>) {
        let listed = |id: &str| {
            self.sidebar
                .store
                .projects
                .iter()
                .any(|p| p.id == id && p.hidden_at.is_none())
        };
        let chosen = project_id
            .map(str::to_owned)
            .or_else(|| self.front_project())
            .filter(|id| listed(id))
            .or_else(|| {
                self.sidebar
                    .store
                    .projects
                    .iter()
                    .find(|p| p.hidden_at.is_none())
                    .map(|p| p.id.clone())
            });
        self.sidebar.workspace_dialog = Some(Box::new(WorkspaceDialog {
            project_id: chosen.unwrap_or_default(),
            ..WorkspaceDialog::default()
        }));
    }

    /// Not while the request runs, as in the web.
    pub fn close_new_workspace(&mut self) {
        if self
            .sidebar
            .workspace_dialog
            .as_ref()
            .is_some_and(|d| d.pending.is_none())
        {
            self.sidebar.workspace_dialog = None;
        }
    }

    pub fn submit_new_workspace(&mut self) {
        let token = self.new_sessions.next_token();
        let Some(dialog) = &mut self.sidebar.workspace_dialog else {
            return;
        };
        if dialog.pending.is_some() || dialog.project_id.is_empty() {
            return;
        }
        dialog.pending = Some(token);
        dialog.error = None;
        dialog.choosing = false;
        let fields = WorkspaceFields {
            name: trimmed(&dialog.name),
            branch: trimmed(&dialog.branch),
            base_ref: trimmed(&dialog.base_ref),
            note: trimmed(&dialog.note),
        };
        let project_id = dialog.project_id.clone();
        self.ask(Request::CreateWorkspace {
            token,
            project_id,
            fields,
        });
    }

    pub(in crate::ui) fn workspace_created(
        &mut self,
        token: u64,
        result: Result<Box<CreatedWorkspace>, String>,
    ) {
        let Some(dialog) = &mut self.sidebar.workspace_dialog else {
            return;
        };
        if dialog.pending != Some(token) {
            return;
        }
        let created = match result {
            Ok(created) => created,
            Err(error) => {
                dialog.pending = None;
                dialog.error = Some(error);
                return;
            }
        };
        self.sidebar.workspace_dialog = None;
        let workspace = created.workspace;
        let (id, project_id) = (workspace.id.clone(), workspace.project_id.clone());
        let store = &mut self.sidebar.store;
        let list = store.workspaces.entry(project_id.clone()).or_default();
        match list.iter_mut().find(|w| w.id == id) {
            Some(listed) => *listed = workspace,
            None => list.push(workspace),
        }
        store.revision = store.revision.wrapping_add(1);
        self.sidebar
            .collapsed
            .remove(&format!("project:{project_id}"));
        self.read_sidebar(Want::Workspaces(project_id));
        self.open_draft_in_workspace(&id, None);
    }
}

fn project_names(s: &State) -> Vec<(&str, &str)> {
    s.sidebar
        .store
        .projects
        .iter()
        .filter(|p| p.hidden_at.is_none())
        .map(|p| (p.id.as_str(), p.name.as_str()))
        .collect()
}

fn options<'a>(names: &[(&'a str, &'a str)]) -> Vec<kit::SelectOption<'a>> {
    names
        .iter()
        .map(|(value, label)| kit::SelectOption { value, label })
        .collect()
}

fn submit(s: &mut State, _: &mut Tx) {
    s.submit_new_workspace();
}

/// The open dialog's field; the dialog is on screen while its fields are.
fn edit(s: &mut State, pick: fn(&mut WorkspaceDialog) -> &mut TextEdit) -> &mut TextEdit {
    match &mut s.sidebar.workspace_dialog {
        Some(dialog) => pick(dialog),
        None => &mut s.sidebar.rename_fallback,
    }
}

pub fn dialog(s: &State, theme: &Theme, reduced_motion: bool) -> Option<El> {
    let dialog = s.sidebar.workspace_dialog.as_ref()?;
    let waiting = dialog.pending.is_some();
    let names = project_names(s);
    let project = col()
        .w_full()
        .shrink_by(0.0)
        .gap(space::XS)
        .child(
            text("Project")
                .font(theme.text(size::TINY, 500.0))
                .color(theme.muted),
        )
        .child(
            kit::select(
                theme,
                kit::Select {
                    key: PROJECT_KEY,
                    label: "Project",
                    options: &options(&names),
                    current: &dialog.project_id,
                    open: dialog.choosing,
                    disabled: waiting,
                    error: false,
                },
                |s: &mut State| {
                    if let Some(d) = &mut s.sidebar.workspace_dialog {
                        d.choosing = !d.choosing;
                    }
                },
            )
            .w_full(),
        );
    let entry = |key, label, value, placeholder, mono, edit| {
        form::field(
            theme,
            Entry {
                key,
                label,
                aside: Some("(optional)"),
                hint: None,
                value,
                placeholder,
                mono,
                waiting,
                autofocus: false,
                edit,
                submit,
            },
        )
    };
    let mut body = col()
        .key("new-workspace-body")
        .w_full()
        .min_h(0.0)
        .shrink_by(1.0)
        .px(space::L)
        .py(space::S)
        .gap(space::M)
        .scroll(ScrollSpec {
            stick_bottom: false,
        })
        .child(project)
        .child(
            entry(
                "new-workspace-name",
                "Name",
                &dialog.name,
                "Auto-generated slug",
                false,
                |s| edit(s, |d| &mut d.name),
            )
            .key("new-workspace-name-field"),
        )
        .child(entry(
            "new-workspace-branch",
            "Branch",
            &dialog.branch,
            "mahcode/<name>",
            true,
            |s| edit(s, |d| &mut d.branch),
        ))
        .child(entry(
            "new-workspace-base",
            "Base ref",
            &dialog.base_ref,
            "origin/HEAD",
            true,
            |s| edit(s, |d| &mut d.base_ref),
        ))
        .child(entry(
            "new-workspace-note",
            "Note",
            &dialog.note,
            "Short workspace note",
            false,
            |s| edit(s, |d| &mut d.note),
        ));
    if let Some(error) = &dialog.error {
        body = body.child(form::refusal(theme, KEY, error));
    }
    let footer = form::footer(
        theme,
        KEY,
        ("Create workspace", form::neutral()),
        waiting,
        reduced_motion,
        (!waiting, |s: &mut State| s.close_new_workspace()),
        |s: &mut State| s.submit_new_workspace(),
    );
    Some(kit::dialog(
        theme,
        Dialog {
            key: "new-workspace-dialog",
            title: "New workspace",
            subtitle: None,
            width: 448.0,
            body,
            footer: Some(footer),
        },
        |s: &mut State| s.close_new_workspace(),
    ))
}

/// The open list of projects; put it after the dialog.
pub fn menu(s: &State, theme: &Theme) -> Option<El> {
    let dialog = s.sidebar.workspace_dialog.as_ref()?;
    if !dialog.choosing {
        return None;
    }
    let names = project_names(s);
    let ids: Vec<String> = names.iter().map(|(id, _)| (*id).to_owned()).collect();
    Some(kit::select_menu(
        theme,
        PROJECT_KEY,
        &options(&names),
        &dialog.project_id,
        300.0,
        move |s: &mut State, i| {
            if let (Some(d), Some(id)) = (&mut s.sidebar.workspace_dialog, ids.get(i)) {
                d.project_id = id.clone();
                d.choosing = false;
            }
        },
        |s: &mut State| {
            if let Some(d) = &mut s.sidebar.workspace_dialog {
                d.choosing = false;
            }
        },
    ))
}
