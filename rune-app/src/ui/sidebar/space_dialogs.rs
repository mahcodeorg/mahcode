//! Rename, note, delete and remove dialogs of workspaces and projects (`SidebarDialogs.tsx`,
//! `RemoveProjectDialog.tsx`).

use rune::{El, TextEdit, Tx, col, el, row, text};

use super::super::State;
use super::super::kit::{self, Dialog, Look, Theme, icons, radius, size, space};
use super::form::{self, Entry};
use crate::model::sidebar::space as logic;

pub const RENAME_KEY: &str = "rename-workspace-dialog";
pub const NOTE_KEY: &str = "note-workspace-dialog";
pub const DELETE_KEY: &str = "delete-workspace-dialog";
pub const REMOVE_KEY: &str = "remove-project-dialog";

#[derive(Debug)]
pub enum SpaceDialog {
    Rename {
        workspace_id: String,
        value: Box<TextEdit>,
    },
    Note {
        workspace_id: String,
        value: Box<TextEdit>,
    },
    Delete {
        workspace_id: String,
        /// The daemon found uncommitted files: the next press forces.
        force: bool,
        error: Option<String>,
    },
    Remove {
        project_id: String,
        /// Sessions there were when removal was asked for, to count progress against.
        initial: usize,
        error: Option<String>,
    },
}

impl State {
    pub fn open_rename_workspace(&mut self, workspace_id: &str) {
        let Some(workspace) = self.workspace(workspace_id) else {
            return;
        };
        let value = workspace.display_name.clone().unwrap_or_default();
        self.sidebar.space_dialog = Some(SpaceDialog::Rename {
            workspace_id: workspace_id.to_owned(),
            value: Box::new(TextEdit::new(value)),
        });
    }

    pub fn open_workspace_note(&mut self, workspace_id: &str) {
        let Some(workspace) = self.workspace(workspace_id) else {
            return;
        };
        let value = workspace.note.clone();
        self.sidebar.space_dialog = Some(SpaceDialog::Note {
            workspace_id: workspace_id.to_owned(),
            value: Box::new(TextEdit::new(value)),
        });
    }

    pub fn open_delete_workspace(&mut self, workspace_id: &str) {
        if self.workspace(workspace_id).is_none() {
            return;
        }
        self.sidebar.space_dialog = Some(SpaceDialog::Delete {
            workspace_id: workspace_id.to_owned(),
            force: false,
            error: None,
        });
    }

    pub fn open_remove_project(&mut self, project_id: &str) {
        self.sidebar.space_dialog = Some(SpaceDialog::Remove {
            project_id: project_id.to_owned(),
            initial: 0,
            error: None,
        });
    }

    /// The close button, Cancel and Escape. A removal on its way keeps its dialog, as in the web.
    pub fn close_space_dialog(&mut self, tx: &mut Tx) {
        if let Some(SpaceDialog::Remove { project_id, .. }) = &self.sidebar.space_dialog
            && self.workspace_actions.remove_token(project_id).is_some()
        {
            return;
        }
        self.sidebar.space_dialog = None;
        if let Some((id, key)) = self.sidebar.space_dialog_opener.take() {
            self.sidebar.focused_space = Some(id);
            tx.return_focus(key, tx.by_keys());
        }
    }

    /// Save of the rename or note dialog; an unchanged value only closes it.
    fn submit_space_text(&mut self, tx: &mut Tx) {
        match &self.sidebar.space_dialog {
            Some(SpaceDialog::Rename {
                workspace_id,
                value,
            }) => {
                let (id, next) = (workspace_id.clone(), value.text.trim().to_owned());
                let same = self
                    .workspace(&id)
                    .is_some_and(|w| w.display_name.as_deref().unwrap_or_default().trim() == next);
                if !same {
                    self.rename_workspace(&id, &next);
                }
            }
            Some(SpaceDialog::Note {
                workspace_id,
                value,
            }) => {
                let (id, next) = (workspace_id.clone(), value.text.trim().to_owned());
                if self.workspace(&id).is_some_and(|w| w.note.trim() != next) {
                    self.set_workspace_note(&id, &next);
                }
            }
            _ => return,
        }
        self.close_space_dialog(tx);
    }
}

fn edit(s: &mut State) -> &mut TextEdit {
    match &mut s.sidebar.space_dialog {
        Some(SpaceDialog::Rename { value, .. } | SpaceDialog::Note { value, .. }) => value,
        _ => &mut s.sidebar.rename_fallback,
    }
}

fn submit(s: &mut State, tx: &mut Tx) {
    s.submit_space_text(tx);
}

