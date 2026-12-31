//! Global Settings window/overlay: navigation, filter, phone layout, and pages.

mod about;
mod appearance;
mod automations;
mod devices;
mod general;
mod keyboard;
mod mcp;
mod models;
mod notifications;
pub mod panels;
mod permissions;
pub(in crate::ui) mod quota;
mod server;
mod speech;
mod telegram;
mod telegram_personal;
pub(crate) mod utility;
pub(crate) mod utility_card;
pub(crate) mod utility_why;

use std::cell::RefCell;
use std::fmt;

use rune::{El, Icon, TextEdit, col, row, text};
use serde_json::{Value, json};

use super::kit::picker::PickerState;
use super::kit::{self, NavGroup, NavItem, Search, SettingsShell, Theme, Tone, icons, size, space};
use super::{State, overview};
use crate::model::app_prefs::{self, FontSizePref, SettingsSection};
use crate::model::overview::types::{McpServer, UtilityModels};
use crate::model::settings::quota::{
    move_provider, normalize_model_value, set_mode, toggle_hidden,
};
use crate::model::settings::types::{
    Command, ModelCatalogItem, QuotaWarmupSettings, UsageOverview,
};
use crate::model::sidebar::types::{SidebarPrefs, UsageMode, UsagePrefs};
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
    pub ui_state_saved_usage: Option<UsagePrefs>,
    pub usage_overview: Option<UsageOverview>,
    pub usage_loading: bool,
    pub usage_error: Option<String>,
    pub warmup_saved: QuotaWarmupSettings,
    pub warmup_draft: QuotaWarmupSettings,
    pub warmup_loaded: bool,
    pub warmup_loading: bool,
    pub warmup_saving: bool,
    pub warmup_error: Option<String>,
    pub warmup_picker: PickerState,
    pub warmup_choices: Vec<Model>,
    pub models_catalog: Vec<ModelCatalogItem>,
    pub models_catalog_rev: u64,
    pub models_cache: RefCell<models::ModelsListCache>,
    pub models_loaded: bool,
    pub models_loading: bool,
    pub models_error: Option<String>,
    pub models_query: TextEdit,
    pub mcp_session_id: Option<String>,
    pub mcp_servers: Vec<McpServer>,
    pub mcp_loaded: bool,
    pub mcp_loading: bool,
    pub mcp_error: Option<String>,
    pub telegram: telegram::TelegramSettingsState,
    pub speech: speech::SpeechSettingsState,
    pub devices: devices::DevicesSettingsState,
}

/// Renders a disabled compact button using 35%-contrast theme colours (no `.opacity()` layer).
pub(super) fn disabled_small_button(
    theme: &Theme,
    key: &str,
    icon: Option<&'static Icon>,
    label: &str,
) -> El {
    let ink = theme.fg.alpha(0.35);
    let mut btn = row()
        .key(key.to_owned())
        .h(26.0)
        .px(space::M)
        .gap(space::XS)
        .shrink_by(0.0)
        .radius(kit::radius::S)
        .center()
        .role("button")
        .label(label.to_owned())
        .disabled(true)
        .fill(theme.canvas)
        .border(1.0, theme.border.alpha(0.35));
    if let Some(icon) = icon {
        btn = btn.child(icons::view(icon, 12.0, ink));
    }
    btn.child(
        text(label.to_owned())
            .font(theme.text(size::SMALL, 550.0))
            .color(ink),
    )
}

