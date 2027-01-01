//! The left menu: Projects, Bots and Personal tabs over the sidebar's bots and sessions.

pub mod bot_dialog;
pub mod bot_sessions;
pub(super) mod detail;
pub mod drag;
pub mod empty;
mod flat_list;
mod form;
pub mod menu;
pub mod new_project;
pub mod new_workspace;
pub mod options;
mod projects;
pub mod resizer;
pub(in crate::ui) mod rows;
pub mod session_dialogs;
pub mod session_menu;
pub mod space_dialogs;
pub mod space_menu;
mod space_rows;
pub mod tabs;

#[cfg(test)]
mod drag_tests;

use std::collections::HashSet;
use std::sync::mpsc::Sender;

use rune::{El, ScrollSpec, col, row, text};

use super::State;
use super::kit::{self, Theme, avatar, radius, size, space};
use super::servers;
use crate::model::auth::AuthState;
use crate::model::overview::api as overview_api;
use crate::model::overview::worker::Message;
use crate::model::sidebar::api::{Data, Want};
use crate::model::sidebar::store::Store;
use crate::model::sidebar::time::now_ms;
use crate::model::sidebar::worker::Command;
use crate::model::types::Bot;

pub const WIDTH: f32 = resizer::SIDEBAR_DEFAULT;

/// Which list the left menu shows.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Tab {
    #[default]
    Projects,
    Bots,
    Personal,
}

/// UI-side state for the sidebar: the fetched store and local fold state.
#[derive(Default)]
pub struct SidebarUi {
    pub store: Store,
    /// The open tab; seeded from the saved view and never written back.
    pub tab: Tab,
    /// Keys folded (or `more:<ws>` expanded) while the app runs.
    pub collapsed: HashSet<String>,
    /// Bots whose managed sessions list is expanded in memory.
    pub bot_sessions_open: HashSet<String>,
    /// Bots showing all managed sessions beyond the default limit.
    pub bot_sessions_all: HashSet<String>,
    /// Currently open bot context menu, if any.
    pub menu: Option<menu::OpenBotMenu>,
    /// Currently open Fork bot dialog, if any.
    pub bot_dialog: Option<bot_dialog::BotDialog>,
    /// The model picker opened from the Fork bot dialog.
    pub bot_picker: kit::picker::PickerState,
    /// The project picked for a new bot in the empty Bots tab.
    pub bots_empty_project: Option<String>,
    /// Whether that list of projects is open.
    pub bots_empty_open: bool,
    /// Active drag-to-reorder gesture on a bot row, if any.
    pub drag: Option<drag::BotDragState>,
    /// The row just let go, gliding into place.
    pub settle: Option<drag::Settle>,
    /// Bot row currently hovered by the pointer.
    pub hovered_bot: Option<String>,
    /// Bot row that currently has keyboard focus within.
    pub focused_bot: Option<String>,
    /// The bot whose `...` button led to an open dialog, until focus is back on its row.
    pub dialog_opener: Option<String>,
    /// Whether the `SidebarOptionsMenu` popover is open.
    pub options_open: bool,
    /// Active drag-to-resize gesture on the sidebar's right edge.
    pub resize_drag: Option<resizer::ResizeDrag>,
    /// Whether the resize handle currently holds keyboard focus.
    pub resizer_focused: bool,
    /// Multi-selection state for session rows in the Projects tab.
    pub session_selection: crate::model::sidebar::selection::SelectionState,
    /// Currently open session context menu, if any.
    pub session_menu: Option<session_menu::OpenSessionMenu>,
    /// Currently open session dialog (Rename, Move, Delete, BulkDelete), if any.
    pub session_dialog: Option<session_dialogs::SessionDialog>,
    /// Session row currently hovered by the pointer.
    pub hovered_session: Option<String>,
    pub(super) detail: Option<detail::Intent>,
    detail_pen: bool,
    /// Session row that currently has keyboard focus within.
    pub focused_session: Option<String>,
    /// Session whose `...` button opened a dialog, for focus return on close.
    pub session_dialog_opener: Option<String>,
    /// Currently open workspace or project menu, if any.
    pub space_menu: Option<space_menu::OpenSpaceMenu>,
    /// Currently open rename, note, delete or remove dialog of a workspace or project.
    pub space_dialog: Option<space_dialogs::SpaceDialog>,
    /// Workspace or project whose header the pointer is over, and the one with the keyboard.
    pub hovered_space: Option<String>,
    /// Workspace or project whose `...` button opened a dialog, and the key to focus after.
    pub space_dialog_opener: Option<(String, String)>,
    pub focused_space: Option<String>,
    pub(super) rename_fallback: rune::TextEdit,
    collapsed_seeded: bool,
    /// The open "New workspace" dialog.
    pub workspace_dialog: Option<Box<new_workspace::WorkspaceDialog>>,
    /// The project dialog, and its request on the way, which outlives a closed dialog.
    pub project_dialog: Option<Box<new_project::ProjectDialog>>,
    pub project_pending: Option<u64>,
    commands: Option<Sender<Command>>,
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
            self.tab = match self.store.ui_state.prefs.sidebar.view.as_deref() {
                Some("bots") => Tab::Bots,
                Some("personal") => Tab::Personal,
                _ => Tab::Projects,
            };
        }
    }

    /// Where reads are asked for; without it the sidebar shows what it was given.
    pub fn connect(&mut self, commands: Sender<Command>) {
        self.commands = Some(commands);
    }

    pub fn connected(&self) -> bool {
        self.commands.is_some()
    }

    pub(super) fn ask(&self, command: Command) {
        // The worker outlives the window; a failed send only happens while quitting.
        if let Some(commands) = &self.commands {
            let _ = commands.send(command);
        }
    }

    /// Single entry point for fresh sidebar data; [`State::apply_sidebar`] calls it.
    pub fn apply(&mut self, want: &Want, result: Result<Data, String>) -> bool {
        let changed = self.store.apply(want, result);
        if matches!(want, Want::UiState) {
            self.seed_collapsed();
        }
        changed
    }

    pub fn toggle_collapsed(&mut self, key: &str) {
        // A folded group keeps its rows mounted at zero height, so no unmount tells the card.
        self.detail = None;
        if !self.collapsed.remove(key) {
            self.collapsed.insert(key.to_owned());
        }
    }

    pub fn toggle_bot_sessions(&mut self, bot_id: &str) {
        if !self.bot_sessions_open.remove(bot_id) {
            self.bot_sessions_open.insert(bot_id.to_owned());
        }
    }

    pub fn toggle_bot_sessions_all(&mut self, bot_id: &str) {
        if !self.bot_sessions_all.remove(bot_id) {
            self.bot_sessions_all.insert(bot_id.to_owned());
        }
    }
}

