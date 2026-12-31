//! "New project" and "New session" (`layout/NewSessionDialog.tsx`): pick a project, or register
//! a folder of the server as one.

use rune::{El, ScrollSpec, TextEdit, Tx, col, row, text};

use super::super::kit::{self, Dialog, Theme, focusable, icons, radius, size, space};
use super::super::{Request, State};
use super::form::{self, Entry};
use crate::model::create::paths;
use crate::model::sidebar::api::Want;
use crate::model::sidebar::types::Project;

const KEY: &str = "new-project";

#[derive(Debug, Default)]
pub struct ProjectDialog {
    /// Opened to register a folder, which only changes the words.
    pub register: bool,
    /// The chosen project; `None` is "Register a project".
    pub choice: Option<String>,
    pub path: TextEdit,
    pub name: TextEdit,
    pub error: Option<String>,
}

fn shown(s: &State) -> impl DoubleEndedIterator<Item = &Project> {
    s.sidebar
        .store
        .projects
        .iter()
        .filter(|p| p.hidden_at.is_none())
}

impl State {
    /// `register` starts on the folder form, else on the project in front.
    pub fn open_new_project(&mut self, register: bool) {
        let choice = (!register)
            .then(|| {
                self.front_project()
                    .filter(|id| shown(self).any(|p| p.id == *id))
                    .or_else(|| shown(self).next_back().map(|p| p.id.clone()))
            })
            .flatten();
        self.sidebar.project_dialog = Some(Box::new(ProjectDialog {
            register,
            choice,
            ..ProjectDialog::default()
        }));
        if self.health.is_none() {
            self.ask(Request::Health);
        }
    }

    /// Allowed while the request runs, as in the web; the project still shows up in the menu.
    pub fn close_new_project(&mut self) {
        self.sidebar.project_dialog = None;
    }

    fn server_os(&self) -> Option<&str> {
        self.health
            .as_ref()
            .map(|h| h.os.as_str())
            .filter(|os| !os.is_empty())
    }

    pub fn submit_new_project(&mut self) {
        if self.sidebar.project_pending.is_some() {
            return;
        }
        let os = self.server_os().map(str::to_owned);
        let Some(dialog) = &mut self.sidebar.project_dialog else {
            return;
        };
        if let Some(id) = dialog.choice.clone() {
            self.sidebar.project_dialog = None;
            self.open_draft_in_project(&id);
            return;
        }
        let path = paths::unquote(&dialog.path.text).to_owned();
        if !paths::is_absolute(&path, os.as_deref()) {
            dialog.error = Some("Enter an absolute directory path on the server.".to_owned());
            return;
        }
        let name = match dialog.name.text.trim() {
            "" => paths::base_name(&path).to_owned(),
            typed => typed.to_owned(),
        };
        dialog.error = None;
        let token = self.new_sessions.next_token();
        self.sidebar.project_pending = Some(token);
        self.ask(Request::CreateProject { token, path, name });
    }

    pub(in crate::ui) fn project_created(
        &mut self,
        token: u64,
        result: Result<Box<Project>, String>,
    ) {
        if self.sidebar.project_pending != Some(token) {
            return;
        }
        self.sidebar.project_pending = None;
        let project = match result {
            Ok(project) => *project,
            Err(error) => {
                match &mut self.sidebar.project_dialog {
                    Some(dialog) => dialog.error = Some(error),
                    None => self.show_toast(error, kit::ToastTone::Error),
                }
                return;
            }
        };
        let id = project.id.clone();
        let store = &mut self.sidebar.store;
        match store.projects.iter_mut().find(|p| p.id == id) {
            Some(listed) => *listed = project,
            None => store.projects.push(project),
        }
        store.revision = store.revision.wrapping_add(1);
        self.read_sidebar(Want::Projects);
        self.read_sidebar(Want::Workspaces(id.clone()));
        // A closed dialog was a change of mind about the session, not about the project.
        if self.sidebar.project_dialog.take().is_some() {
            self.open_draft_in_project(&id);
        }
    }
}

fn submit(s: &mut State, _: &mut Tx) {
    s.submit_new_project();
}

