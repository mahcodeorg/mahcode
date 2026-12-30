//! Status bar, usage popover, and usage history state + actions on `State`.

use std::collections::{HashMap, HashSet};

use chrono::{Duration, Utc};
use serde_json::json;

use crate::model::app_prefs::SettingsSection;
use crate::model::server_rows::server_counts;
use crate::model::settings::types::{Command, RelayStatus, UsageHistory};
use crate::model::sidebar::types::{UsageMode, Workspace};
use crate::model::status_bar::{default_history_selection, toggle_item};
use crate::ui::State;

#[derive(Clone, Debug, Default)]
pub struct StatusBarState {
    pub relay: Option<RelayStatus>,
    /// Running background processes per session (ids), as far as the app has been told.
    pub proc_running: HashMap<String, HashSet<String>>,
    /// Sessions whose processes were asked for since the connection began.
    pub process_seeded_sessions: HashSet<String>,
    /// Sessions with a process question in flight, and those that changed meanwhile.
    pub proc_inflight: HashSet<String>,
    pub proc_stale: HashSet<String>,
    pub usage_refreshing: HashSet<String>,
    /// Ids a refresh-all added to `usage_refreshing` (it clears only those).
    pub usage_refresh_all_ids: HashSet<String>,
    /// Request order, as the web's `seqRef` / `fullSeqRef`.
    pub usage_seq: u64,
    pub usage_full_seq: u64,
    /// The overview read that is in flight, and whether another is wanted after it.
    pub usage_load_seq: Option<u64>,
    pub usage_dirty: bool,
    /// Why a refresh of one provider failed, by provider id.
    pub usage_errors: HashMap<String, String>,
    pub popover_open: bool,
    pub detail_provider: Option<String>,
    /// The popover row under the pointer.
    pub hovered_provider: Option<String>,
    pub history_open: bool,
    pub history_provider: Option<String>,
    pub history_window: Option<String>,
    pub history_range_days: u32,
    pub history_data: Option<UsageHistory>,
    pub history_loading: bool,
    pub history_error: Option<String>,
    pub context_menu_open: bool,
}

impl StatusBarState {
    /// How many background processes are running across the sessions the app knows of.
    pub fn running_processes(&self) -> usize {
        self.proc_running.values().map(HashSet::len).sum()
    }

    pub fn range_days(&self) -> u32 {
        if self.history_range_days == 30 { 30 } else { 7 }
    }
}

impl State {
    pub fn active_server_name(&self) -> String {
        if let Some(id) = &self.active_server_id
            && let Some(srv) = self.servers.servers.iter().find(|s| &s.id == id)
        {
            return crate::model::server_rows::row_label(&srv.name);
        }
        self.source_name.clone()
    }

    pub fn host_counts(&self) -> Option<(usize, usize)> {
        let (reachable, total) = server_counts(self);
        (total >= 2).then_some((reachable, total))
    }

    pub fn active_workspace(&self) -> Option<&Workspace> {
        let managed_ws_id = self
            .managed
            .as_deref()
            .and_then(|id| self.overview.store.session(id))
            .and_then(|s| s.workspace_id.as_deref());
        let ws_id = managed_ws_id.or(self.sidebar.store.ui_state.active_workspace_id.as_deref())?;
        self.sidebar
            .store
            .workspaces
            .values()
            .flatten()
            .find(|w| w.id == ws_id)
    }

    pub fn load_status_bar_data(&mut self) {
        self.load_usage_overview();
        self.preferences.send_global(Command::LoadRelayStatus);
    }

    pub fn toggle_usage_popover(&mut self) {
        if self.status_bar.popover_open {
            self.close_usage_popover();
            return;
        }
        self.status_bar.popover_open = true;
        self.status_bar.context_menu_open = false;
        // The detail card opens on hover or a press on a row, never by itself.
        self.status_bar.detail_provider = None;
        self.status_bar.hovered_provider = None;
        self.preferences.send_global(Command::LoadRelayStatus);
    }

    pub fn close_usage_popover(&mut self) {
        self.status_bar.popover_open = false;
        self.status_bar.detail_provider = None;
        self.status_bar.hovered_provider = None;
    }

    /// Closes everything the bar floats over the window: a new chat or a new server must not
    /// keep a popover, the history dialog or the item menu from the old one.
    pub fn close_status_bar_overlays(&mut self) {
        self.close_usage_popover();
        self.status_bar.history_open = false;
        self.status_bar.context_menu_open = false;
    }

    pub fn hover_usage_provider(&mut self, id: &str, hovered: bool) {
        if hovered {
            self.status_bar.hovered_provider = Some(id.to_owned());
            self.status_bar.detail_provider = Some(id.to_owned());
        } else if self.status_bar.hovered_provider.as_deref() == Some(id) {
            self.status_bar.hovered_provider = None;
        }
    }

