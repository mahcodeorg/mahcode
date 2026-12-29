//! Global Settings window/overlay: navigation, filter, phone layout, and pages.

mod about;
mod appearance;
mod general;
mod keyboard;
mod model_stats;
pub mod panels;
mod utility;

use rune::{El, TextEdit, col, row, text};
use serde_json::{Value, json};

use super::kit::picker::PickerState;
use super::kit::{self, NavGroup, NavItem, Search, SettingsShell, Theme, Tone, icons, size, space};
use super::{State, overview};
use crate::model::app_prefs::{self, FontSizePref, SectionMeta, SettingsSection};
use crate::model::overview::types::UtilityModels;
use crate::model::settings::types::Command;
use crate::model::sidebar::types::SidebarPrefs;
use crate::model::types::Model;

/// Which utility model slot is being configured.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UtilitySection {
    General,
    Private,
}

impl UtilitySection {
    pub fn as_str(self) -> &'static str {
        match self {
            UtilitySection::General => "general",
            UtilitySection::Private => "private",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            UtilitySection::General => "General",
            UtilitySection::Private => "Private",
        }
    }
}

/// Which area of the Utility models page a save or error belongs to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UtilityArea {
    General,
    Private,
    Defaults,
    Limit,
    Load,
}

/// State for the global Settings dialog.
#[derive(Default)]
pub struct AppSettingsState {
    pub open: bool,
    pub section: SettingsSection,
    pub phone_menu: bool,
    pub filter: TextEdit,
    pub utility_models: Option<UtilityModels>,
    pub utility_loaded: bool,
    pub utility_saving: bool,
    pub utility_status: Option<UtilityArea>,
    pub utility_error: Option<(UtilityArea, String)>,
    pub utility_concurrency: Option<u32>,
    pub utility_picker_section: Option<UtilitySection>,
    pub utility_picker: PickerState,
    pub utility_choices: Vec<Model>,
    pub utility_limit_open: bool,
    pub ui_state_loading: bool,
    pub ui_state_saving: bool,
    pub ui_state_error: Option<String>,
    pub confirmed_sidebar_prefs: Option<SidebarPrefs>,
    pub model_stats: model_stats::ModelStatsSettingsUi,
}

impl State {
    pub fn set_send_on_enter(&mut self, send_on_enter: bool) {
        self.app_prefs.send_on_enter = send_on_enter;
        self.save();
    }

    pub fn set_font_size_pref(&mut self, font_size: FontSizePref) {
        self.app_prefs.font_size = font_size;
        for chat in self.chats.values_mut() {
            chat.revision = chat.revision.wrapping_add(1);
        }
        self.save();
    }

    pub fn retry_ui_state(&mut self) {
        self.app_settings.ui_state_loading = true;
        self.app_settings.ui_state_error = None;
        self.preferences.send_global(Command::LoadUiState);
    }

    fn ensure_confirmed_sidebar(&mut self) {
        if self.app_settings.confirmed_sidebar_prefs.is_none() {
            self.app_settings.confirmed_sidebar_prefs =
                Some(self.sidebar.store.ui_state.prefs.sidebar.clone());
        }
    }

    fn put_ui_state(&mut self, patch: Value) {
        self.app_settings.ui_state_saving = true;
        self.app_settings.ui_state_error = None;
        self.preferences.send_global(Command::PutUiState {
            base_revision: self.ui_state_revision,
            patch,
        });
    }

    pub fn set_sidebar_group_by(&mut self, group_by: &'static str) {
        self.ensure_confirmed_sidebar();
        self.sidebar.store.ui_state.prefs.sidebar.group_by = group_by.to_owned();
        self.put_ui_state(json!({ "prefs": { "sidebar": { "group_by": group_by } } }));
    }

    pub fn set_sidebar_sort(&mut self, sort: &'static str) {
        self.ensure_confirmed_sidebar();
        self.sidebar.store.ui_state.prefs.sidebar.sort = sort.to_owned();
        self.put_ui_state(json!({ "prefs": { "sidebar": { "sort": sort } } }));
    }

    pub fn toggle_sidebar_show_archived(&mut self) {
        self.ensure_confirmed_sidebar();
        let next = !self.sidebar.store.ui_state.prefs.sidebar.show_archived;
        self.sidebar.store.ui_state.prefs.sidebar.show_archived = next;
        self.put_ui_state(json!({ "prefs": { "sidebar": { "show_archived": next } } }));
    }

    pub fn toggle_sidebar_show_external_worktrees(&mut self) {
        self.ensure_confirmed_sidebar();
        let next = !self
            .sidebar
            .store
            .ui_state
            .prefs
            .sidebar
            .show_external_worktrees;
        self.sidebar
            .store
            .ui_state
            .prefs
            .sidebar
            .show_external_worktrees = next;
        self.put_ui_state(json!({ "prefs": { "sidebar": { "show_external_worktrees": next } } }));
    }

    pub fn toggle_sidebar_show_empty_primary(&mut self) {
        self.ensure_confirmed_sidebar();
        let next = !self.sidebar.store.ui_state.prefs.sidebar.show_empty_primary;
        self.sidebar.store.ui_state.prefs.sidebar.show_empty_primary = next;
        self.put_ui_state(json!({ "prefs": { "sidebar": { "show_empty_primary": next } } }));
    }

    pub fn toggle_sidebar_show_models(&mut self) {
        self.ensure_confirmed_sidebar();
        let next = !self.sidebar.store.ui_state.prefs.sidebar.show_models;
        self.sidebar.store.ui_state.prefs.sidebar.show_models = next;
        self.put_ui_state(json!({ "prefs": { "sidebar": { "show_models": next } } }));
    }

