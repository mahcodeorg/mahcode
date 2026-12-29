//! Leaving one server and connecting to another.

use rune::TextEdit;

use super::State;
use crate::model::api::Client;
use crate::model::auth::AuthState;
use crate::model::outbox::Outbox;
use crate::model::servers;
use crate::model::source::Source;
use crate::model::store;
use crate::ui::kit::picker::PickerState;
use crate::ui::{app_settings, overview, preferences, sidebar};

/// Result of attempting to switch to another server.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SwitchOutcome {
    Switched,
    AlreadyActive,
    NotFound,
    /// The switch would drop attachments; call `switch_server_anyway` to proceed.
    PendingAttachments {
        count: usize,
    },
}

impl State {
    /// The address of the connected server, or what the source calls itself.
    pub fn server_address(&self) -> &str {
        self.active_server_id
            .as_deref()
            .and_then(|id| self.servers.servers.iter().find(|s| s.id == id))
            .map_or(self.source_name.as_str(), |s| s.base_url.as_str())
    }

    /// Attachments in all chats. They are never written to disk, so a switch drops every one,
    /// the uploaded and the failed ones too.
    pub fn pending_attachments_count(&self) -> usize {
        self.attachments.values().map(|a| a.items.len()).sum()
    }

    /// Switches to another saved server unless that would drop attachments.
    pub fn switch_server(&mut self, id: &str) -> SwitchOutcome {
        if !self.servers.servers.iter().any(|s| s.id == id) {
            return SwitchOutcome::NotFound;
        }
        if self.active_server_id.as_deref() == Some(id) {
            return SwitchOutcome::AlreadyActive;
        }
        let count = self.pending_attachments_count();
        if count > 0 {
            return SwitchOutcome::PendingAttachments { count };
        }
        self.switch_server_anyway(id)
    }

    /// Switches to another saved server immediately, discarding pending attachments.
    /// Saves the old server's drafts/outbox, stops its connection, clears all per-server state,
    /// preserves window theme, bumps `generation`, and starts a fresh connection.
    pub fn switch_server_anyway(&mut self, id: &str) -> SwitchOutcome {
        let Some(server) = self.servers.servers.iter().find(|s| s.id == id).cloned() else {
            return SwitchOutcome::NotFound;
        };
        if self.active_server_id.as_deref() == Some(id) {
            return SwitchOutcome::AlreadyActive;
        }
        // The last save is made here, not by the loader; from now on that one writes nothing.
        if let Some(connection) = &self.connection {
            connection.stop_saving();
        }
        if self.persists
            && let Some(path) = &self.saved_path
        {
            let _ = store::save(path, &self.saved_snapshot());
        }
        // End the old connection before replacing channels or clearing state.
        self.link = None;
        self.connection.take();
        self.generation = self.generation.wrapping_add(1);
        let generation = self.generation;

        self.servers.select(&server.id);
        self.active_server_id = Some(server.id.clone());
        if let Some(path) = &self.servers_path {
            let _ = servers::save(path, &self.servers);
        }

        let token =
            servers::resolve_token(self.token_vault.as_ref(), &self.session_tokens, &server)
                .ok()
                .flatten();
        let source = Source::Daemon(Client::with_token(&server.base_url, token));

        let kept_prefs = self.app_prefs.clone();
        let kept_dark = self.dark;
        self.reset_for_server(server.name.clone());

        if let Some(updater) = self.updater.clone() {
            let conn = crate::connection::start_with_updater(
                updater,
                self,
                source,
                Some(&server),
                generation,
                crate::connection::StartOptions {
                    headless: rune::is_headless(),
                    ..crate::connection::StartOptions::default()
                },
            );
            self.connection = Some(conn);
        }
        // Theme stays with the app window across server switches.
        self.app_prefs = kept_prefs;
        self.dark = kept_dark;
        self.sync_probes();
        self.save();
        SwitchOutcome::Switched
    }