    pub fn select_usage_detail_provider(&mut self, id: String) {
        self.status_bar.detail_provider = Some(id);
    }

    pub fn clear_usage_detail_provider(&mut self) {
        self.status_bar.detail_provider = None;
    }

    pub fn refresh_all_usage(&mut self) {
        if !self.status_bar.usage_refreshing.is_empty() {
            return;
        }
        let ids: Vec<String> = match &self.app_settings.usage_overview {
            Some(overview) => overview.providers.iter().map(|p| p.id.clone()).collect(),
            None => self.sidebar.store.ui_state.prefs.usage.order.clone(),
        };
        for id in ids {
            if self.status_bar.usage_refreshing.insert(id.clone()) {
                self.status_bar.usage_refresh_all_ids.insert(id);
            }
        }
        let sb = &mut self.status_bar;
        sb.usage_seq += 1;
        sb.usage_full_seq = sb.usage_seq;
        let seq = sb.usage_seq;
        self.preferences
            .send_global(Command::RefreshUsageAll { seq });
    }

    pub fn refresh_usage_provider(&mut self, id: String) {
        if self.status_bar.usage_refreshing.contains(&id) {
            return;
        }
        self.status_bar.usage_refreshing.insert(id.clone());
        self.status_bar.usage_seq += 1;
        let seq = self.status_bar.usage_seq;
        self.preferences
            .send_global(Command::RefreshUsageProvider { provider: id, seq });
    }

    pub fn toggle_usage_mode_from_bar(&mut self) {
        let current = self.sidebar.store.ui_state.prefs.usage.mode;
        let next = match current {
            UsageMode::Used => UsageMode::Left,
            UsageMode::Left => UsageMode::Used,
        };
        self.set_usage_mode(next);
    }

    pub fn open_usage_settings_from_bar(&mut self) {
        self.status_bar.popover_open = false;
        self.open_app_settings(Some(SettingsSection::Quota));
    }

    pub fn open_usage_history(&mut self) {
        self.status_bar.popover_open = false;
        self.overview.sheet.close_now();
        self.telemetry.close();
        self.status_bar.history_open = true;
        if self.status_bar.history_range_days != 30 {
            self.status_bar.history_range_days = 7;
        }
        let (provider, window) = match &self.app_settings.usage_overview {
            Some(overview) => {
                default_history_selection(overview, &self.sidebar.store.ui_state.prefs.usage)
            }
            None => ("claude".to_owned(), "5h".to_owned()),
        };
        self.status_bar.history_provider = Some(provider);
        self.status_bar.history_window = Some(window);
        self.fetch_usage_history();
    }

    pub fn close_usage_history(&mut self) {
        self.status_bar.history_open = false;
    }

    pub fn select_usage_history_window(&mut self, provider: String, window: String) {
        self.status_bar.history_provider = Some(provider);
        self.status_bar.history_window = Some(window);
        self.fetch_usage_history();
    }

    pub fn set_usage_history_range(&mut self, days: u32) {
        let days = if days == 30 { 30 } else { 7 };
        if self.status_bar.history_range_days == days {
            return;
        }
        self.status_bar.history_range_days = days;
        self.fetch_usage_history();
    }

    pub fn fetch_usage_history(&mut self) {
        let Some(provider) = self.status_bar.history_provider.clone() else {
            return;
        };
        let Some(window) = self.status_bar.history_window.clone() else {
            return;
        };
        let days = i64::from(self.status_bar.range_days());
        let since = (Utc::now() - Duration::days(days)).to_rfc3339();
        self.status_bar.history_loading = true;
        self.status_bar.history_error = None;
        self.preferences.send_global(Command::LoadUsageHistory {
            provider,
            window,
            days: days as u32,
            since: Some(since),
        });
    }

    pub fn open_status_bar_menu(&mut self) {
        self.close_usage_popover();
        self.overview.sheet.close_now();
        self.telemetry.close();
        self.status_bar.context_menu_open = true;
    }

    pub fn close_status_bar_menu(&mut self) {
        self.status_bar.context_menu_open = false;
    }

    pub fn toggle_status_bar_item_from_menu(&mut self, id: &str) {
        let hidden = toggle_item(
            &self.sidebar.store.ui_state.prefs.panels.status_bar_hidden,
            id,
        );
        self.sidebar.store.ui_state.prefs.panels.status_bar_hidden = hidden.clone();
        self.put_ui_state(json!({ "prefs": { "panels": { "status_bar_hidden": hidden } } }));
    }
}
