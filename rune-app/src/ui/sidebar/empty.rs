//! The empty Projects, Bots and Personal tabs with their create buttons (`BotsSidebarView.tsx`; the
//! web has no words of its own for a server without projects).

use rune::{Align, El, Icon, col, row, text};

use super::super::State;
use super::super::kit::{self, Look, Theme, icons, radius, size, space};
use crate::model::sidebar::types::Project;

const SELECT_KEY: &str = "bots-empty-project";
const SELECT_WIDTH: f32 = 200.0;
/// The web's `py-10`: the note sits near the top of the list.
const TOP_PADDING: f32 = 40.0;

fn frame(theme: &Theme, icon: &'static Icon, title: &str, hint: &str) -> El {
    col()
        .w_full()
        .items_center()
        .gap(space::M)
        .px(space::L)
        .py(TOP_PADDING)
        .child(
            row()
                .size(36.0, 36.0)
                .center()
                .radius(radius::XL)
                .fill(theme.fg.alpha(0.06))
                .child(icons::view(icon, 16.0, theme.muted)),
        )
        .child(
            col()
                .w_full()
                .gap(space::HAIR)
                .child(
                    text(title.to_owned())
                        .font(theme.text(size::SMALL, 550.0))
                        .color(theme.fg)
                        .w_full()
                        .align(Align::Center),
                )
                .child(
                    text(hint.to_owned())
                        .font(theme.text(size::TINY, 400.0))
                        .color(theme.muted)
                        .wrap()
                        .w_full()
                        .align(Align::Center),
                ),
        )
}

pub fn no_projects(theme: &Theme) -> El {
    frame(
        theme,
        &icons::FOLDER_PLUS,
        "No projects yet",
        "A project is a folder on the server where sessions and bots work.",
    )
    .child(kit::small_button(
        theme,
        "projects-empty-new",
        Some(&icons::PLUS),
        "Add project",
        Look::Accent,
        |s: &mut State| {
            s.reset_drawer();
            s.open_new_project(true);
        },
    ))
}

pub fn personal(theme: &Theme) -> El {
    frame(
        theme,
        &icons::BOT,
        "No personal bots yet",
        "An assistant for one person, with its own folder and permissions.",
    )
    .child(kit::small_button(
        theme,
        "personal-empty-new",
        Some(&icons::PLUS),
        "New personal bot",
        Look::Accent,
        |s: &mut State| s.open_new_personal_bot_dialog(),
    ))
}

/// The projects a bot can be created in: those the sidebar shows.
fn projects(s: &State) -> impl Iterator<Item = &Project> {
    s.sidebar
        .store
        .projects
        .iter()
        .filter(|p| p.hidden_at.is_none())
}

/// The picked project while it is still there, else the first one.
fn picked(s: &State) -> Option<&Project> {
    let wanted = s.sidebar.bots_empty_project.as_deref();
    projects(s)
        .find(|p| Some(p.id.as_str()) == wanted)
        .or_else(|| projects(s).next())
}

pub fn bots(s: &State, theme: &Theme) -> El {
    let Some(project) = picked(s) else {
        return frame(
            theme,
            &icons::BOT,
            "No bots yet",
            "Add a project first to create a bot.",
        );
    };
    let mut out = frame(
        theme,
        &icons::BOT,
        "No bots yet",
        "Create a bot to coordinate work inside a project.",
    );
    if projects(s).nth(1).is_some() {
        let option = [kit::SelectOption {
            value: &project.id,
            label: &project.name,
        }];
        out = out.child(
            kit::select(
                theme,
                kit::Select {
                    key: SELECT_KEY,
                    label: "Project for new bot",
                    options: &option,
                    current: &project.id,
                    open: s.sidebar.bots_empty_open,
                    disabled: false,
                    error: false,
                },
                |s: &mut State| s.sidebar.bots_empty_open = !s.sidebar.bots_empty_open,
            )
            .w(SELECT_WIDTH),
        );
    }
    let id = project.id.clone();
    out.child(kit::small_button(
        theme,
        "bots-empty-new",
        Some(&icons::PLUS),
        "New bot",
        Look::Accent,
        move |s: &mut State| s.open_new_bot_dialog(&id),
    ))
}

/// The open list of projects; goes near the end of the window's root.
pub fn project_menu(s: &State, theme: &Theme) -> Option<El> {
    if !s.sidebar.bots_empty_open {
        return None;
    }
    let current = picked(s)?.id.clone();
    let options: Vec<kit::SelectOption<'_>> = projects(s)
        .map(|p| kit::SelectOption {
            value: &p.id,
            label: &p.name,
        })
        .collect();
    let ids: Vec<String> = projects(s).map(|p| p.id.clone()).collect();
    Some(kit::select_menu(
        theme,
        SELECT_KEY,
        &options,
        &current,
        SELECT_WIDTH,
        move |s: &mut State, at| {
            s.sidebar.bots_empty_project = ids.get(at).cloned();
            s.sidebar.bots_empty_open = false;
        },
        |s: &mut State| s.sidebar.bots_empty_open = false,
    ))
}