    /// Starts a fresh connection (new `AuthGate`) to the same server without losing drafts,
    /// messages waiting to be sent, or attachments. Re-reads the token from `resolve_token`.
    pub fn reconnect(&mut self) -> bool {
        let Some(id) = self.active_server_id.clone() else {
            return false;
        };
        let Some(server) = self.servers.servers.iter().find(|s| s.id == id).cloned() else {
            return false;
        };
        if let Some(connection) = &self.connection {
            connection.stop_saving();
        }
        self.link = None;
        self.connection.take();
        self.generation = self.generation.wrapping_add(1);
        let generation = self.generation;

        self.auth = AuthState::Ok;
        self.online = false;
        self.lost = false;
        self.bots_error = None;

        let token =
            servers::resolve_token(self.token_vault.as_ref(), &self.session_tokens, &server)
                .ok()
                .flatten();
        let source = Source::Daemon(Client::with_token(&server.base_url, token));

        if let Some(updater) = self.updater.clone() {
            let conn = crate::connection::start_with_updater(
                updater,
                self,
                source,
                Some(&server),
                generation,
                crate::connection::StartOptions {
                    headless: rune::is_headless(),
                    reconnect: true,
                    ..crate::connection::StartOptions::default()
                },
            );
            self.connection = Some(conn);
        }
        true
    }

    /// Reconnects the currently active server after its address changed: saves the old address's
    /// drafts, clears per-server state, and loads the new address's saved file.
    pub(super) fn reconnect_new_address(&mut self, id: &str) {
        let Some(server) = self.servers.servers.iter().find(|s| s.id == id).cloned() else {
            return;
        };
        if let Some(connection) = &self.connection {
            connection.stop_saving();
        }
        if self.persists
            && let Some(path) = &self.saved_path
        {
            let _ = store::save(path, &self.saved_snapshot());
        }
        self.link = None;
        self.connection.take();
        self.generation = self.generation.wrapping_add(1);
        let generation = self.generation;

        let token =
            servers::resolve_token(self.token_vault.as_ref(), &self.session_tokens, &server)
                .ok()
                .flatten();
        let source = Source::Daemon(Client::with_token(&server.base_url, token));

        let kept_prefs = self.app_prefs.clone();
        let kept_dark = self.dark;
        self.reset_for_server(server.name.clone());

        if let Some(updater) = self.updater.clone() {
            let conn = crate::connection::start_with_updater(
                updater,
                self,
                source,
                Some(&server),
                generation,
                crate::connection::StartOptions {
                    headless: rune::is_headless(),
                    ..crate::connection::StartOptions::default()
                },
            );
            self.connection = Some(conn);
        }
        self.app_prefs = kept_prefs;
        self.dark = kept_dark;
        self.sync_probes();
        self.save();
    }

    fn reset_for_server(&mut self, source_name: String) {
        self.bots.clear();
        self.bots_loaded = false;
        self.bots_error = None;
        self.bot_order.clear();
        self.ui_state_revision = 0;
        self.pending_moves.clear();
        self.saving_order = false;
        self.order_error = None;
        self.toast = None;
        self.toast_due = None;
        self.models.clear();
        self.choices.clear();
        self.favorites = None;
        self.engines.clear();
        self.picker = PickerState::default();
        self.selected = None;
        self.managed = None;
        self.overview = overview::Overview::default();
        self.preferences = preferences::Preferences::default();
        self.app_settings = app_settings::AppSettingsState::default();
        self.health = None;
        self.sidebar = sidebar::SidebarUi::default();
        self.chats.clear();
        self.expanded.clear();
        self.diff_ui.clear();
        self.pictures.reset();
        self.viewer = None;
        for item in self.attachments.values().flat_map(|a| &a.items) {
            self.composer_thumbs.evict(&item.id);
        }
        self.attachments.clear();
        self.composer_dragging = false;
        self.pending_send.clear();
        self.upload_tx = None;
        self.draft = TextEdit::default();
        self.composer_focused = false;
        self.drafts.clear();
        self.outbox = Outbox::default();
        self.online = false;
        self.lost = false;
        self.auth = AuthState::Ok;
        self.link = None;
        self.source_name = source_name;
    }
}
