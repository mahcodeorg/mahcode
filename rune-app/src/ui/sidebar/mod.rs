//! The projects sidebar: personal bots, then rounded project cards with bots, sessions and
//! worktrees underneath.

mod projects;
mod rows;

use std::collections::HashSet;

use rune::{El, ScrollSpec, col, row, text};

use super::State;
use super::kit::{self, Theme, avatar, radius, size, space};
use crate::model::sidebar::api::{Data, Want};
use crate::model::sidebar::store::Store;
use crate::model::sidebar::time::now_ms;
use crate::model::types::Bot;

pub const WIDTH: f32 = 340.0;

/// UI-side state for the sidebar: the fetched store and local fold state.
#[derive(Default)]
pub struct SidebarUi {
    pub store: Store,
    /// Keys folded (or `more:<ws>` expanded) while the app runs.
    pub collapsed: HashSet<String>,
    collapsed_seeded: bool,
}

impl SidebarUi {
    /// Seeds fold state once from the daemon's `ui-state` without ever writing back.
    pub fn seed_collapsed(&mut self) {
        if !self.collapsed_seeded && self.store.ui_state_loaded {
            self.collapsed_seeded = true;
            self.collapsed = self
                .store
                .ui_state
                .prefs
                .sidebar
                .collapsed
                .iter()
                .cloned()
                .collect();
        }
    }

    /// Single entry point for fresh sidebar data (HTTP poll or future live events).
    pub fn apply(&mut self, want: &Want, result: Result<Data, String>) -> bool {
        let changed = self.store.apply(want, result);
        if matches!(want, Want::UiState) {
            self.seed_collapsed();
        }
        changed
    }

    pub fn toggle_collapsed(&mut self, key: &str) {
        if !self.collapsed.remove(key) {
            self.collapsed.insert(key.to_owned());
        }
    }
}

impl State {
    pub fn toggle_sidebar_fold(&mut self, key: &str) {
        self.sidebar.toggle_collapsed(key);
    }

    /// Single entry point for fresh sidebar data (HTTP poll or future live events).
    pub fn apply_sidebar(&mut self, want: &Want, result: Result<Data, String>) {
        self.sidebar.apply(want, result);
    }
}

/// A bot's picture and the mood it shows.
pub fn face(bot: &Bot) -> avatar::Face<'_> {
    let mood = if bot.compacting {
        avatar::Mood::Sleepy
    } else if bot.attention.is_some() {
        avatar::Mood::Asking
    } else if bot.running() {
        avatar::Mood::Thinking
    } else if bot.unread {
        avatar::Mood::Happy
    } else {
        avatar::Mood::Idle
    };
    avatar::Face {
        name: &bot.name,
        icon: &bot.icon,
        color: &bot.color,
        mood,
    }
}

pub fn view(s: &State, theme: &Theme, narrow: bool) -> El {
    let maps = projects::build_maps(s);
    let groups = projects::build_view_groups(s, &maps.by_project, &maps.bot_session_ids);
    let now = now_ms();

    let count_label = if !groups.is_empty() {
        groups.len().to_string()
    } else {
        s.bots.len().to_string()
    };

    let header = row()
        .w_full()
        .h(52.0)
        .px(space::L)
        .center_y()
        .gap(space::S)
        .child(
            text("Projects")
                .font(theme.text(size::TITLE, 650.0))
                .color(theme.fg)
                .grow(1.0),
        )
        .child(
            text(count_label)
                .font(theme.text(size::SMALL, 500.0))
                .color(theme.faint),
        );

    let mut pane = col().h_full().min_h(0.0).fill(theme.panel).child(header);
    if s.lost || s.bots_error.is_some() || s.sidebar.store.error().is_some() {
        pane = pane.child(
            row()
                .key("offline")
                .mx(space::S)
                .mb(space::S)
                .px(space::M)
                .h(30.0)
                .radius(radius::M)
                .gap(space::S)
                .center_y()
                .fill(theme.raised)
                .child(kit::dot(theme.danger, 7.0))
                .child(
                    text("Connection lost, retrying")
                        .font(theme.text(size::SMALL, 500.0))
                        .color(theme.muted),
                ),
        );
    }

    let mut list = col()
        .w_full()
        .min_w(0.0)
        .px(space::S)
        .pb(space::M)
        .gap(space::S);

    if let Some(personal_card) = projects::personal_section(
        s,
        &maps.personal,
        &maps.sessions_by_id,
        &maps.running_by_owner,
        now,
        theme,
    ) {
        list = list.child(personal_card);
    }

    for group in &groups {
        let project_bots = group
            .project
            .as_ref()
            .and_then(|p| maps.by_project.get(&p.id))
            .map(Vec::as_slice)
            .unwrap_or(&[]);
        list = list.child(projects::project_card_el(
            s,
            group,
            project_bots,
            &maps.sessions_by_id,
            &maps.running_by_owner,
            now,
            theme,
        ));
    }

    // Fallback: if projects haven't loaded yet, show bots directly instead of a blank screen.
    if groups.is_empty() && maps.personal.is_empty() && !s.bots.is_empty() {
        let mut fallback = col().w_full().min_w(0.0).gap(space::HAIR);
        for bot in &s.bots {
            let session = maps.sessions_by_id.get(bot.session_id.as_str()).copied();
            let running = maps
                .running_by_owner
                .get(bot.session_id.as_str())
                .copied()
                .unwrap_or(0);
            fallback = fallback.child(rows::bot_row_el(s, bot, session, running, now, theme));
        }
        list = list.child(fallback);
    }

    let is_empty = groups.is_empty() && maps.personal.is_empty() && s.bots.is_empty();
    let body = if is_empty && !s.sidebar.store.projects_loaded && s.bots_loaded {
        col()
            .w_full()
            .px(space::L)
            .py(space::M)
            .child(kit::skeleton(theme, 5))
    } else if is_empty {
        kit::centered_note(theme, "No projects yet", "Add one in the mahcode web app.")
    } else {
        theme.kit.scroll_bar(
            col()
                .key("sidebar-scroll")
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .scroll(ScrollSpec {
                    stick_bottom: false,
                })
                .child(list),
        )
    };

    let pane = pane.child(col().w_full().min_w(0.0).grow(1.0).min_h(0.0).child(body));
    if narrow {
        pane.w_full()
    } else {
        pane.w(WIDTH)
            .border_sides([0.0, 1.0, 0.0, 0.0], theme.hairline)
    }
}
