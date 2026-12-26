//! Manual App clone implementation kept separate to keep app.rs focused.

use super::*;

impl Clone for App {
    fn clone(&self) -> Self {
        Self {
            theme: self.theme.clone(),
            renderer: MarkdownRenderer::new(),
            transcript: self.transcript.clone_without_selection(),
            input: self.input.clone(),
            command_suggestions: self.command_suggestions.clone(),
            skill_suggestions: self.skill_suggestions.clone(),
            available_skills: self.available_skills.clone(),
            mcp_servers: self.mcp_servers.clone(),
            side_panel: self.side_panel,
            active_modal: self.active_modal.clone(),
            abort_state: self.abort_state,
            connected: self.connected,
            active_session_id: self.active_session_id,
            subagents: self.subagents.clone(),
            active_model: self.active_model.clone(),
            watchdog_enabled: self.watchdog_enabled,
            watchdog_available: self.watchdog_available,
            watchdog_frequency_seconds: self.watchdog_frequency_seconds,
            watchdog_running: self.watchdog_running,
            compaction_settings: self.compaction_settings.clone(),
            configured_default_model: self.configured_default_model.clone(),
            pending_model_update: self.pending_model_update.clone(),
            pending_new_session_model: self.pending_new_session_model.clone(),
            modal_selected: self.modal_selected,
            modal_filter: self.modal_filter.clone(),
            session_token_usage: self.session_token_usage,
            current_prompt_input_tokens: self.current_prompt_input_tokens,
            is_running: self.is_running,
            remote_only_running: self.remote_only_running,
            provider_retry: self.provider_retry.clone(),
            animation_tick: self.animation_tick,
            session_title: self.session_title.clone(),
            available_sessions: self.available_sessions.clone(),
            sidebar_filter: self.sidebar_filter.clone(),
            sidebar_visible: self.sidebar_visible,
            sidebar_selected_session: self.sidebar_selected_session,
            sidebar_search_focused: self.sidebar_search_focused,
            sidebar_list_focused: self.sidebar_list_focused,
            sidebar_scroll: self.sidebar_scroll,
            pending_delete_confirmation: self.pending_delete_confirmation,
            sidebar_area: Mutex::new(
                *self
                    .sidebar_area
                    .lock()
                    .expect("sidebar area lock not poisoned"),
            ),
            telemetry_drawer: Mutex::new(
                *self
                    .telemetry_drawer
                    .lock()
                    .expect("telemetry drawer lock not poisoned"),
            ),
            pending_session_delete: self.pending_session_delete,
            available_models: self.available_models.clone(),
            favorite_models: self.favorite_models.clone(),
            pending_integration_provider: self.pending_integration_provider.clone(),
            cwd: self.cwd.clone(),
            should_quit: self.should_quit,
            git_branch: self.git_branch.clone(),
            status_hint: self.status_hint.clone(),
            status_hint_ttl: self.status_hint_ttl,
            queued_messages: self.queued_messages.clone(),
            queued_next_id: self.queued_next_id,
            steering_messages: self.steering_messages.clone(),
            awaiting_terminal_idle: self.awaiting_terminal_idle,
            copy_to_clipboard: Box::new(crate::clipboard::copy_to_clipboard),
            read_from_clipboard: Box::new(crate::clipboard::read_from_clipboard),
            pending_mouse_down: None,
            recent_paste: None,
            pending_session_switch: self.pending_session_switch,
            pending_session_create: self.pending_session_create,
            session_history_loading: self.session_history_loading,
            pending_session_rename: self.pending_session_rename.clone(),
            pending_provider_refresh: self.pending_provider_refresh,
            pending_handoff: self.pending_handoff.clone(),
            pending_handoff_lookup: self.pending_handoff_lookup,
            quota_display: self.quota_display.clone(),
            pending_question_answer: self.pending_question_answer.clone(),
            active_question_request: self.active_question_request.clone(),
            pending_permission_answer: self.pending_permission_answer.clone(),
            subagent_views: self
                .subagent_views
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
                .collect(),
            compaction_dividers: self.compaction_dividers.clone(),
            pending_assistant: self.pending_assistant.clone(),
            pending_watchdog: self.pending_watchdog.clone(),
            session_view_revision: self.session_view_revision,
            history_input_generation: self.history_input_generation,
            history_request_sequence: self.history_request_sequence,
            local_turn_message_id: self.local_turn_message_id,
            sent_user_message_ids: self.sent_user_message_ids.clone(),
            session_live_snapshots: self.session_live_snapshots.clone(),
            session_live_snapshot_order: self.session_live_snapshot_order.clone(),
            session_drafts: self.session_drafts.clone(),
            sessions_modal_show_current_project_only: self.sessions_modal_show_current_project_only,
        }
    }
}

impl std::fmt::Debug for App {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("App")
            .field("theme", &self.theme)
            .field("renderer", &"MarkdownRenderer")
            .field("transcript", &self.transcript)
            .field("input", &self.input)
            .field("command_suggestions", &self.command_suggestions)
            .field("side_panel", &self.side_panel)
            .field("active_modal", &self.active_modal)
            .field("abort_state", &self.abort_state)
            .field("connected", &self.connected)
            .field("active_session_id", &self.active_session_id)
            .field("subagents", &self.subagents)
            .field("active_model", &self.active_model)
            .field("modal_selected", &self.modal_selected)
            .field("modal_filter", &self.modal_filter)
            .field("session_token_usage", &self.session_token_usage)
            .field(
                "current_prompt_input_tokens",
                &self.current_prompt_input_tokens,
            )
            .field("is_running", &self.is_running)
            .field("provider_retry", &self.provider_retry)
            .field("animation_tick", &self.animation_tick)
            .field("session_title", &self.session_title)
            .field("available_sessions", &self.available_sessions)
            .field("cwd", &self.cwd)
            .field("git_branch", &self.git_branch)
            .field("status_hint", &self.status_hint)
            .field("status_hint_ttl", &self.status_hint_ttl)
            .field("queued_messages", &self.queued_messages)
            .field("queued_next_id", &self.queued_next_id)
            .field("pending_question_answer", &self.pending_question_answer)
            .field("active_question_request", &self.active_question_request)
            .field("pending_permission_answer", &self.pending_permission_answer)
            .field("copy_to_clipboard", &"fn pointer")
            .field("read_from_clipboard", &"fn pointer")
            .field("pending_assistant", &self.pending_assistant)
            .finish()
    }
}