    pub fn toggle_panel_sidebar_open(&mut self) {
        self.app_prefs.sidebar_open = !self.app_prefs.sidebar_open;
        self.save();
    }

    /// Sets whether the bot overview is open in `place`. For [`overview::Place::Beside`],
    /// this is the single source of truth that updates both `overview` and `app_prefs.right_panel_open`
    /// and persists `AppPrefs`. `Over` and `Page` stay ephemeral.
    pub fn set_overview_open(&mut self, place: overview::Place, open: bool) {
        if place == overview::Place::Beside {
            self.app_prefs.right_panel_open = open;
            panels::sync_right_panel(&self.app_prefs, &mut self.overview);
            self.save();
        } else {
            self.overview.set_open(place, open);
        }
    }

    pub fn toggle_panel_right_panel_open(&mut self) {
        self.set_overview_open(overview::Place::Beside, !self.app_prefs.right_panel_open);
    }
}

fn nav_visual(id: SettingsSection) -> (&'static rune::Icon, Tone) {
    match id {
        SettingsSection::General => (&icons::SETTINGS, Tone::Accent),
        SettingsSection::Appearance => (&icons::PALETTE, Tone::Accent),
        SettingsSection::Keyboard => (&icons::BRACES, Tone::Warn),
        SettingsSection::Models => (&icons::SPARK, Tone::Accent),
        SettingsSection::Utility => (&icons::CHIP, Tone::Success),
        SettingsSection::Speech => (&icons::MESSAGE, Tone::Warn),
        SettingsSection::Permissions => (&icons::SHIELD, Tone::Success),
        SettingsSection::Automations => (&icons::CALENDAR, Tone::Unread),
        SettingsSection::Mcp => (&icons::PLUG, Tone::Accent),
        SettingsSection::Telegram => (&icons::PLANE, Tone::Unread),
        SettingsSection::Server => (&icons::EXTERNAL, Tone::Unread),
        SettingsSection::Devices => (&icons::USER, Tone::Success),
        SettingsSection::Quota => (&icons::GAUGE, Tone::Danger),
        SettingsSection::About => (&icons::REASONING, Tone::Neutral),
    }
}

pub fn view(s: &State, theme: &Theme, width: f32, height: f32) -> Vec<El> {
    if !s.app_settings.open {
        return Vec::new();
    }
    let phone = width < kit::SETTINGS_PHONE_BREAK;
    let filtered = app_prefs::filter_groups(&s.app_settings.filter.text);

    let item_lists: Vec<Vec<NavItem<'_, SettingsSection>>> = filtered
        .iter()
        .map(|g| {
            g.sections
                .iter()
                .map(|sec| {
                    let (icon, tone) = nav_visual(sec.id);
                    NavItem {
                        id: sec.id,
                        label: sec.label,
                        icon,
                        tone,
                    }
                })
                .collect()
        })
        .collect();
    let groups: Vec<NavGroup<'_, SettingsSection>> = filtered
        .iter()
        .zip(item_lists.iter())
        .map(|(g, items)| NavGroup {
            heading: Some(g.heading),
            items: items.as_slice(),
        })
        .collect();

    let search = kit::search_field(
        theme,
        Search {
            key: "app-settings-filter",
            value: &s.app_settings.filter,
            placeholder: "Filter…",
            autofocus: false,
        },
        |st: &mut State| &mut st.app_settings.filter,
        |_, _| {},
    );

    let header = if phone {
        row()
            .w_full()
            .gap(space::M)
            .center_y()
            .child(
                text("Settings")
                    .font(theme.text(size::BODY, 600.0))
                    .color(theme.fg),
            )
            .child(col().grow(1.0).min_w(0.0).child(search))
    } else {
        col()
            .w_full()
            .gap(space::M)
            .child(
                text("Settings")
                    .font(theme.text(size::BODY, 600.0))
                    .color(theme.fg),
            )
            .child(search)
    };

    let active = s.app_settings.section;
    let meta = app_prefs::section_meta(active);
    let page = match active {
        SettingsSection::General => general::view(s, theme, phone),
        SettingsSection::Appearance => appearance::view(s, theme, phone),
        SettingsSection::Keyboard => keyboard::view(s, theme, phone),
        SettingsSection::Models => model_stats::models_page(s, theme, phone),
        SettingsSection::Utility => utility::view(s, theme, phone),
        SettingsSection::About => about::view(s, theme, phone),
        _ => placeholder(theme, meta, phone),
    };

    let content = col()
        .key(format!("app-settings-page-{active:?}"))
        .w_full()
        .child(page);

    let shell = kit::settings_shell(
        theme,
        SettingsShell {
            key: "app-settings",
            aria_label: "Settings",
            header,
            groups: &groups,
            active,
            phone,
            phone_menu: s.app_settings.phone_menu,
            phone_context: "Settings",
            close_disabled: false,
            footer: None,
            content,
        },
        State::select_app_settings_section,
        |st: &mut State| {
            st.app_settings.phone_menu = true;
        },
        State::close_app_settings,
    );

    let mut layers = vec![shell];
    if active == SettingsSection::Utility {
        layers.extend(utility::overlays(s, theme, width, height, phone));
    } else if active == SettingsSection::Models {
        layers.extend(model_stats::overlays(s, theme));
    }
    layers
}

fn placeholder(theme: &Theme, meta: SectionMeta, phone: bool) -> El {
    col()
        .w_full()
        .gap(kit::space::XL)
        .child(kit::section_header_opt(theme, meta.label, None, !phone))
        .child(kit::notice(
            theme,
            "app-settings-placeholder",
            Tone::Neutral,
            format!("{} is not yet in this app.", meta.label),
        ))
}
