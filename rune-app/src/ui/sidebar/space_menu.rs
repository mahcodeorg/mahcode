//! The workspace and project menus (`SidebarMenus.tsx`: `WorkspaceContextMenu`,
//! `ProjectContextMenu`, with `ReorderItems`), opened like the session menu.

use rune::{El, Tx};

use super::super::State;
use super::super::kit::{self, MenuAnchor, MenuEntry, MenuSpec, Theme, ToastTone, icons};
use crate::model::sidebar::order::step_move;
use crate::model::sidebar::space;
use crate::model::sidebar::types::WorkspaceKind;

pub const MENU_KEY: &str = "space-menu";
const MENU_WIDTH: f32 = 236.0;
/// "New session in primary workspace" must not be cut.
const PROJECT_MENU_WIDTH: f32 = 288.0;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Target {
    Workspace(String),
    Project(String),
}

impl Target {
    pub fn id(&self) -> &str {
        match self {
            Target::Workspace(id) | Target::Project(id) => id,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct OpenSpaceMenu {
    pub target: Target,
    pub anchor: MenuAnchor,
    pub return_focus: Option<String>,
}

impl State {
    pub fn open_space_menu(
        &mut self,
        target: Target,
        anchor: MenuAnchor,
        return_focus: Option<String>,
    ) {
        self.sidebar.space_menu = Some(OpenSpaceMenu {
            target,
            anchor,
            return_focus,
        });
    }

    pub fn close_space_menu(&mut self, tx: &mut Tx, restore_focus: bool) {
        let Some(open) = self.sidebar.space_menu.take() else {
            return;
        };
        if restore_focus && let Some(key) = open.return_focus {
            self.sidebar.focused_space = Some(open.target.id().to_owned());
            tx.return_focus(key, tx.by_keys());
        }
    }

    /// Closes the menu as its pick opens a dialog, which gives the focus back where it was.
    fn leave_space_menu_for_dialog(&mut self, tx: &mut Tx) {
        self.sidebar.space_dialog_opener = self.sidebar.space_menu.as_ref().and_then(|menu| {
            let key = menu.return_focus.clone()?;
            Some((menu.target.id().to_owned(), key))
        });
        self.close_space_menu(tx, false);
    }

    /// "Open": the workspace's most recently updated listed session, or a draft there when it
    /// has none (`mostRecentSession`).
    pub fn open_workspace(&mut self, workspace_id: &str) {
        let sessions = self.overview.store.sessions().data.unwrap_or_default();
        let latest = sessions
            .iter()
            .filter(|s| {
                let hidden = s.hidden == Some(true)
                    || s.owner_session_id.is_some() && s.hidden != Some(false);
                s.workspace_id.as_deref() == Some(workspace_id)
                    && s.parent_session_id.is_none()
                    && !hidden
                    && s.archived_at.is_none()
                    && !self.is_session_hidden(&s.id)
            })
            .max_by(|a, b| a.updated_at.cmp(&b.updated_at))
            .map(|s| s.id.clone());
        match latest {
            Some(id) => self.open_listed(&id),
            None => self.open_draft_in_workspace(workspace_id, None),
        }
    }

    fn new_session_in_primary(&mut self, project_id: &str) {
        if self.sidebar.store.workspaces_for(project_id).is_empty() {
            self.show_toast("This project has no workspace yet", ToastTone::Error);
            return;
        }
        self.open_draft_in_project(project_id);
    }
}

/// "Move up" and "Move down", under the manual order only; `None` at the end of a list.
fn moves(
    s: &State,
    workspace_id: &str,
) -> Option<[Option<crate::model::sidebar::order::OrderMove>; 2]> {
    let prefs = &s.sidebar.store.ui_state.prefs.sidebar;
    if prefs.group_by != "project" || prefs.sort != "manual" {
        return None;
    }
    let maps = super::projects::build_maps(s);
    let groups = super::projects::build_view_groups(s, &maps);
    let lists = space::siblings(&groups);
    let list = lists
        .iter()
        .find(|ids| ids.iter().any(|id| id == workspace_id));
    Some([-1, 1].map(|delta| list.and_then(|ids| step_move(ids, workspace_id, delta))))
}

fn item(
    key: &'static str,
    label: impl Into<String>,
    icon: &'static rune::Icon,
    pick: impl Fn(&mut State, &mut Tx) + 'static,
) -> MenuEntry<State> {
    MenuEntry::item(format!("space-menu-item-{key}"), label, Some(icon), pick)
}

/// An entry that closes the menu and acts.
fn act(
    key: &'static str,
    label: impl Into<String>,
    icon: &'static rune::Icon,
    run: impl Fn(&mut State, &mut Tx) + 'static,
) -> MenuEntry<State> {
    item(key, label, icon, move |s: &mut State, tx: &mut Tx| {
        s.close_space_menu(tx, true);
        run(s, tx);
    })
}

/// An entry that opens a dialog.
fn ask(
    key: &'static str,
    label: &'static str,
    icon: &'static rune::Icon,
    open: impl Fn(&mut State) + 'static,
) -> MenuEntry<State> {
    item(key, label, icon, move |s: &mut State, tx: &mut Tx| {
        s.leave_space_menu_for_dialog(tx);
        open(s);
    })
}

fn workspace_entries(s: &State, id: &str) -> Option<(String, Vec<MenuEntry<State>>)> {
    let workspace = s.workspace(id)?;
    let pinned = workspace.pinned_at.is_some();
    let archived = workspace.archived_at.is_some();
    let owned = || id.to_owned();
    let mut entries = Vec::new();

    let w = owned();
    entries.push(act("open", "Open", &icons::EXTERNAL, move |s, _| {
        s.open_workspace(&w)
    }));
    let w = owned();
    entries.push(act(
        "new-session",
        "New session here",
        &icons::SQUARE_PEN,
        move |s, _| s.open_draft_in_workspace(&w, None),
    ));
    entries.push(MenuEntry::Separator);
    let w = owned();
    entries.push(ask("rename", "Rename", &icons::PENCIL, move |s| {
        s.open_rename_workspace(&w);
    }));
    let w = owned();
    entries.push(ask("note", "Edit note…", &icons::STICKY_NOTE, move |s| {
        s.open_workspace_note(&w);
    }));
    let w = owned();
    entries.push(act(
        "pin",
        if pinned { "Unpin" } else { "Pin" },
        if pinned { &icons::PIN_OFF } else { &icons::PIN },
        move |s, _| s.toggle_pin_workspace(&w),
    ));
    if let Some([up, down]) = moves(s, id) {
        entries.push(MenuEntry::Separator);
        for (key, label, icon, mv) in [
            ("up", "Move up", &icons::ARROW_UP, up),
            ("down", "Move down", &icons::ARROW_DOWN, down),
        ] {
            let disabled = mv.is_none();
            let entry = act(key, label, icon, move |s, _| {
                if let Some(mv) = &mv {
                    s.move_workspace(mv);
                }
            });
            entries.push(entry.disabled(disabled));
        }
    }
    entries.push(MenuEntry::Separator);
    let path = workspace.path.clone();
    entries.push(act("copy-path", "Copy path", &icons::COPY, move |s, tx| {
        tx.copy(path.clone());
        s.show_toast("Path copied", ToastTone::Info);
    }));
    if let Some(branch) = workspace.git.as_ref().and_then(|g| g.branch.clone())
        && !branch.is_empty()
    {
        entries.push(act(
            "copy-branch",
            "Copy branch",
            &icons::GIT_BRANCH,
            move |s, tx| {
                tx.copy(branch.clone());
                s.show_toast("Branch copied", ToastTone::Info);
            },
        ));
    }
    entries.push(MenuEntry::Separator);
    let w = owned();
    entries.push(act(
        "archive",
        if archived { "Unarchive" } else { "Archive" },
        if archived {
            &icons::ARCHIVE_RESTORE
        } else {
            &icons::ARCHIVE
        },
        move |s, _| s.toggle_archive_workspace(&w),
    ));
    if workspace.kind == WorkspaceKind::Managed {
        let w = owned();
        entries.push(
            ask("delete", "Delete…", &icons::TRASH, move |s| {
                s.open_delete_workspace(&w);
            })
            .danger(true),
        );
    }
    Some((format!("Actions for {}", workspace.title()), entries))
}

fn project_entries(s: &State, id: &str) -> Option<(String, Vec<MenuEntry<State>>)> {
    let project = s.sidebar.store.projects.iter().find(|p| p.id == id)?;
    let (p, r) = (id.to_owned(), id.to_owned());
    let entries = vec![
        act(
            "new-primary",
            "New session in primary workspace",
            &icons::SQUARE_PEN,
            move |s, _| s.new_session_in_primary(&p),
        ),
        MenuEntry::Separator,
        ask("remove", "Remove project", &icons::TRASH, move |s| {
            s.open_remove_project(&r);
        })
        .danger(true),
    ];
    Some((format!("{} actions", project.name), entries))
}

/// Renders the open workspace or project menu, if any.
pub fn overlay(s: &State, theme: &Theme) -> Option<El> {
    let open = s.sidebar.space_menu.as_ref()?;
    let (label, entries) = match &open.target {
        Target::Workspace(id) => workspace_entries(s, id)?,
        Target::Project(id) => project_entries(s, id)?,
    };
    Some(kit::menu(
        theme,
        MenuSpec {
            key: MENU_KEY,
            label: &label,
            anchor: open.anchor.clone(),
            width: match open.target {
                Target::Project(_) => PROJECT_MENU_WIDTH,
                Target::Workspace(_) => MENU_WIDTH,
            },
        },
        entries,
        |s: &mut State, tx: &mut Tx| s.close_space_menu(tx, true),
    ))
}
