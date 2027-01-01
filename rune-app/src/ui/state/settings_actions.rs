//! Global Settings window and appearance actions.

use super::*;

impl State {
    /// Opens the global Settings window/overlay, optionally jumping to `section`.
    pub fn open_app_settings(&mut self, section: Option<SettingsSection>) {
        self.app_settings.open = true;
        self.reset_drawer();
        self.overview.sheet.close_now();
        self.telemetry.close();
        self.close_overlays();
        if let Some(sec) = section {
            self.app_settings.section = sec;
        }
        self.app_settings.phone_menu = false;
        if self.health.is_none() {
            self.ask(Request::Health);
        }
        match self.app_settings.section {
            SettingsSection::Utility => self.load_utility_settings(),
            SettingsSection::Quota => self.load_quota_settings(),
            SettingsSection::Models => self.load_models_catalog(),
            SettingsSection::Mcp => self.load_mcp_servers(false),
            SettingsSection::Telegram => self.load_telegram_settings(),
            SettingsSection::Speech => self.load_speech_settings(),
            SettingsSection::Devices => self.load_devices_settings(),
            SettingsSection::Notifications => self.push_read_status(),
            _ => {}
        }
    }

    pub fn close_app_settings(&mut self) {
        self.app_settings.open = false;
        self.app_settings.phone_menu = false;
        self.app_settings.utility_picker.open = false;
        self.app_settings.utility_picker_section = None;
        self.app_settings.utility_limit_open = false;
        self.app_settings.warmup_picker.open = false;
        self.invalidate_telegram_requests();
        self.invalidate_speech_requests();
        self.invalidate_devices_requests();
    }

    pub fn select_app_settings_section(&mut self, section: SettingsSection) {
        self.app_settings.section = section;
        self.app_settings.phone_menu = false;
        self.app_settings.utility_picker.open = false;
        self.app_settings.utility_picker_section = None;
        self.app_settings.utility_limit_open = false;
        self.app_settings.warmup_picker.open = false;
        self.invalidate_telegram_requests();
        self.invalidate_speech_requests();
        self.invalidate_devices_requests();
        match section {
            SettingsSection::Utility => self.load_utility_settings(),
            SettingsSection::Quota => self.load_quota_settings(),
            SettingsSection::Models => self.load_models_catalog(),
            SettingsSection::Mcp => self.load_mcp_servers(false),
            SettingsSection::Telegram => self.load_telegram_settings(),
            SettingsSection::Speech => self.load_speech_settings(),
            SettingsSection::Devices => self.load_devices_settings(),
            SettingsSection::Notifications => self.push_read_status(),
            _ => {}
        }
    }

    pub fn load_utility_settings(&mut self) {
        self.app_settings.utility_error = None;
        self.ask(Request::UtilityModels);
        self.ask(Request::UtilityConcurrency);
    }

    pub fn save_utility_models(
        &mut self,
        area: app_settings::UtilityArea,
        patch: UtilityModelsPatch,
    ) {
        if self.app_settings.utility_saving || !self.app_settings.utility_loaded {
            return;
        }
        self.app_settings.utility_saving = true;
        self.app_settings.utility_status = None;
        self.app_settings.utility_error = None;
        self.ask(Request::PutUtilityModels { area, patch });
    }

    pub fn save_utility_concurrency(&mut self, limit: u32) {
        if self.app_settings.utility_saving || !self.app_settings.utility_loaded {
            return;
        }
        self.app_settings.utility_saving = true;
        self.app_settings.utility_status = None;
        self.app_settings.utility_error = None;
        self.app_settings.utility_limit_open = false;
        self.ask(Request::SetUtilityConcurrency { limit });
    }

    pub fn set_theme_pref(&mut self, theme: ThemePref) {
        self.app_prefs.theme = theme;
        self.dark = theme.as_dark();
        self.save();
    }

    pub fn set_message_animations(&mut self, enabled: bool) {
        self.app_prefs.message_animations = enabled;
        if !enabled {
            for chat in self.chats.values_mut() {
                if !chat.entering.is_empty() {
                    chat.entering.clear();
                    chat.revision += 1;
                }
            }
        }
        self.save();
    }

    pub fn set_user_bubble_style(&mut self, style: crate::model::app_prefs::UserBubbleStyle) {
        if self.app_prefs.user_bubble_style == style {
            return;
        }
        self.app_prefs.user_bubble_style = style;
        for chat in self.chats.values_mut() {
            if chat.loaded {
                chat.revision += 1;
            }
        }
        self.save();
    }
}