impl fmt::Debug for AppSettingsState {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("AppSettingsState")
            .field("open", &self.open)
            .field("section", &self.section)
            .field("phone_menu", &self.phone_menu)
            .field("utility_loaded", &self.utility_loaded)
            .field("utility_saving", &self.utility_saving)
            .field("ui_state_loading", &self.ui_state_loading)
            .field("ui_state_saving", &self.ui_state_saving)
            .field(
                "has_confirmed_sidebar_prefs",
                &self.confirmed_sidebar_prefs.is_some(),
            )
            .field("usage_loading", &self.usage_loading)
            .field("warmup_loaded", &self.warmup_loaded)
            .field("warmup_loading", &self.warmup_loading)
            .field("warmup_saving", &self.warmup_saving)
            .field("models_loaded", &self.models_loaded)
            .field("models_loading", &self.models_loading)
            .field("models_count", &self.models_catalog.len())
            .field("mcp_session_id", &self.mcp_session_id)
            .field("mcp_loaded", &self.mcp_loaded)
            .field("mcp_loading", &self.mcp_loading)
            .field("mcp_count", &self.mcp_servers.len())
            .finish_non_exhaustive()
    }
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

    fn sidebar_prefs_ready(&mut self) -> bool {
        if !self.sidebar.store.ui_state_loaded {
            return false;
        }
        self.ensure_confirmed_sidebar();
        true
    }

    pub(in crate::ui) fn put_ui_state(&mut self, patch: Value) {
        self.put_ui_state_from(
            patch,
            crate::model::settings::types::UiStateSaveOrigin::Other,
        );
    }

    pub(in crate::ui) fn put_ui_state_from(
        &mut self,
        patch: Value,
        origin: crate::model::settings::types::UiStateSaveOrigin,
    ) {
        self.app_settings.ui_state_saving = true;
        self.app_settings.ui_state_error = None;
        self.preferences.send_global(Command::PutUiState {
            base_revision: self.ui_state_revision,
            patch,
            origin,
        });
    }

    fn put_sidebar_ui_state(&mut self, patch: Value) {
        self.put_ui_state_from(
            patch,
            crate::model::settings::types::UiStateSaveOrigin::Sidebar,
        );
    }

    pub fn set_sidebar_group_by(&mut self, group_by: &'static str) {
        if !self.sidebar_prefs_ready() {
            return;
        }
        self.sidebar.store.ui_state.prefs.sidebar.group_by = group_by.to_owned();
        self.put_sidebar_ui_state(json!({ "prefs": { "sidebar": { "group_by": group_by } } }));
    }

    pub fn set_sidebar_sort(&mut self, sort: &'static str) {
        if !self.sidebar_prefs_ready() {
            return;
        }
        self.sidebar.store.ui_state.prefs.sidebar.sort = sort.to_owned();
        self.put_sidebar_ui_state(json!({ "prefs": { "sidebar": { "sort": sort } } }));
    }

    pub fn set_sidebar_filter(&mut self, filter: &'static str) {
        if !self.sidebar_prefs_ready() {
            return;
        }
        self.sidebar.store.ui_state.prefs.sidebar.filter = filter.to_owned();
        self.put_sidebar_ui_state(json!({ "prefs": { "sidebar": { "filter": filter } } }));
    }

    pub fn toggle_sidebar_show_archived(&mut self) {
        if !self.sidebar_prefs_ready() {
            return;
        }
        let next = !self.sidebar.store.ui_state.prefs.sidebar.show_archived;
        self.sidebar.store.ui_state.prefs.sidebar.show_archived = next;
        self.put_sidebar_ui_state(json!({ "prefs": { "sidebar": { "show_archived": next } } }));
    }

    pub fn toggle_sidebar_show_external_worktrees(&mut self) {
        if !self.sidebar_prefs_ready() {
            return;
        }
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
        self.put_sidebar_ui_state(
            json!({ "prefs": { "sidebar": { "show_external_worktrees": next } } }),
        );
    }

    pub fn toggle_sidebar_show_empty_primary(&mut self) {
        if !self.sidebar_prefs_ready() {
            return;
        }
        let next = !self.sidebar.store.ui_state.prefs.sidebar.show_empty_primary;
        self.sidebar.store.ui_state.prefs.sidebar.show_empty_primary = next;
        self.put_sidebar_ui_state(
            json!({ "prefs": { "sidebar": { "show_empty_primary": next } } }),
        );
    }

    pub fn toggle_sidebar_show_models(&mut self) {
        if !self.sidebar_prefs_ready() {
            return;
        }
        let next = !self.sidebar.store.ui_state.prefs.sidebar.show_models;
        self.sidebar.store.ui_state.prefs.sidebar.show_models = next;
        self.put_sidebar_ui_state(json!({ "prefs": { "sidebar": { "show_models": next } } }));
    }

    pub fn toggle_panel_sidebar_open(&mut self) {
        self.app_prefs.sidebar_open = !self.app_prefs.sidebar_open;
        self.save();
    }

    /// Sets whether the bot overview is open in `place`. For [`overview::Place::Beside`],
    /// this is the single source of truth that updates both `overview` and `app_prefs.overview_open`
    /// and persists `AppPrefs`. `Over` and `Page` stay ephemeral.
    pub fn set_overview_open(&mut self, place: overview::Place, open: bool) {
        if place == overview::Place::Beside {
            self.app_prefs.overview_open = open;
            panels::sync_right_panel(&self.app_prefs, &mut self.overview);
            self.save();
        } else {
            if place == overview::Place::Page && open {
                self.telemetry.sheet.close_now();
            }
            self.overview.set_open(place, open);
        }
    }

    pub fn toggle_panel_overview_open(&mut self) {
        self.set_overview_open(overview::Place::Beside, !self.app_prefs.overview_open);
    }

    pub fn set_status_bar_visible(&mut self, visible: bool) {
        self.sidebar.store.ui_state.prefs.panels.status_bar_visible = visible;
        if visible {
            self.preferences.send_global(Command::LoadRelayStatus);
        } else {
            self.close_status_bar_overlays();
        }
        self.put_ui_state(json!({ "prefs": { "panels": { "status_bar_visible": visible } } }));
    }

    pub fn toggle_status_bar_visible(&mut self) {
        let next = !self.sidebar.store.ui_state.prefs.panels.status_bar_visible;
        self.set_status_bar_visible(next);
    }

    pub fn toggle_status_bar_item(&mut self, id: &str) {
        self.toggle_status_bar_item_from_menu(id);
    }

    pub fn load_quota_settings(&mut self) {
        self.app_settings.usage_loading = true;
        self.app_settings.usage_error = None;
        self.app_settings.warmup_loading = true;
        self.app_settings.warmup_error = None;
        self.load_usage_overview();
        self.preferences.send_global(Command::LoadQuotaWarmup);
        if !self.sidebar.store.ui_state_loaded && !self.app_settings.ui_state_loading {
            self.app_settings.ui_state_loading = true;
            self.app_settings.ui_state_error = None;
            self.preferences.send_global(Command::LoadUiState);
        }
    }

    pub fn retry_quota_settings(&mut self) {
        self.app_settings.ui_state_error = None;
        self.load_quota_settings();
    }

    fn save_usage_prefs(&mut self, next: UsagePrefs) {
        if self.app_settings.ui_state_saved_usage.is_none() {
            self.app_settings.ui_state_saved_usage =
                Some(self.sidebar.store.ui_state.prefs.usage.clone());
        }
        self.sidebar.store.ui_state.prefs.usage = next.clone();
        self.put_ui_state_from(
            json!({ "prefs": { "usage": next } }),
            crate::model::settings::types::UiStateSaveOrigin::Usage,
        );
    }

    pub fn set_usage_mode(&mut self, mode: UsageMode) {
        let next = set_mode(&self.sidebar.store.ui_state.prefs.usage, mode);
        self.save_usage_prefs(next);
    }

    pub fn move_usage_provider(&mut self, id: &str, delta: isize) {
        let next = move_provider(&self.sidebar.store.ui_state.prefs.usage, id, delta);
        self.save_usage_prefs(next);
    }

    pub fn toggle_usage_provider(&mut self, id: &str) {
        let next = toggle_hidden(&self.sidebar.store.ui_state.prefs.usage, id);
        self.save_usage_prefs(next);
    }

    pub fn toggle_warmup_enabled(&mut self) {
        self.app_settings.warmup_draft.enabled = !self.app_settings.warmup_draft.enabled;
    }

    pub fn set_warmup_model(&mut self, model: Option<String>) {
        self.app_settings.warmup_draft.model = normalize_model_value(model.as_deref());
    }

    pub fn save_quota_warmup(&mut self) {
        if self.app_settings.warmup_saving || self.app_settings.warmup_loading {
            return;
        }
        self.app_settings.warmup_saving = true;
        self.app_settings.warmup_error = None;
        let payload = QuotaWarmupSettings {
            enabled: self.app_settings.warmup_draft.enabled,
            model: normalize_model_value(self.app_settings.warmup_draft.model.as_deref()),
        };
        self.preferences
            .send_global(Command::SaveQuotaWarmup(payload));
    }

    pub fn load_models_catalog(&mut self) {
        self.app_settings.models_loading = true;
        self.app_settings.models_error = None;
        self.preferences.send_global(Command::LoadModelsCatalog);
    }

    pub fn retry_models_catalog(&mut self) {
        self.load_models_catalog();
    }

    pub fn load_mcp_servers(&mut self, refresh: bool) {
        let Some(session_id) = self.chat_id() else {
            self.app_settings.mcp_session_id = None;
            self.app_settings.mcp_servers.clear();
            self.app_settings.mcp_loaded = false;
            self.app_settings.mcp_loading = false;
            self.app_settings.mcp_error = None;
            return;
        };
        if self.app_settings.mcp_session_id.as_deref() != Some(session_id.as_str()) {
            self.app_settings.mcp_session_id = Some(session_id.clone());
            self.app_settings.mcp_servers.clear();
            self.app_settings.mcp_loaded = false;
        }
        self.app_settings.mcp_loading = true;
        self.app_settings.mcp_error = None;
        self.preferences.send_global(Command::LoadSessionMcp {
            session_id,
            refresh,
        });
    }

    pub fn refresh_mcp_servers(&mut self) {
        if self.app_settings.mcp_loading {
            return;
        }
        self.load_mcp_servers(true);
    }

    pub fn refresh_open_app_settings(&mut self) {
        if !self.app_settings.open {
            return;
        }
        match self.app_settings.section {
            SettingsSection::Telegram => self.load_telegram_settings(),
            SettingsSection::Speech => self.load_speech_settings(),
            SettingsSection::Devices => self.load_devices_settings(),
            SettingsSection::Notifications => self.push_read_status(),
            _ => {}
        }
    }

    pub fn poll_app_settings(&mut self, clock: f64, tx: &mut rune::Tx) -> bool {
        self.poll_telegram_settings(clock, tx) | self.poll_speech_settings(clock, tx)
    }

    pub(in crate::ui) fn apply_settings_page_reply(
        &mut self,
        reply: crate::model::settings::types::Reply,
    ) -> Option<crate::model::settings::types::Reply> {
        let reply = telegram_personal::apply_reply(self, reply)?;
        let reply = speech::apply_reply(self, reply)?;
        devices::apply_reply(self, reply)
    }
}