fn edit(s: &mut State, pick: fn(&mut ProjectDialog) -> &mut TextEdit) -> &mut TextEdit {
    match &mut s.sidebar.project_dialog {
        Some(dialog) => pick(dialog),
        None => &mut s.sidebar.rename_fallback,
    }
}

fn option(theme: &Theme, choice: Option<&str>, selected: bool, title: &str, subtitle: &str) -> El {
    let icon = match choice {
        Some(_) => &icons::FOLDER_GIT,
        None => &icons::FOLDER_PLUS,
    };
    let key = format!("{KEY}-option-{}", choice.unwrap_or("new"));
    let picked = choice.map(str::to_owned);
    let fill = if selected {
        theme.accent.alpha(0.05)
    } else {
        theme.panel
    };
    focusable(row(), theme)
        .key(key)
        .w_full()
        .min_h(52.0)
        .shrink_by(0.0)
        .px(space::M)
        .py(space::S)
        .gap(space::M)
        .center_y()
        .radius(radius::L)
        .fill(fill)
        .border(1.0, if selected { theme.accent } else { theme.border })
        .role("button")
        .label(format!("{title}, {subtitle}"))
        .checked(selected)
        .on_press(move |s: &mut State| {
            if let Some(d) = &mut s.sidebar.project_dialog {
                d.choice = picked.clone();
                d.error = None;
            }
        })
        .child(icons::view(
            icon,
            16.0,
            if selected { theme.accent } else { theme.muted },
        ))
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .child(
                    text(title.to_owned())
                        .font(theme.text(size::UI, 550.0))
                        .color(theme.fg)
                        .truncate(),
                )
                .child(
                    text(subtitle.to_owned())
                        .font(theme.mono(size::TINY))
                        .color(theme.muted)
                        .truncate(),
                ),
        )
}

pub fn dialog(s: &State, theme: &Theme, reduced_motion: bool, narrow: bool) -> Option<El> {
    let dialog = s.sidebar.project_dialog.as_ref()?;
    let waiting = s.sidebar.project_pending.is_some();
    let choice = dialog.choice.as_deref();
    let mut body = col()
        .key("new-project-body")
        .w_full()
        .min_h(0.0)
        .shrink_by(1.0)
        .px(space::L)
        .py(space::S)
        .gap(6.0)
        .scroll(ScrollSpec {
            stick_bottom: false,
        })
        .child(
            text("Project")
                .font(theme.text(size::SMALL, 400.0))
                .color(theme.muted),
        );
    for project in shown(s).rev() {
        let id = Some(project.id.as_str());
        body = body.child(option(
            theme,
            id,
            choice == id,
            &project.name,
            &project.path,
        ));
    }
    body = body.child(option(
        theme,
        None,
        choice.is_none(),
        "Register a project",
        "Add a directory on the server",
    ));
    if choice.is_none() {
        let entry = |key, label, hint, value, placeholder, edit| {
            form::field(
                theme,
                Entry {
                    key,
                    label,
                    aside: None,
                    hint,
                    value,
                    placeholder,
                    mono: false,
                    waiting,
                    autofocus: false,
                    edit,
                    submit,
                },
            )
        };
        body = body
            .child(entry(
                "new-project-path",
                "Directory on server",
                None,
                &dialog.path,
                paths::example_folder(s.server_os()),
                |s| edit(s, |d| &mut d.path),
            ))
            .child(entry(
                "new-project-name",
                "Name",
                Some("Defaults to the directory name"),
                &dialog.name,
                "",
                |s| edit(s, |d| &mut d.name),
            ));
    }
    if let Some(error) = &dialog.error {
        body = body.child(form::refusal(theme, KEY, error));
    }
    let footer = form::footer(
        theme,
        KEY,
        (
            if dialog.register {
                "Create"
            } else {
                "Continue"
            },
            form::accent(theme),
        ),
        waiting,
        reduced_motion,
        (true, |s: &mut State| s.close_new_project()),
        |s: &mut State| s.submit_new_project(),
    );
    Some(kit::sheet_dialog_tx(
        theme,
        Dialog {
            key: "new-project-dialog",
            title: if dialog.register {
                "New project"
            } else {
                "New session"
            },
            subtitle: None,
            width: 448.0,
            body,
            footer: Some(footer),
        },
        narrow,
        |s: &mut State, _: &mut Tx| s.close_new_project(),
    ))
}
