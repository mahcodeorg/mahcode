//! Main-area Automations page: list, detail + runs, and editor, matching
//! `frontend/src/components/automations/*`.

pub mod actions;
mod detail;
mod editor;
mod editor_options;
mod editor_what;
mod list;
mod list_intro;
mod list_rows;

use std::collections::{HashMap, HashSet};

use rune::{El, col, row, text};

use crate::model::overview::types::{Automation, ProjectRecord, Run};
use crate::ui::State;
use crate::ui::kit::{self, Look, MenuAnchor, MenuEntry, MenuSpec, Theme, icons, size, space};

pub use actions::{open_automations_page, refresh};
pub use editor::AutomationEditorState;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum AutomationRoute {
    #[default]
    List,
    Detail {
        id: String,
    },
    New {
        from: Option<String>,
    },
    Edit {
        id: String,
    },
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum LoadStatus {
    #[default]
    Loading,
    Ready,
    Unsupported,
    Error(String),
}

#[derive(Clone, Debug, Default)]
pub struct RunsState {
    pub runs: Option<Vec<Run>>,
    pub loading: bool,
    pub error: Option<String>,
}

#[derive(Default)]
pub struct AutomationsPageState {
    pub open: bool,
    pub route: AutomationRoute,
    pub status: LoadStatus,
    pub items: Vec<Automation>,
    pub projects: Vec<ProjectRecord>,
    pub project_filter: Option<String>,
    pub intro_choice: Option<bool>,
    pub busy: HashSet<String>,
    pub running_now: HashSet<String>,
    pub menu_open_id: Option<String>,
    pub deleting: Option<Automation>,
    pub runs: HashMap<String, RunsState>,
    pub editor: Option<AutomationEditorState>,
}

impl AutomationsPageState {
    pub fn find(&self, id: &str) -> Option<&Automation> {
        self.items.iter().find(|a| a.id == id)
    }
}

pub fn view(s: &State, theme: &Theme, _width: f32, narrow: bool) -> El {
    let page = &s.automations;
    match &page.route {
        AutomationRoute::List => list::view(s, theme, narrow),
        AutomationRoute::Detail { id } => detail::view(s, id, theme, narrow),
        AutomationRoute::New { .. } | AutomationRoute::Edit { .. } => {
            editor::view(s, theme, narrow)
        }
    }
}

pub fn overlays(s: &State, theme: &Theme, width: f32, height: f32, narrow: bool) -> Vec<El> {
    if !s.automations.open {
        return Vec::new();
    }
    let mut out = Vec::new();
    if let Some(target) = &s.automations.deleting {
        out.push(delete_dialog(target, theme));
    }
    if let Some(id) = &s.automations.menu_open_id
        && let Some(automation) = s.automations.find(id)
    {
        out.push(action_menu(automation, theme));
    }
    if matches!(
        s.automations.route,
        AutomationRoute::New { .. } | AutomationRoute::Edit { .. }
    ) {
        out.extend(editor::overlays(s, theme, width, height, narrow));
    }
    out
}

pub(super) fn pane_header(
    theme: &Theme,
    title: &str,
    subtitle: Option<&str>,
    leading_back: bool,
    actions_el: Option<El>,
    max_width: f32,
    narrow: bool,
) -> El {
    let mut bar = row()
        .w_full()
        .max_w(max_width)
        .min_h(56.0)
        .px(if narrow { space::S } else { space::XL })
        .gap(space::S)
        .center_y();

    if narrow && !leading_back {
        bar = bar.child(kit::icon_button(
            theme,
            "auto-nav-menu",
            &icons::PANEL,
            "Open sidebar",
            |s: &mut State| {
                s.automations.open = false;
            },
        ));
    }
    if leading_back {
        bar = bar.child(kit::icon_button(
            theme,
            "auto-back",
            &icons::BACK,
            "Back to automations",
            |s: &mut State| actions::navigate(s, AutomationRoute::List),
        ));
    }

    let mut titles = col().grow(1.0).min_w(0.0).px(space::XS).child(
        text(title.to_owned())
            .font(theme.text(size::BODY, 600.0))
            .color(theme.fg)
            .truncate(),
    );
    if let Some(sub) = subtitle
        && !sub.is_empty()
    {
        titles = titles.child(
            text(sub.to_owned())
                .font(theme.text(size::SMALL, 400.0))
                .color(theme.muted)
                .truncate(),
        );
    }
    bar = bar.child(titles);
    if let Some(act) = actions_el {
        bar = bar.child(act);
    }

    row()
        .key("auto-header")
        .w_full()
        .shrink_by(0.0)
        .justify_center()
        .fill(theme.canvas)
        .border_sides([0.0, 0.0, 1.0, 0.0], theme.hairline)
        .child(bar)
}

fn action_menu(automation: &Automation, theme: &Theme) -> El {
    let id = automation.id.clone();
    let run_id = id.clone();
    let edit_id = id.clone();
    let dup_id = id.clone();
    let del_target = automation.clone();
    let anchor_key = format!("auto-menu-btn-{id}");
    kit::menu(
        theme,
        MenuSpec {
            key: "auto-action-menu",
            label: &format!("{} actions", automation.name),
            anchor: MenuAnchor::Key(anchor_key),
            width: 200.0,
        },
        vec![
            MenuEntry::item(
                "auto-menu-run",
                "Run now",
                Some(&icons::PLAY),
                move |s: &mut State, _| {
                    s.automations.menu_open_id = None;
                    actions::run_now(s, run_id.clone());
                },
            ),
            MenuEntry::item(
                "auto-menu-edit",
                "Edit",
                Some(&icons::PENCIL),
                move |s: &mut State, _| {
                    s.automations.menu_open_id = None;
                    actions::navigate(
                        s,
                        AutomationRoute::Edit {
                            id: edit_id.clone(),
                        },
                    );
                },
            ),
            MenuEntry::item(
                "auto-menu-dup",
                "Duplicate",
                Some(&icons::COPY),
                move |s: &mut State, _| {
                    s.automations.menu_open_id = None;
                    actions::navigate(
                        s,
                        AutomationRoute::New {
                            from: Some(dup_id.clone()),
                        },
                    );
                },
            ),
            MenuEntry::Separator,
            MenuEntry::item(
                "auto-menu-del",
                "Delete…",
                Some(&icons::TRASH),
                move |s: &mut State, _| {
                    s.automations.menu_open_id = None;
                    actions::ask_delete(s, del_target.clone());
                },
            )
            .danger(true),
        ],
        |s: &mut State, _| {
            s.automations.menu_open_id = None;
        },
    )
}

fn delete_dialog(automation: &Automation, theme: &Theme) -> El {
    let busy = s_busy_dummy(automation);
    let _ = busy;
    let project_name = if automation.project_name.is_empty() {
        "its project"
    } else {
        &automation.project_name
    };
    let body = col().w_full().px(space::L).pb(space::M).child(
        text(format!(
            "Delete '{}'? Future runs stop. Sessions created by earlier runs stay in {project_name}.",
            automation.name
        ))
        .font(theme.text(size::UI, 400.0))
        .color(theme.muted)
        .wrap()
        .w_full(),
    );
    let footer = row()
        .w_full()
        .px(space::L)
        .py(space::M)
        .gap(space::S)
        .justify_end()
        .border_sides([1.0, 0.0, 0.0, 0.0], theme.hairline)
        .child(
            kit::small_button(
                theme,
                "auto-del-cancel",
                None,
                "Cancel",
                Look::Quiet,
                actions::cancel_delete,
            )
            .h(32.0),
        )
        .child(
            kit::small_button(
                theme,
                "auto-del-confirm",
                Some(&icons::TRASH),
                "Delete",
                Look::Danger,
                actions::confirm_delete,
            )
            .h(32.0),
        );

    kit::dialog(
        theme,
        kit::Dialog {
            key: "auto-del-dialog",
            title: "Delete automation",
            subtitle: None,
            width: 440.0,
            body,
            footer: Some(footer),
        },
        actions::cancel_delete,
    )
}

fn s_busy_dummy(_: &Automation) -> bool {
    false
}

pub(super) fn menu_button(theme: &Theme, automation: &Automation) -> El {
    let id = automation.id.clone();
    kit::icon_button(
        theme,
        &format!("auto-menu-btn-{}", automation.id),
        &icons::MORE_HORIZONTAL,
        &format!("{} actions", automation.name),
        move |s: &mut State| {
            let next = (s.automations.menu_open_id.as_deref() != Some(&id)).then_some(id.clone());
            s.automations.menu_open_id = next;
        },
    )
}