fn footer_row(theme: &Theme, key: &str, cancel: bool, action: El) -> El {
    let mut cancel_button = kit::small_button(
        theme,
        &format!("{key}-cancel"),
        None,
        "Cancel",
        Look::Quiet,
        |s: &mut State, tx: &mut Tx| s.close_space_dialog(tx),
    );
    if !cancel {
        cancel_button = cancel_button.disabled(true).opacity(0.5);
    }
    row()
        .w_full()
        .shrink_by(0.0)
        .px(space::L)
        .pb(space::L)
        .pt(space::S)
        .gap(space::S)
        .justify_end()
        .center_y()
        .child(cancel_button)
        .child(action)
}

/// The delete or remove button, with a ring while its request runs.
fn danger_button(
    theme: &Theme,
    key: &str,
    label: &str,
    waiting: bool,
    reduced_motion: bool,
    press: fn(&mut State),
) -> El {
    let ink = theme.danger;
    let mut button = kit::small_button(
        theme,
        &format!("{key}-confirm"),
        (!waiting).then_some(&icons::TRASH),
        label,
        Look::Danger,
        press,
    )
    .autofocus();
    if waiting {
        // Not `disabled`: that would drop the keyboard's focus. A second press is refused.
        button = button
            .opacity(0.6)
            .child(kit::spinner_ring(theme, 12.0, ink, reduced_motion));
    }
    button
}

fn body_column(narrow: bool) -> El {
    col()
        .w_full()
        .min_h(0.0)
        .px(space::L)
        .pt(if narrow { space::L } else { 0.0 })
        .pb(space::M)
        .gap(space::M)
}

fn paragraph(theme: &Theme, words: String) -> El {
    text(words)
        .font(theme.text(size::SMALL, 450.0))
        .color(theme.fg)
        .wrap()
        .w_full()
}

/// A tinted box of warnings; `raw` is the daemon's own words, set in mono as the web does.
fn boxed(theme: &Theme, key: &str, tone: rune::Color, lines: Vec<String>, raw: Option<&str>) -> El {
    let mut out = col()
        .key(key.to_owned())
        .w_full()
        .shrink_by(0.0)
        .px(space::M)
        .py(space::S)
        .gap(space::XS)
        .radius(radius::L)
        .fill(tone.alpha(0.08))
        .border(1.0, tone.alpha(0.30))
        .role("alert");
    for line in lines {
        out = out.child(
            text(line)
                .font(theme.text(size::TINY, 450.0))
                .color(tone)
                .wrap()
                .w_full(),
        );
    }
    out.children(raw.map(|words| {
        text(words.to_owned())
            .font(theme.mono(size::TINY))
            .color(tone)
            .wrap()
            .w_full()
    }))
}

