//! Leaving one server and connecting to another.

use std::collections::HashMap;

use rune::TextEdit;

use super::State;
use crate::model::auth::AuthState;
use crate::model::composer_attachments::UploadPhase;
use crate::model::outbox::Outbox;
use crate::model::servers::{self, Server};
use crate::model::source::Source;
use crate::model::store;
use crate::ui::kit::picker::PickerState;
use crate::ui::{ActivePage, app_settings, automations, memories, overview, preferences, sidebar};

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
    pub fn server_address(&self) -> String {
        self.active_server_id
            .as_deref()
            .and_then(|id| self.servers.servers.iter().find(|s| s.id == id))
            .map_or_else(
                || self.source_name.clone(),
                |s| match s.relay_info() {
                    Some(info) => servers::relay_display_address(&info.relay_url),
                    None => s.base_url.clone(),
                },
            )
    }

    /// URL passed to `mahcode tui --address ...` when copying a resume command.
    pub fn resume_address(&self) -> Option<String> {
        if let Some(server) = self
            .active_server_id
            .as_deref()
            .and_then(|id| self.servers.servers.iter().find(|s| s.id == id))
        {
            return Some(server.base_url.clone());
        }
        if self.source_name.starts_with("http://") || self.source_name.starts_with("https://") {
            return Some(self.source_name.clone());
        }
        None
    }

    /// Attachments in all chats. They are never written to disk, so a switch drops every one,
    /// the uploaded and the failed ones too.
    pub fn pending_attachments_count(&self) -> usize {
        let held: usize = self.held_files.values().map(|h| h.items.len()).sum();
        held + self
            .attachments
            .values()
            .map(|a| a.items.len())
            .sum::<usize>()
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
        self.servers.select(&server.id);
        if let Some(path) = &self.servers_path
            && let Err(err) = servers::save(path, &self.servers)
        {
            self.server_error = Some((server.id.clone(), format!("Couldn't save servers: {err}")));
        }
        self.active_server_id = Some(server.id.clone());
        self.open_server(&server, false);
        SwitchOutcome::Switched
    }

    /// Starts a fresh connection to the same server, with the token it has now. Drafts, messages
    /// waiting to be sent, attachments and the open chat stay.
    pub fn reconnect(&mut self) -> bool {
        let Some(server) = self
            .active_server_id
            .as_deref()
            .and_then(|id| self.servers.servers.iter().find(|s| s.id == id))
            .cloned()
        else {
            return false;
        };
        self.open_server(&server, true);
        true
    }

    /// Leaves the current connection and opens `server`. `stay` takes the person's unsent work
    /// along; everything read from the daemon is read again, because answers still on their way
    /// belong to the old connection and are ignored.
    pub(super) fn open_server(&mut self, server: &Server, stay: bool) {
        // What a question holds goes back to its box, to be saved or taken along with the rest.
        self.drop_all_switches();
        // The last save is made here, not by the loader; from now on that one writes nothing.
        if let Some(connection) = &self.connection {
            connection.stop_saving();
        }
        if stay {
            self.outbox.disconnected();
        }
        let snapshot = self.saved_snapshot();
        if self.persists
            && let Some(path) = &self.saved_path
        {
            let _ = store::save(path, &snapshot);
            let _ = crate::model::prompt_history::save(
                &crate::model::prompt_history::history_path(path),
                &self.composer_menu.prompt_history,
            );
        }
        // A delete on its way has no one to answer it once the connection is gone.
        let unknown = stay.then(|| self.unanswered_removal()).flatten();
        let (mut attachments, mut reopen, mut reopen_managed) = (HashMap::new(), None, None);
        let mut drafts_kept = None;
        let history_kept = stay.then(|| std::mem::take(&mut self.composer_menu.prompt_history));
        let child_kept = stay.then(|| self.take_child_reconnect()).flatten();
        if stay {
            let shown = self.active_page == ActivePage::NewSession;
            drafts_kept = Some((std::mem::take(&mut self.new_sessions), shown));
            attachments = std::mem::take(&mut self.attachments);
            for item in attachments.values_mut().flat_map(|a| &mut a.items) {
                if item.phase == UploadPhase::Uploading {
                    item.phase = UploadPhase::Ready;
                    item.progress = 0.0;
                    item.upload_id = None;
                }
            }
            reopen_managed = self
                .managed_session_id()
                .map(str::to_owned)
                .or_else(|| self.reopen_managed.take());
            reopen = self
                .selected_bot_id()
                .map(str::to_owned)
                .or_else(|| self.reopen.take());
        }
        // End the old connection before replacing channels or clearing state.
        self.link = None;
        self.connection.take();
        self.generation = self.generation.wrapping_add(1);
        self.probes.remove(&server.id);

        let (kept_prefs, kept_dark) = (self.app_prefs.clone(), self.dark);
        let downloads = stay.then(|| std::mem::take(&mut self.downloads));
        self.reset_for_server(server.name.clone());
        if let Some(downloads) = downloads {
            self.downloads = downloads;
        }
        self.attachments = attachments;
        self.reopen = reopen;
        self.reopen_managed = reopen_managed;
        self.reopen_child = child_kept;
        if let Some(history) = history_kept {
            self.composer_menu.prompt_history = history;
        }
        if stay {
            self.restore(snapshot);
        }
        if let Some((drafts, shown)) = drafts_kept {
            self.new_sessions = drafts.carried_over();
            if shown {
                self.active_page = ActivePage::NewSession;
            }
        }

        if let Some(updater) = self.updater.clone() {
            let source = Source::Daemon(self.client_for(server));
            let conn = crate::connection::start_with_updater(
                updater,
                self,
                source,
                Some(server),
                self.generation,
                crate::connection::StartOptions {
                    headless: self.headless || rune::is_headless(),
                    reconnect: stay,
                    ..crate::connection::StartOptions::default()
                },
            );
            self.connection = Some(conn);
            self.fetch_active_token(server);
        }
        // Theme stays with the app window across server switches.
        self.app_prefs = kept_prefs;
        crate::ui::app_settings::panels::sync_right_panel(&self.app_prefs, &mut self.overview);
        self.dark = kept_dark;
        if let Some(message) = unknown {
            self.show_toast(message, super::super::kit::ToastTone::Error);
        }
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
        self.copied = None;
        self.models.clear();
        self.choices.clear();
        self.favorites = None;
        self.engines.clear();
        self.picker = PickerState::default();
        self.layout = None;
        self.layout_sync.reset();
        self.tab_ui.reset();
        self.known_bot_sessions.clear();
        self.pruned_workspaces.clear();
        self.layout_seq = 0;
        self.overview = overview::Overview::default();
        self.telemetry = Default::default();
        self.session_card = Default::default();
        self.preferences = preferences::Preferences::default();
        self.app_settings = app_settings::AppSettingsState::default();
        // Its ids belong to the old server, an open editor's too.
        self.automations = automations::AutomationsPageState::default();
        self.active_page = ActivePage::default();
        self.memories = memories::MemoriesPageState::default();
        self.onboarding = Default::default();
        self.status_bar = super::super::status_bar::StatusBarState::default();
        self.reset_drawer();
        self.health = None;
        self.sidebar = sidebar::SidebarUi::default();
        self.chats.clear();
        self.stale_question_edit.clear();
        self.expanded.clear();
        self.diff_ui.clear();
        self.rail.reset();
        self.pictures.reset();
        self.downloads = Default::default();
        self.viewer = None;
        self.process_log = None;
        self.child_stack.clear();
        self.child_overlay = None;
        self.reopen_child = None;
        self.child_log.clear();
        for item in self.attachments.values().flat_map(|a| &a.items) {
            self.composer_thumbs.evict(&item.id);
        }
        self.attachments.clear();
        self.composer_dragging = false;
        self.pending_send.clear();
        self.previewing.clear();
        self.held_files.clear();
        self.switch_focus = None;
        self.pin_pending.clear();
        self.session_actions.reset();
        self.workspace_actions.reset();
        self.reopen_managed = None;
        self.upload_tx = None;
        self.draft = TextEdit::default();
        self.composer_focused = false;
        self.composer_menu.reset_for_server();
        self.permission_picker = super::super::permission_picker::PermissionPickerState::default();
        self.composer_more = None;
        self.attach_menu = None;
        self.session_permissions.clear();
        self.combine = Default::default();
        self.handoff = Default::default();
        self.branches = Default::default();
        self.actions = None;
        self.permission_pending.clear();
        self.permission_seq = 0;
        self.drafts.clear();
        self.outbox = Outbox::default();
        self.new_sessions.reset();
        self.last_model = None;
        self.online = false;
        self.lost = false;
        self.auth = AuthState::Ok;
        self.link = None;
        self.source_name = source_name;
    }
}
