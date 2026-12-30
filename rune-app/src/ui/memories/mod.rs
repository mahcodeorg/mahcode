//! Full-pane Memories page (`MemoriesView.tsx`, `MemoryTab.tsx`).

mod dropdowns;
mod list;
mod list_forms;
mod list_row;
pub(super) mod reflection;
mod reflection_card;
mod reflection_runs;
mod replies;
mod state;

use std::cell::RefCell;
use std::collections::HashSet;

use chrono::{DateTime, Utc};
use rune::{El, ScrollSpec, TextEdit, col, el, row, text};

use super::State;
use super::kit::picker::PickerState;
use super::kit::{self, Segment, Theme, focusable, icons, size, space};
use super::time;
use crate::model::settings::memory::{
    MemoriesFilterState, MemoryKind, MemoryRecord, MemoryScope, ReflectionRunRecord,
    ReflectionSettings,
};
use crate::model::types::Model;

pub use list::{MemoriesListCache, MemoryListEntry};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum MemorySubTab {
    #[default]
    Reflection,
    Memories,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MemoriesDropdown {
    NewKind,
    NewScope,
    NewProject,
    FilterScope,
    FilterProject,
    FilterKind,
    FilterStatus,
}

impl MemoriesDropdown {
    pub fn anchor_key(self) -> &'static str {
        match self {
            MemoriesDropdown::NewKind => "memories-new-kind",
            MemoriesDropdown::NewScope => "memories-new-scope",
            MemoriesDropdown::NewProject => "memories-new-project",
            MemoriesDropdown::FilterScope => "memories-filter-scope",
            MemoriesDropdown::FilterProject => "memories-filter-project",
            MemoriesDropdown::FilterKind => "memories-filter-kind",
            MemoriesDropdown::FilterStatus => "memories-filter-status",
        }
    }
}

pub struct MemoriesPageState {
    pub sub_tab: MemorySubTab,
    pub saved: ReflectionSettings,
    pub draft: ReflectionSettings,
    pub runs: Vec<ReflectionRunRecord>,
    pub reflection_loading: bool,
    pub reflection_loaded: bool,
    pub saving: bool,
    pub running: bool,
    /// A "Run now" request is in flight.
    pub triggering: bool,
    pub reflection_error: Option<String>,
    pub show_all_runs: bool,
    pub mcp_help_open: bool,
    pub model_picker: PickerState,
    pub model_choices: Vec<Model>,
    pub run_at_edit: TextEdit,
    pub min_idle_edit: TextEdit,
    pub max_sessions_edit: TextEdit,

    pub filter: MemoriesFilterState,
    pub search_edit: TextEdit,
    pub memories: Vec<MemoryRecord>,
    pub memories_rev: u64,
    /// Number of the newest list request; older replies are dropped.
    pub list_seq: u64,
    /// The search text changed and its request waits for the debounce.
    pub search_pending: bool,
    /// Poll-clock time the debounced search is sent at.
    pub search_due: Option<f64>,
    pub memories_loading: bool,
    pub memories_loaded: bool,
    pub memories_error: Option<String>,

    pub adding: bool,
    pub new_content: TextEdit,
    pub new_kind: MemoryKind,
    pub new_scope: MemoryScope,
    pub new_project_id: String,
    pub submitting: bool,

    pub collapsed_groups: HashSet<String>,
    pub expanded_groups: HashSet<String>,
    pub editing_id: Option<String>,
    pub saving_edit_id: Option<String>,
    pub edit_content: TextEdit,
    pub confirm_delete_id: Option<String>,
    pub deleting_id: Option<String>,
    pub busy_ids: HashSet<String>,
    pub open_dropdown: Option<MemoriesDropdown>,
    pub list_cache: RefCell<MemoriesListCache>,
}

impl Default for MemoriesPageState {
    fn default() -> Self {
        let defaults = ReflectionSettings::default();
        Self {
            sub_tab: MemorySubTab::Reflection,
            run_at_edit: TextEdit::new(defaults.run_at.clone()),
            min_idle_edit: TextEdit::new(defaults.min_idle_minutes.to_string()),
            max_sessions_edit: TextEdit::new(defaults.max_sessions_per_run.to_string()),
            saved: defaults.clone(),
            draft: defaults,
            runs: Vec::new(),
            reflection_loading: false,
            reflection_loaded: false,
            saving: false,
            running: false,
            triggering: false,
            reflection_error: None,
            show_all_runs: false,
            mcp_help_open: false,
            model_picker: PickerState::default(),
            model_choices: Vec::new(),
            filter: MemoriesFilterState::default(),
            search_edit: TextEdit::default(),
            memories: Vec::new(),
            memories_rev: 0,
            list_seq: 0,
            search_pending: false,
            search_due: None,
            memories_loading: false,
            memories_loaded: false,
            memories_error: None,
            adding: false,
            new_content: TextEdit::default(),
            new_kind: MemoryKind::UserPreference,
            new_scope: MemoryScope::Global,
            new_project_id: String::new(),
            submitting: false,
            collapsed_groups: HashSet::new(),
            expanded_groups: HashSet::new(),
            editing_id: None,
            saving_edit_id: None,
            edit_content: TextEdit::default(),
            confirm_delete_id: None,
            deleting_id: None,
            busy_ids: HashSet::new(),
            open_dropdown: None,
            list_cache: RefCell::new(MemoriesListCache::default()),
        }
    }
}

