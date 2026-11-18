//! Small, bounded cache for live session views while the user navigates.

use std::collections::HashMap;

use mahcode_core::{SessionId, TokenUsage};

use super::{App, PendingAssistant, ProviderRetryStatus, SubagentInfo, SubagentViewState};
use crate::TranscriptState;

const MAX_CACHED_LIVE_SESSIONS: usize = 8;

#[derive(Clone)]
pub(super) struct SessionLiveSnapshot {
    transcript: TranscriptState,
    pending_assistant: Option<PendingAssistant>,
    pending_watchdog: Option<super::PendingWatchdog>,
    token_usage: TokenUsage,
    current_prompt_input_tokens: Option<u64>,
    is_running: bool,
    remote_only_running: bool,
    local_turn_message_id: Option<mahcode_core::MessageId>,
    provider_retry: Option<ProviderRetryStatus>,
    subagents: Vec<SubagentInfo>,
    subagent_views: HashMap<SessionId, SubagentViewState>,
    awaiting_terminal_idle: bool,
    abort_state: super::AbortState,
}

impl SessionLiveSnapshot {
    fn capture(app: &App) -> Self {
        Self {
            transcript: app.transcript.clone_without_selection(),
            pending_assistant: app.pending_assistant.clone(),
            pending_watchdog: app.pending_watchdog.clone(),
            token_usage: app.session_token_usage,
            current_prompt_input_tokens: app.current_prompt_input_tokens,
            is_running: app.is_running,
            remote_only_running: app.remote_only_running,
            local_turn_message_id: app.local_turn_message_id,
            provider_retry: app.provider_retry.clone(),
            subagents: app.subagents.clone(),
            subagent_views: clone_subagent_views(&app.subagent_views),
            awaiting_terminal_idle: app.awaiting_terminal_idle,
            abort_state: app.abort_state,
        }
    }

    fn restore(self, app: &mut App) {
        app.transcript = self.transcript;
        app.pending_assistant = self.pending_assistant;
        app.pending_watchdog = self.pending_watchdog;
        app.session_token_usage = self.token_usage;
        app.current_prompt_input_tokens = self.current_prompt_input_tokens;
        app.is_running = self.is_running;
        app.remote_only_running = self.remote_only_running;
        app.local_turn_message_id = self.local_turn_message_id;
        app.provider_retry = self.provider_retry;
        app.subagents = self.subagents;
        app.subagent_views = self.subagent_views;
        app.awaiting_terminal_idle = self.awaiting_terminal_idle;
        app.abort_state = self.abort_state;
    }
}

fn clone_subagent_views(
    views: &HashMap<SessionId, SubagentViewState>,
) -> HashMap<SessionId, SubagentViewState> {
    views
        .iter()
        .map(|(id, view)| {
            (
                *id,
                SubagentViewState {
                    transcript: view.transcript.clone_without_selection(),
                    pending_assistant: view.pending_assistant.clone(),
                    token_usage: view.token_usage,
                    current_prompt_input_tokens: view.current_prompt_input_tokens,
                    model_id: view.model_id.clone(),
                    subagent_started_at: view.subagent_started_at,
                    subagent_elapsed: view.subagent_elapsed,
                    status_updated_at: view.status_updated_at,
                    history_loaded: view.history_loaded,
                    is_running: view.is_running,
                },
            )
        })
        .collect()
}

impl App {
    /// Monotonic identity for async history requests targeting the active view.
    pub fn session_view_revision(&self) -> u64 {
        self.session_view_revision
    }

    /// Whether a response still belongs to the currently selected session view.
    pub fn is_current_session_view(&self, session_id: SessionId, revision: u64) -> bool {
        self.active_session_id == Some(session_id) && self.session_view_revision == revision
    }

    pub(crate) fn save_live_session_view(&mut self, session_id: SessionId) {
        let has_live_state = self.is_running
            || self.pending_assistant.is_some()
            || self.pending_watchdog.is_some()
            || self.subagents.iter().any(|agent| agent.status == "running");
        if !has_live_state {
            self.session_live_snapshots.remove(&session_id);
            self.session_live_snapshot_order
                .retain(|existing| *existing != session_id);
            return;
        }

        self.session_live_snapshots
            .insert(session_id, SessionLiveSnapshot::capture(self));
        self.session_live_snapshot_order
            .retain(|existing| *existing != session_id);
        self.session_live_snapshot_order.push_back(session_id);
        while self.session_live_snapshot_order.len() > MAX_CACHED_LIVE_SESSIONS {
            if let Some(expired) = self.session_live_snapshot_order.pop_front() {
                self.session_live_snapshots.remove(&expired);
            }
        }
    }

    pub(crate) fn restore_live_session_view(&mut self, session_id: SessionId) -> bool {
        let Some(snapshot) = self.session_live_snapshots.remove(&session_id) else {
            return false;
        };
        self.session_live_snapshot_order
            .retain(|existing| *existing != session_id);
        snapshot.restore(self);
        true
    }

    /// Drops cached transient state after authoritative persisted history is applied.
    pub fn forget_live_session_view(&mut self, session_id: SessionId) {
        self.session_live_snapshots.remove(&session_id);
        self.session_live_snapshot_order
            .retain(|existing| *existing != session_id);
    }

    /// Clears transient streaming state after terminal persisted history has
    /// been applied for the current session view.
    pub fn settle_session_view_from_history(
        &mut self,
        session_id: SessionId,
        revision: u64,
    ) -> bool {
        if !self.is_current_session_view(session_id, revision) {
            return false;
        }
        self.pending_assistant = None;
        self.pending_watchdog = None;
        self.is_running = false;
        self.remote_only_running = false;
        self.local_turn_message_id = None;
        self.awaiting_terminal_idle = false;
        self.abort_state = super::AbortState::Idle;
        self.clear_provider_retry();
        self.forget_live_session_view(session_id);
        true
    }

    /// Saves the active composer draft & prompt history for `session_id` and
    /// clears the input bar for the next session.
    pub(crate) fn save_session_draft(&mut self, session_id: SessionId) {
        let draft = self.input.take_draft();
        if draft.buffer.is_empty() && draft.history.is_empty() {
            self.session_drafts.remove(&session_id);
        } else {
            self.session_drafts.insert(session_id, draft);
        }
    }

    /// Restores a previously saved composer draft & prompt history for
    /// `session_id`, if any.
    pub(crate) fn restore_session_draft(&mut self, session_id: SessionId) {
        if let Some(draft) = self.session_drafts.remove(&session_id) {
            self.input.restore_draft(draft);
        }
    }
}