fn nav_visual(id: SettingsSection) -> (&'static rune::Icon, Tone) {
    match id {
        SettingsSection::General => (&icons::SLIDERS_HORIZONTAL, Tone::Accent),
        SettingsSection::Appearance => (&icons::PALETTE, Tone::Accent),
        SettingsSection::Notifications => (&icons::BELL, Tone::Warn),
        SettingsSection::Keyboard => (&icons::KEYBOARD, Tone::Warn),
        SettingsSection::Models => (&icons::SPARK, Tone::Accent),
        SettingsSection::Utility => (&icons::WRENCH, Tone::Success),
        SettingsSection::Speech => (&icons::MIC, Tone::Attention),
        SettingsSection::Permissions => (&icons::SHIELD, Tone::Success),
        SettingsSection::Automations => (&icons::CALENDAR, Tone::Unread),
        SettingsSection::Mcp => (&icons::PLUG, Tone::Accent),
        SettingsSection::Telegram => (&icons::PLANE, Tone::Unread),
        SettingsSection::Server => (&icons::SERVER, Tone::Unread),
        SettingsSection::Devices => (&icons::SMARTPHONE, Tone::Success),
        SettingsSection::Quota => (&icons::GAUGE, Tone::Danger),
        SettingsSection::About => (&icons::REASONING, Tone::Neutral),
    }
}