pub(super) fn relative_time(stamp: &str) -> String {
    let Ok(parsed) = DateTime::parse_from_rfc3339(stamp) else {
        return stamp.to_owned();
    };
    let secs = Utc::now()
        .signed_duration_since(parsed.with_timezone(&Utc))
        .num_seconds()
        .max(0);
    if secs < 60 {
        "just now".to_owned()
    } else if secs < 3600 {
        format!("{}m ago", secs / 60)
    } else if secs < 86_400 {
        format!("{}h ago", secs / 3600)
    } else if secs < 30 * 86_400 {
        format!("{}d ago", secs / 86_400)
    } else {
        time::day_short(stamp, time::today())
    }
}

/// A dead button.
pub(super) fn disabled_button(theme: &Theme, key: &str, label: &str) -> El {
    disabled_button_with(theme, key, label, theme.fg.alpha(0.35))
}

fn disabled_button_with(theme: &Theme, key: &str, label: &str, ink: rune::Color) -> El {
    row()
        .key(key.to_owned())
        .h(32.0)
        .px(space::L)
        .gap(space::XS)
        .shrink_by(0.0)
        .radius(kit::radius::M)
        .center()
        .role("button")
        .label(label.to_owned())
        .disabled(true)
        .fill(theme.raised)
        .border(1.0, theme.border.alpha(0.35))
        .child(
            text(label.to_owned())
                .font(theme.text(size::UI, 500.0))
                .color(ink),
        )
}

/// A dead button with a spinner over its label; the label stays (invisible), so the width holds.
pub(super) fn busy_button(theme: &Theme, key: &str, label: &str, reduced_motion: bool) -> El {
    disabled_button_with(theme, key, label, theme.fg.alpha(0.0)).child(
        el().absolute(0.0, 0.0)
            .w_full()
            .h_full()
            .center()
            .child(kit::spinner_ring(theme, 14.0, theme.faint, reduced_motion)),
    )
}

pub fn view(s: &State, theme: &Theme, narrow: bool, reduced_motion: bool) -> El {
    let mut header = row()
        .key("memories-header")
        .w_full()
        .h(48.0)
        .shrink_by(0.0)
        .px(space::L)
        .gap(space::M)
        .center_y()
        .fill(theme.panel)
        .border_sides([0.0, 0.0, 1.0, 0.0], theme.hairline);

    if narrow {
        // The menu is one tap away from here too: the drawer opens over the page.
        header = header.child(kit::icon_button(
            theme,
            "memories-menu",
            &icons::MENU,
            "Open menu",
            |s: &mut State, tx: &mut rune::Tx| s.open_drawer(tx),
        ));
        header = header.child(
            focusable(row(), theme)
                .key("memories-back")
                .size(28.0, 28.0)
                .shrink_by(0.0)
                .radius(kit::radius::S)
                .center()
                .role("button")
                .label("Back")
                .hover_fill(theme.raised)
                .on_press(State::close_memories_page)
                .child(icons::view(&icons::BACK, 15.0, theme.muted)),
        );
    }

    header = header
        .child(icons::view(&icons::BRAIN, 16.0, theme.accent))
        .child(
            text("Memories")
                .font(theme.text(size::BODY, 600.0))
                .color(theme.fg)
                .truncate()
                .grow(1.0)
                .min_w(0.0),
        );

    let header = col()
        .w_full()
        .shrink_by(0.0)
        .pt(if narrow { theme.insets.strip_top } else { 0.0 })
        .fill(theme.panel)
        .border_sides([0.0, 0.0, 1.0, 0.0], theme.hairline)
        .child(header);

    let tabs = [
        Segment::new(MemorySubTab::Reflection, "Self-reflection"),
        Segment::new(MemorySubTab::Memories, "Memories"),
    ];
    let segmented = kit::segmented(
        theme,
        "memories-sub-tab",
        "Memory view",
        &tabs,
        s.memories.sub_tab,
        State::set_memories_sub_tab,
    );

    let pad_x = if narrow { space::L } else { space::XXL };
    let mut inner = col()
        .key("memories-body-inner")
        .w_full()
        .max_w(820.0)
        .gap(space::XL)
        .child(
            text(
                "Nightly self-reflection and the long-term memories agents carry across sessions.",
            )
            .font(theme.text(size::SMALL, 400.0))
            .color(theme.muted)
            .wrap()
            .w_full(),
        )
        .child(segmented);

    inner = match s.memories.sub_tab {
        MemorySubTab::Reflection => inner.child(reflection::view(s, theme, narrow, reduced_motion)),
        MemorySubTab::Memories => inner.child(list::view(s, theme, narrow)),
    };

    let body = col()
        .key("memories-scroll")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .px(pad_x)
        .pt(space::XL)
        .pb(space::XL
            + if narrow && theme.insets.keyboard == 0.0 {
                theme.insets.bottom
            } else {
                0.0
            })
        .scroll(ScrollSpec {
            stick_bottom: false,
        })
        .child(row().w_full().justify_center().child(inner));

    col()
        .key("memories-view")
        .w_full()
        .h_full()
        .pb(if narrow { theme.insets.keyboard } else { 0.0 })
        .fill(theme.canvas)
        .child(header)
        .child(body)
}

pub fn overlays(s: &State, theme: &Theme, width: f32, height: f32, narrow: bool) -> Option<El> {
    if s.active_page != super::state::ActivePage::Memories {
        return None;
    }
    if s.memories.model_picker.open {
        return Some(kit::picker::view(
            theme,
            &s.memories.model_picker,
            reflection::picker_data(s),
            reflection::picker_host(),
            kit::picker::Frame {
                anchor: reflection::MODEL_ANCHOR_KEY,
                width: kit::picker::frame_width(width, narrow),
                window_height: height,
                sheet: narrow,
            },
        ));
    }
    dropdowns::dropdown_overlay(s, theme)
}