fn text_prompt(
    theme: &Theme,
    narrow: bool,
    (key, title, label, placeholder): (&'static str, &str, &str, &str),
    value: &TextEdit,
) -> El {
    let body = body_column(narrow).child(form::field(
        theme,
        Entry {
            key: "space-text-input",
            label,
            aside: None,
            hint: None,
            value,
            placeholder,
            mono: false,
            waiting: false,
            autofocus: true,
            edit,
            submit,
        },
    ));
    let save = kit::small_button(
        theme,
        &format!("{key}-save"),
        None,
        "Save",
        Look::Accent,
        submit,
    );
    kit::sheet_dialog_tx(
        theme,
        Dialog {
            key,
            title,
            subtitle: None,
            width: 420.0,
            body,
            footer: Some(footer_row(theme, key, true, save)),
        },
        narrow,
        |s: &mut State, tx: &mut Tx| s.close_space_dialog(tx),
    )
}

fn delete_dialog(
    s: &State,
    theme: &Theme,
    narrow: bool,
    reduced_motion: bool,
    (workspace_id, force, error): (&str, bool, Option<&str>),
) -> Option<El> {
    let workspace = s.workspace(workspace_id);
    let waiting = s.workspace_actions.delete_token(workspace_id).is_some();
    // Its live event may take the workspace from the list before the answer is in.
    let name = workspace.map(|w| w.title().to_owned()).unwrap_or_default();
    let mut body = body_column(narrow).child(paragraph(
        theme,
        format!(
            "Delete ‘{name}’? Its worktree is removed from disk and its sessions move to the primary workspace."
        ),
    ));
    if force {
        let lines = vec![
            "This worktree has modified or untracked files.".to_owned(),
            "Force deleting will permanently discard those uncommitted changes and remove the worktree and its branch.".to_owned(),
        ];
        let key = "delete-workspace-dirty";
        body = body.child(boxed(theme, key, theme.danger, lines, error));
    } else if let Some(error) = error {
        body = body.child(form::refusal(theme, DELETE_KEY, error));
    }
    let action = danger_button(
        theme,
        DELETE_KEY,
        if force { "Force delete" } else { "Delete" },
        waiting,
        reduced_motion,
        |s: &mut State| s.confirm_delete_workspace(),
    );
    Some(kit::sheet_dialog_tx(
        theme,
        Dialog {
            key: DELETE_KEY,
            title: "Delete workspace",
            subtitle: None,
            width: 420.0,
            body,
            footer: Some(footer_row(theme, DELETE_KEY, !waiting, action)),
        },
        narrow,
        |s: &mut State, tx: &mut Tx| s.close_space_dialog(tx),
    ))
}

/// `RemoveProjectProgress`: how many of the project's sessions are already gone.
fn progress(theme: &Theme, initial: usize, current: usize) -> El {
    let removed = initial.saturating_sub(current);
    let ratio = if initial > 0 {
        removed as f32 / initial as f32
    } else {
        0.0
    };
    let line = if initial == 0 {
        "Removing project…".to_owned()
    } else if removed < initial {
        format!("Removing sessions ({removed} / {initial})…")
    } else {
        "Finishing project cleanup…".to_owned()
    };
    let percent = (initial > 0).then(|| format!("{}%", (ratio * 100.0).round()));
    let mut head = row().w_full().gap(space::S).child(
        text(line)
            .font(theme.text(size::TINY, 450.0))
            .color(theme.muted)
            .grow(1.0)
            .min_w(0.0),
    );
    if let Some(percent) = percent {
        head = head.child(
            text(percent)
                .font(theme.text(size::TINY, 450.0))
                .color(theme.muted),
        );
    }
    // Still until a session is gone: a waiting bar asks for no frames.
    let fill = if removed == 0 {
        el().w_frac(1.0).fill(theme.danger.alpha(0.40))
    } else {
        el().w_frac(ratio).fill(theme.danger)
    };
    col()
        .key("remove-project-progress")
        .w_full()
        .gap(space::XS)
        .child(head)
        .child(
            row()
                .w_full()
                .h(8.0)
                .radius(radius::PILL)
                .fill(theme.border.alpha(0.5))
                .child(fill.h(8.0).radius(radius::PILL)),
        )
}

fn remove_dialog(
    s: &State,
    theme: &Theme,
    narrow: bool,
    reduced_motion: bool,
    (project_id, initial, error): (&str, usize, Option<&str>),
) -> Option<El> {
    let waiting = s.workspace_actions.remove_token(project_id).is_some();
    let project = s.sidebar.store.projects.iter().find(|p| p.id == project_id);
    let (name, path) = project.map_or(("", ""), |p| (p.name.as_str(), p.path.as_str()));
    let sessions = s.overview.store.sessions().data.unwrap_or_default();
    let stats = logic::project_stats(sessions.iter(), project_id);
    let mut body = body_column(narrow).child(paragraph(
        theme,
        logic::remove_message(name, path, stats.sessions),
    ));
    if stats.running > 0 && !waiting {
        let (who, them) = if stats.running == 1 {
            ("A session is".to_owned(), "it")
        } else {
            (format!("{} sessions are", stats.running), "them")
        };
        let warning = format!(
            "{who} still running. Stop {them} first; the server refuses to remove a project with busy sessions."
        );
        body = body.child(boxed(
            theme,
            "remove-project-running",
            theme.warn,
            vec![warning],
            None,
        ));
    }
    if waiting {
        body = body.child(progress(theme, initial, stats.sessions));
    }
    if let Some(error) = error {
        body = body.child(form::refusal(theme, REMOVE_KEY, error));
    }
    let action = danger_button(
        theme,
        REMOVE_KEY,
        "Remove project",
        waiting,
        reduced_motion,
        |s: &mut State| s.confirm_remove_project(),
    );
    Some(kit::sheet_dialog_tx(
        theme,
        Dialog {
            key: REMOVE_KEY,
            title: "Remove project",
            subtitle: None,
            width: 420.0,
            body,
            footer: Some(footer_row(theme, REMOVE_KEY, !waiting, action)),
        },
        narrow,
        |s: &mut State, tx: &mut Tx| s.close_space_dialog(tx),
    ))
}

pub fn dialog(s: &State, theme: &Theme, narrow: bool, reduced_motion: bool) -> Option<El> {
    match s.sidebar.space_dialog.as_ref()? {
        SpaceDialog::Rename {
            workspace_id,
            value,
        } => {
            let placeholder = &s.workspace(workspace_id)?.name;
            let words = (
                RENAME_KEY,
                "Rename workspace",
                "Display name",
                placeholder.as_str(),
            );
            Some(text_prompt(theme, narrow, words, value))
        }
        SpaceDialog::Note { value, .. } => {
            let words = (
                NOTE_KEY,
                "Workspace note",
                "Note",
                "One line shown on the card",
            );
            Some(text_prompt(theme, narrow, words, value))
        }
        SpaceDialog::Delete {
            workspace_id,
            force,
            error,
        } => {
            let what = (workspace_id.as_str(), *force, error.as_deref());
            delete_dialog(s, theme, narrow, reduced_motion, what)
        }
        SpaceDialog::Remove {
            project_id,
            initial,
            error,
        } => {
            let what = (project_id.as_str(), *initial, error.as_deref());
            remove_dialog(s, theme, narrow, reduced_motion, what)
        }
    }
}