impl State {
    /// Leaves the phone's selection mode; true when something was still selected.
    pub(in crate::ui) fn end_touch_session_selection(&mut self) -> bool {
        if !std::mem::take(&mut self.combine.touch_selection)
            || self.sidebar.session_selection.selected.is_empty()
        {
            return false;
        }
        self.sidebar.session_selection = Default::default();
        true
    }

    /// Switches the left menu's tab and lets go of anything the old list was showing.
    pub fn set_sidebar_tab(&mut self, tab: Tab) {
        if self.sidebar.tab == tab {
            return;
        }
        self.sidebar.tab = tab;
        self.sidebar.bots_empty_open = false;
        self.sidebar.drag = None;
        self.sidebar.settle = None;
        self.sidebar.menu = None;
        self.sidebar.hovered_bot = None;
        self.sidebar.session_menu = None;
        self.sidebar.space_menu = None;
        self.sidebar.hovered_space = None;
        self.sidebar.focused_space = None;
        self.sidebar.hovered_session = None;
        self.sidebar.focused_session = None;
        self.combine.touch_selection = false;
        self.sidebar.session_selection =
            crate::model::sidebar::selection::SelectionState::default();
    }

    pub fn click_session_row(
        &mut self,
        session_id: &str,
        ordered_ids: &[String],
        mut modifiers: crate::model::sidebar::selection::ClickModifiers,
    ) {
        // An emptied selection (a source deleted elsewhere) has left the mode.
        self.combine.touch_selection &= !self.sidebar.session_selection.selected.is_empty();
        if self.combine.touch_selection {
            modifiers.ctrl = true;
        }
        if let Some(next) = crate::model::sidebar::selection::apply_row_click_selection(
            &self.sidebar.session_selection,
            session_id,
            ordered_ids,
            modifiers,
            self.managed_session_id(),
        ) {
            self.sidebar.session_selection = next;
            self.combine.touch_selection &= !self.sidebar.session_selection.selected.is_empty();
            return;
        }
        if !self.sidebar.session_selection.selected.is_empty() {
            self.sidebar.session_selection =
                crate::model::sidebar::selection::SelectionState::default();
        }
        self.open_listed(session_id);
    }

    pub fn toggle_sidebar_fold(&mut self, key: &str) {
        self.sidebar.toggle_collapsed(key);
    }