pub fn view(s: &State, theme: &Theme, width: f32, height: f32) -> Vec<El> {
    if !s.app_settings.open {
        return Vec::new();
    }
    let phone = width < kit::SETTINGS_PHONE_BREAK;
    let filtered = app_prefs::filter_nav(&s.app_settings.filter.text, s.push.is_some());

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
    let page = match active {
        SettingsSection::General => general::view(s, theme, phone),
        SettingsSection::Appearance => appearance::view(s, theme, phone),
        SettingsSection::Notifications => notifications::view(s, theme, phone),
        SettingsSection::Keyboard => keyboard::view(s, theme, phone),
        SettingsSection::Models => models::view(s, theme, phone),
        SettingsSection::Utility => utility::view(s, theme, phone),
        SettingsSection::Speech => speech::view(s, theme, phone),
        SettingsSection::Permissions => permissions::view(s, theme, phone),
        SettingsSection::Automations => automations::view(s, theme, phone),
        SettingsSection::Mcp => mcp::view(s, theme, phone),
        SettingsSection::Telegram => telegram::view(s, theme, phone),
        SettingsSection::Server => server::view(s, theme, phone),
        SettingsSection::Devices => devices::view(s, theme, phone),
        SettingsSection::Quota => quota::view(s, theme, phone),
        SettingsSection::About => about::view(s, theme, phone),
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
    } else if active == SettingsSection::Quota {
        layers.extend(quota::overlays(s, theme, width, height, phone));
    } else if active == SettingsSection::Telegram {
        layers.extend(telegram::overlays(s, theme));
    } else if active == SettingsSection::Speech {
        layers.extend(speech::overlays(s, theme));
    } else if active == SettingsSection::Devices {
        layers.extend(devices::overlays(s, theme));
    }
    layers
}