    /// Applies fresh sidebar data; `Want::Sessions` goes to the overview store.
    pub fn apply_sidebar_observed(
        &mut self,
        want: &Want,
        result: Result<Data, String>,
        started: std::time::Instant,
    ) {
        if let Ok(Data::Sessions(sessions)) = &result {
            self.observe_session_attention(sessions, started);
        }
        self.apply_sidebar(want, result);
    }

    pub fn apply_sidebar(&mut self, want: &Want, result: Result<Data, String>) {
        if *want == Want::UiState {
            if let Ok(Data::UiState(doc)) = result {
                self.apply_ui_state_doc(*doc, false);
            } else {
                self.sidebar.apply(want, result);
            }
            return;
        }
        if *want != Want::Sessions {
            self.sidebar.apply(want, result);
            self.on_spaces_list_arrived(want);
            return;
        }
        let result = result.map(|data| match data {
            Data::Sessions(list) => overview_api::Data::Sessions(list),
            _ => overview_api::Data::Sessions(Vec::new()),
        });
        self.apply_overview(Message::Fetched(overview_api::Want::Sessions, result));
        self.forget_gone_session_overlays();
        self.seed_running_processes();
    }

    /// Pins or unpins a session, with optimistic UI update and late-reply sequence guard.
    pub fn toggle_pin_session(&mut self, session_id: &str) {
        let Some(prev_pinned_at) = self
            .overview
            .store
            .sessions()
            .data
            .and_then(|list| list.iter().find(|s| s.id == session_id))
            .map(|s| s.pinned_at.clone())
        else {
            return;
        };
        let next_pinned = prev_pinned_at.is_none();
        let optimistic = if next_pinned {
            Some(chrono::Utc::now().to_rfc3339())
        } else {
            None
        };
        self.overview
            .store
            .set_session_pinned_at(session_id, optimistic.clone());
        self.pin_seq = self.pin_seq.wrapping_add(1);
        let seq = self.pin_seq;
        let confirmed_pinned_at = match self.pin_pending.get(session_id) {
            Some((_, confirmed, _)) => confirmed.clone(),
            None => prev_pinned_at,
        };
        self.pin_pending.insert(
            session_id.to_owned(),
            (seq, confirmed_pinned_at, optimistic),
        );
        self.ask(crate::ui::Request::PinSession {
            session_id: session_id.to_owned(),
            pinned: next_pinned,
            seq,
        });
    }

    /// Opens what was pressed in the sidebar into the preview slot (never overwriting pinned tabs).
    pub fn open_listed(&mut self, session_id: &str) {
        self.reopen_managed = None;
        self.reset_drawer();
        self.close_pages();
        self.overview.list_open = false;
        self.close_process_log();
        self.overview
            .set_open(crate::ui::overview::Place::Over, false);
        self.rail.reset();
        self.picker.open = false;
        self.composer_dragging = false;
        self.open_session_in_preview(session_id);
    }
}

/// A bot's picture and the mood it shows.
pub fn face(bot: &Bot) -> avatar::Face<'_> {
    let mood = if bot.compacting || bot.summarizing || bot.handing_off {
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
        lively: false,
    }
}

pub fn view(s: &State, theme: &Theme, narrow: bool, touch: bool, reduced_motion: bool) -> El {
    let maps = projects::build_maps(s);
    let groups = projects::build_view_groups(s, &maps);
    let ordered_ids = projects::ordered_session_ids(s, &groups);
    let cx = rows::Ctx {
        maps: &maps,
        now_ms: now_ms(),
        theme,
        touch,
        narrow,
        flat: s.sidebar.tab == Tab::Bots,
        reduced_motion,
        ordered_ids,
    };

    let server_bar = servers::bar::view(s, theme, narrow, reduced_motion);
    let header = tabs::tabs(s, theme, &maps);

    let mut pane = col()
        .h_full()
        .min_h(0.0)
        .fill(theme.panel)
        .child(server_bar)
        .child(header);
    if s.sidebar.tab == Tab::Projects && !s.sidebar.session_selection.selected.is_empty() {
        let count = s.sidebar.session_selection.selected.len();
        pane = pane.child(
            row()
                .key("session-selection-toolbar")
                .w_full()
                .px(space::M)
                .py(6.0)
                .gap(space::S)
                .center_y()
                .fill(theme.unread.alpha(0.10))
                .border_sides([0.0, 0.0, 1.0, 0.0], theme.hairline)
                .child(
                    text(format!("{count} selected"))
                        .font(theme.text(size::SMALL, 500.0))
                        .color(theme.fg)
                        .truncate()
                        .grow(1.0)
                        .min_w(0.0),
                )
                .children(super::combine::toolbar(s, theme))
                .child(
                    kit::focusable(row(), theme)
                        .key("bulk-delete-toolbar-btn")
                        .px(6.0)
                        .py(3.0)
                        .gap(4.0)
                        .center_y()
                        .radius(radius::S)
                        .role("button")
                        .label(format!("Delete {count} selected sessions"))
                        .cursor(rune::Cursor::Pointer)
                        .hover_fill(theme.danger.alpha(0.12))
                        .on_press(|st: &mut State| st.open_bulk_delete_sessions_dialog())
                        .child(kit::icons::view(&kit::icons::TRASH, 12.0, theme.danger))
                        .child(
                            text("Delete")
                                .font(theme.text(size::SMALL, 550.0))
                                .color(theme.danger),
                        ),
                )
                .child(kit::icon_button(
                    theme,
                    "clear-session-selection",
                    &kit::icons::CLOSE,
                    "Clear selection",
                    |st: &mut State| {
                        st.combine.touch_selection = false;
                        st.sidebar.session_selection =
                            crate::model::sidebar::selection::SelectionState::default();
                    },
                )),
        );
        if narrow {
            pane = pane.children(super::combine::phone_selection_reason(s, theme));
        }
    }
    let sessions_failed = s.overview.store.sessions().error.is_some();
    if s.auth == AuthState::Ok
        && (s.lost
            || s.bots_error.is_some()
            || s.sidebar.store.error().is_some()
            || sessions_failed)
    {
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

    let column = col()
        .w_full()
        .min_w(0.0)
        .px(space::S)
        .pt(space::S)
        .pb(space::M)
        .gap(space::M);

    let (list, is_empty, loading) = match s.sidebar.tab {
        Tab::Projects => {
            let mut list = column;
            for group in &groups {
                list = list.child(projects::project_card_el(s, group, &cx));
            }
            // Until the projects arrive, the bots show on their own instead of a blank column.
            if groups.is_empty() {
                let bots: Vec<&Bot> = s.bots.iter().filter(|b| !b.personal()).collect();
                if !bots.is_empty() {
                    let mut fallback = col().w_full().min_w(0.0).gap(space::HAIR);
                    for bot in bots {
                        fallback = fallback.child(rows::bot_row_el(s, bot, &cx, None));
                    }
                    list = list.child(fallback);
                }
            }
            let empty = groups.is_empty() && !s.bots.iter().any(|b| !b.personal());
            let loading = !s.sidebar.store.projects_loaded && s.bots_loaded;
            (list, empty, loading)
        }
        Tab::Bots => {
            let bots: Vec<&Bot> = s.bots.iter().filter(|b| !b.personal()).collect();
            let empty = bots.is_empty();
            let list = column.child(projects::bot_list(s, "section:bots", &bots, &cx));
            (
                list,
                empty,
                !s.bots_loaded || !s.sidebar.store.projects_loaded,
            )
        }
        Tab::Personal => {
            let bots = &maps.personal;
            let empty = bots.is_empty();
            let heading = col().w_full().px(8.0).pt(6.0).pb(4.0).child(
                text("PERSONAL BOTS")
                    .font(theme.text(size::TINY, 600.0))
                    .color(theme.faint),
            );
            let list =
                column
                    .child(heading)
                    .child(projects::bot_list(s, "section:personal", bots, &cx));
            (list, empty, !s.bots_loaded)
        }
    };

    let body = if is_empty && loading {
        col()
            .w_full()
            .px(space::L)
            .py(space::M)
            .child(kit::skeleton(theme, 5, !reduced_motion))
    } else if is_empty {
        match s.sidebar.tab {
            Tab::Projects => empty::no_projects(theme),
            Tab::Bots => empty::bots(s, theme),
            Tab::Personal => empty::personal(theme),
        }
    } else {
        theme.kit.scroll_bar(
            col()
                .key(drag::SCROLL_KEY)
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .scroll(ScrollSpec {
                    stick_bottom: false,
                })
                .on_pointer_move_local(detail::pointer_moved)
                .on_scroll_offset_state(|st: &mut State, _, tx| {
                    if !detail::sidebar_scrolled(st, tx) {
                        st.measure_drag(tx);
                    }
                })
                .child(list),
        )
    };

    let pane = pane
        .child(col().w_full().min_w(0.0).grow(1.0).min_h(0.0).child(body))
        .children(super::combine::banner(s, theme))
        .child(super::frame::footer::view(s, theme, narrow));
    if narrow {
        pane.w_full()
    } else {
        pane.w_full()
            .border_sides([0.0, 1.0, 0.0, 0.0], theme.hairline)
    }
}
