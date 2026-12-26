use mahcode_core::{SessionId, SessionStatus, SystemEvent};

use super::{App, PendingAssistant, PendingTool, STATUS_HINT_TTL, app_modal};
use crate::modals::{PermissionPromptState, QuestionOption, QuestionState, TuiModal};
use crate::widgets::{ThinkingState, ToolCardState};
use crate::{TranscriptItem, TuiWsSender, WsServerMessage};

/// Close a tool card whose turn ended while the call was still running: the
/// completion event will never arrive, so the card would otherwise show a
/// spinner forever. It is marked `interrupted` rather than errored, since the
/// call may in fact have succeeded server-side.
fn close_orphaned_tool(card: &mut ToolCardState) {
    if card.completed {
        return;
    }
    card.completed = true;
    card.interrupted = true;
    card.finish_subagent_timer();
}

/// Returns the base model ID before any `#variant` or `:effort` suffix.
fn base_model_id(id: &str) -> &str {    if let Some((base, _)) = id.split_once('#') {
        return base;
    }
    if let Some((base, suffix)) = id.rsplit_once(':')
        && matches!(
            suffix.trim().to_ascii_lowercase().as_str(),
            "none" | "minimal" | "low" | "medium" | "high" | "xhigh" | "max"
        )
    {
        return base;
    }
    id
}

/// The session that `event` is about, if any. Mirrors the server-side
/// routing in `mahcode_server::ws::event_session_id` so the TUI only applies
/// events to its active session.
pub(super) fn event_session_id(event: &SystemEvent) -> Option<SessionId> {
    match event {
        SystemEvent::TokenDelta { session_id, .. }
        | SystemEvent::WatchdogStatus { session_id, .. }
        | SystemEvent::ProjectCompactionSettings { session_id, .. }
        | SystemEvent::WatchdogThinkingDelta { session_id, .. }
        | SystemEvent::WatchdogMessage { session_id, .. }
        | SystemEvent::ProviderRetry { session_id, .. }
        | SystemEvent::ToolStarted { session_id, .. }
        | SystemEvent::ToolCallPending { session_id, .. }
        | SystemEvent::ToolCompleted { session_id, .. }
        | SystemEvent::ThinkingDelta { session_id, .. }
        | SystemEvent::StepProgress { session_id, .. }
        | SystemEvent::BotContextUpdateStarted { session_id, .. }
        | SystemEvent::BotContextProgress { session_id, .. }
        | SystemEvent::BotContextUpdateFinished { session_id, .. }
        | SystemEvent::BotContextChanged { session_id, .. }
        | SystemEvent::BotAccessChanged { session_id, .. }
        | SystemEvent::CompactionStarted { session_id }
        | SystemEvent::CompactionCompleted { session_id, .. }
        | SystemEvent::TurnCompleted { session_id, .. }
        | SystemEvent::QuestionRequested { session_id, .. }
        | SystemEvent::SessionIdle { session_id }
        | SystemEvent::SessionRenamed { session_id, .. }
        | SystemEvent::SessionCreated { session_id }
        | SystemEvent::SessionMetadataChanged { session_id, .. }
        | SystemEvent::SessionModelChanged { session_id, .. }
        | SystemEvent::SessionDeleted { session_id }
        | SystemEvent::SessionStatusChanged { session_id, .. }
        | SystemEvent::SessionReadChanged { session_id, .. }
        | SystemEvent::ProcessStarted { session_id, .. }
        | SystemEvent::ProcessOutput { session_id, .. }
        | SystemEvent::ProcessFinished { session_id, .. }
        | SystemEvent::UserMessageAdded { session_id, .. }
        | SystemEvent::MessageAdded { session_id, .. }
        | SystemEvent::SessionHistoryChanged { session_id }
        | SystemEvent::SessionMigrationStarted { session_id, .. }
        | SystemEvent::SessionMigrationFinished { session_id, .. }
        | SystemEvent::SessionSummaryProgress { session_id, .. }
        | SystemEvent::UtilityRetry { session_id, .. }
        | SystemEvent::UtilityQueued { session_id, .. }
        | SystemEvent::WaitingMessagesChanged { session_id, .. }
        | SystemEvent::SessionHandoffStarted { session_id, .. }
        | SystemEvent::SessionHandoffFinished { session_id, .. } => Some(*session_id),
        SystemEvent::SubagentSpawned {
            parent_session_id, ..
        }
        | SystemEvent::SubagentCompleted {
            parent_session_id, ..
        } => Some(*parent_session_id),
        SystemEvent::ErrorOccurred { session_id, .. } => *session_id,
        SystemEvent::AutomationUpdated { .. }
        | SystemEvent::AutomationRun { .. }
        | SystemEvent::ReflectionStarted { .. }
        | SystemEvent::MailboxChanged { .. }
        | SystemEvent::BotAvatarAnimate { .. }
        | SystemEvent::SessionCombineUpdated { .. }
        | SystemEvent::SessionCombineRemoved { .. }
        | SystemEvent::SessionCombineRetry { .. }
        | SystemEvent::SessionCombineQueued { .. }
        | SystemEvent::WorkspaceCreated { .. }
        | SystemEvent::WorkspaceUpdated { .. }
        | SystemEvent::WorkspaceDeleted { .. }
        | SystemEvent::UiStateChanged { .. }
        | SystemEvent::UsageUpdated { .. }
        | SystemEvent::WorkspaceLayoutChanged { .. }
        | SystemEvent::ReflectionFinished { .. } => None,
    }
}

impl App {
    /// Incorporates one server message into app state. `ws_sender` is used to
    /// dispatch the next queued message when the active turn completes.
    pub fn handle_server_message(&mut self, msg: WsServerMessage, ws_sender: &TuiWsSender) {
        match msg {
            WsServerMessage::Subscribed { session_id } => {
                self.connected = true;
                self.clear_provider_retry();
                if self.active_session_id.is_none() && session_id.is_some() {
                    self.reset_telemetry_drawer_scroll();
                    self.active_session_id = session_id;
                }
            }
            WsServerMessage::Pong
            | WsServerMessage::MessageAccepted { .. }
            | WsServerMessage::MessagesAccepted { .. } => self.connected = true,
            WsServerMessage::SteerAccepted { steer_id } => {
                self.handle_steer_accepted(steer_id);
            }
            WsServerMessage::SteerRejected { steer_id, .. } => {
                self.handle_steer_rejected(steer_id, ws_sender);
            }
            WsServerMessage::PermissionRequested {
                request_id,
                session_id,
                prompt_session_id,
                message_id: _,
                call_id: _,
                tool_name,
                canonical_target,
                suggested_directory,
                capability,
                detail,
            } => {
                self.connected = true;
                if self.active_session_id == Some(prompt_session_id)
                    || self.active_session_id == Some(session_id)
                {
                    self.active_modal = Some(TuiModal::Permission(PermissionPromptState::new(
                        session_id,
                        prompt_session_id,
                        request_id,
                        tool_name,
                        canonical_target.to_string_lossy(),
                        suggested_directory.to_string_lossy(),
                        capability,
                    )
                    .with_detail(detail)));
                }
            }
            WsServerMessage::Error { .. } => {
                self.connected = false;
            }
            WsServerMessage::Event(event) => {
                // Keep the sessions switcher list updated across all sessions
                // whenever a session is created or renamed.
                app_modal::record_session_meta_event(self, &event);
                if let SystemEvent::SessionStatusChanged { session_id, status } = &event {
                    if let Some(session) = self
                        .available_sessions
                        .iter_mut()
                        .find(|item| item.id == *session_id)
                    {
                        session.status = format!("{status:?}").to_lowercase();
                    }
                }
                if app_modal::handle_subagent_event(self, &event) {
                    return;
                }

                // Events are routed to the active session; a global error
                // (ErrorOccurred with no session) is shown regardless.
                let targeted = match (event_session_id(&event), self.active_session_id) {
                    (Some(id), Some(active)) => id == active,
                    (None, _) => matches!(event, SystemEvent::ErrorOccurred { .. }),
                    _ => false,
                };
                if !targeted {
                    return;
                }

                match event {
                    SystemEvent::ProviderRetry {
                        message_id,
                        attempt,
                        max_retries,
                        error,
                        retry_in_seconds,
                        ..
                    } => {
                        if let Some(pending) = &mut self.pending_assistant {
                            if pending.message_id == message_id {
                                pending.content.clear();
                                pending.thinking = None;
                                pending.tools.clear();
                                self.refresh_pending();
                            }
                        }
                        let retry = super::ProviderRetryStatus {
                            attempt,
                            max_retries,
                            error,
                            started_at: std::time::Instant::now(),
                            retry_in_seconds,
                        };
                        self.transcript
                            .set_provider_retry_notice(retry.transcript_message());
                        self.provider_retry = Some(retry);
                        self.restore_parent_running_status(true);
                    }
                    SystemEvent::ThinkingDelta {
                        message_id, delta, ..
                    } => {
                        self.clear_provider_retry();
                        let should_split = self
                            .pending_assistant
                            .as_ref()
                            .is_some_and(|p| !p.content.is_empty() || !p.tools.is_empty());
                        let pending = if should_split {
                            self.split_pending_step(message_id)
                        } else {
                            self.ensure_pending(message_id)
                        };
                        match &mut pending.thinking {
                            Some(thinking) => thinking.thinking.push_str(&delta),
                            None => pending.thinking = Some(ThinkingState::new(delta)),
                        }
                        self.refresh_pending();
                    }
                    SystemEvent::TokenDelta {
                        message_id, delta, ..
                    } => {
                        self.clear_provider_retry();
                        if delta.is_empty() {
                            return;
                        }
                        let should_split = self
                            .pending_assistant
                            .as_ref()
                            .is_some_and(|p| !p.tools.is_empty());
                        let pending = if should_split {
                            self.split_pending_step(message_id)
                        } else {
                            self.ensure_pending(message_id)
                        };
                        // As soon as content tokens stream, the thinking trace
                        // is done: freeze the `+ Thought` timer.
                        pending.thinking = match pending.thinking.take() {
                            Some(thinking) if thinking.is_active => Some(thinking.finish()),
                            other => other,
                        };
                        pending.content.push_str(&delta);
                        self.refresh_pending();
                    }
                    SystemEvent::ToolStarted {
                        message_id,
                        call_id,
                        tool_name,
                        arguments,
                        ..
                    } => {
                        self.clear_provider_retry();
                        let pending = self.ensure_pending(message_id);
                        // Freeze the thinking timer as soon as tool execution
                        // starts so tool-only steps never keep counting.
                        pending.thinking = match pending.thinking.take() {
                            Some(thinking) if thinking.is_active => Some(thinking.finish()),
                            other => other,
                        };
                        let is_subagent = matches!(tool_name.as_str(), "subagent" | "spawn_agent");
                        let (tool_name, arguments) = crate::widgets::canonical_tool(
                            tool_name,
                            arguments.unwrap_or(serde_json::Value::Null),
                        );
                        let mut card = ToolCardState {
                            tool_name,
                            arguments,
                            ..Default::default()
                        };
                        if is_subagent {
                            card.subagent_started_at = Some(std::time::Instant::now());
                        }
                        pending.tools.push(PendingTool { call_id, card });
                        self.refresh_pending();
                    }
                    SystemEvent::ToolCompleted {
                        call_id,
                        is_error,
                        output,
                        images,
                        ..
                    } => {
                        if let Some(pending) = &mut self.pending_assistant {
                            if let Some(tool) = pending
                                .tools
                                .iter_mut()
                                .find(|tool| tool.call_id == call_id)
                            {
                                let waiting_for_child =
                                    tool.card.is_background_subagent() && !is_error;
                                if !waiting_for_child {
                                    tool.card.is_error = is_error;
                                    tool.card.completed = true;
                                    if matches!(
                                        tool.card.tool_name.as_str(),
                                        "subagent" | "spawn_agent"
                                    ) {
                                        tool.card.finish_subagent_timer();
                                    }
                                }
                                if let Some(out) = output {
                                    tool.card.output = Some(out);
                                }
                                if !images.is_empty() {
                                    tool.card.images = images;
                                }
                            }
                            self.refresh_pending();
                        }
                    }
                    SystemEvent::SessionStatusChanged { status, .. } => {
                        match status {
                            SessionStatus::Running => {
                                self.restore_parent_running_status(true);
                            }
                            SessionStatus::Idle => {
                                self.clear_provider_retry();
                                if self.awaiting_terminal_idle {
                                    self.awaiting_terminal_idle = false;
                                    // Drain queued input before stopping.
                                    if !self.dispatch_next_queued(ws_sender) {
                                        self.restore_parent_running_status(false);
                                    }
                                } else if !self.has_local_parent_turn() {
                                    self.restore_parent_running_status(false);
                                }
                            }
                            SessionStatus::Faulted | SessionStatus::Completed => {
                                self.clear_provider_retry();
                                self.awaiting_terminal_idle = false;
                                self.restore_parent_running_status(false);
                            }
                        }
                    }
                    SystemEvent::TurnCompleted { .. } => {
                        self.clear_provider_retry();
                        self.awaiting_terminal_idle = true;
                        let Some(pending) = self.pending_assistant.take() else {
                            return;
                        };
                        let thinking = pending.thinking.map(|thinking| thinking.finish());
                        let item = TranscriptItem::Assistant {
                            content: pending.content,
                            thinking,
                            tools: pending
                                .tools
                                .into_iter()
                                .map(|mut tool| {
                                    close_orphaned_tool(&mut tool.card);
                                    tool.card
                                })
                                .collect(),
                            duration: Some(pending.started_at.elapsed()),
                        };

                        self.transcript.replace_at(pending.transcript_index, item);
                        // Successful turns end with SessionStatusChanged(Idle).
                        // That terminal event owns the once-only queue drain.
                    }
                    SystemEvent::ErrorOccurred { message, .. } => {
                        self.clear_provider_retry();
                        self.awaiting_terminal_idle = false;
                        if let Some(pending) = self.pending_assistant.take() {
                            self.transcript.replace_at(
                                pending.transcript_index,
                                TranscriptItem::Assistant {
                                    content: pending.content,
                                    thinking: pending.thinking.map(|thinking| thinking.finish()),
                                    tools: pending
                                        .tools
                                        .into_iter()
                                        .map(|mut tool| {
                                            close_orphaned_tool(&mut tool.card);
                                            tool.card
                                        })
                                        .collect(),
                                    duration: Some(pending.started_at.elapsed()),
                                },
                            );
                        }
                        self.transcript
                            .push(TranscriptItem::System(format!("Error: {message}")));
                        if !self.dispatch_next_queued(ws_sender) {
                            self.is_running = false;
                        }
                    }
                    SystemEvent::SubagentSpawned {
                        child_session_id,
                        call_id,
                        agent,
                        model_id,
                        ..
                    } => {
                        app_modal::record_subagent_spawned(
                            self,
                            child_session_id,
                            agent,
                            model_id,
                            call_id.as_deref(),
                        );
                    }
                    SystemEvent::SubagentCompleted {
                        child_session_id,
                        success,
                        ..
                    } => {
                        app_modal::record_subagent_completed(self, child_session_id, success);
                    }
                    SystemEvent::QuestionRequested {
                        session_id,
                        message_id,
                        call_id,
                        question,
                        options,
                        multi,
                    } => {
                        if let Some(pending) = self.pending_assistant.take() {
                            self.transcript.replace_at(
                                pending.transcript_index,
                                TranscriptItem::Assistant {
                                    content: pending.content,
                                    thinking: pending.thinking.map(|thinking| thinking.finish()),
                                    tools: pending
                                        .tools
                                        .into_iter()
                                        .map(|tool| tool.card)
                                        .collect(),
                                    duration: Some(pending.started_at.elapsed()),
                                },
                            );
                        }
                        self.awaiting_terminal_idle = false;
                        self.is_running = false;
                        self.active_question_request = Some((session_id, message_id, call_id));
                        self.active_modal = Some(TuiModal::Question(QuestionState::from_prompt(
                            "Question",
                            question,
                            options
                                .into_iter()
                                .map(|option| QuestionOption {
                                    label: option.label,
                                    description: option.description,
                                    recommended: option.recommended,
                                })
                                .collect(),
                            multi,
                        )));
                        self.modal_selected = 0;
                    }
                    SystemEvent::SessionIdle { .. } => {
                        self.clear_provider_retry();
                    }
                    SystemEvent::UserMessageAdded {
                        message_id,
                        content,
                        ..
                    } => {
                        if !self.sent_user_message_ids.remove(&message_id) {
                            if let Some(pending) = self.pending_assistant.take() {
                                let thinking = pending.thinking.map(|t| t.finish());
                                let item = TranscriptItem::Assistant {
                                    content: pending.content,
                                    thinking,
                                    tools: pending
                                        .tools
                                        .into_iter()
                                        .map(|tool| tool.card)
                                        .collect(),
                                    duration: Some(pending.started_at.elapsed()),
                                };
                                self.transcript.replace_at(pending.transcript_index, item);
                            }
                            self.transcript.push(TranscriptItem::User(content));
                        }
                    }
                    SystemEvent::StepProgress {
                        session_id,
                        token_usage,
                        ..
                    } if Some(session_id) == self.active_session_id => {
                        self.current_prompt_input_tokens = Some(token_usage.input_tokens);
                        // Accumulate live token accounting from the runner so
                        // the footer metric and telemetry panel stay current.
                        self.session_token_usage.input_tokens = self
                            .session_token_usage
                            .input_tokens
                            .saturating_add(token_usage.input_tokens);
                        self.session_token_usage.output_tokens = self
                            .session_token_usage
                            .output_tokens
                            .saturating_add(token_usage.output_tokens);
                        self.session_token_usage.reasoning_tokens = self
                            .session_token_usage
                            .reasoning_tokens
                            .saturating_add(token_usage.reasoning_tokens);
                        self.session_token_usage.cache_read_tokens = self
                            .session_token_usage
                            .cache_read_tokens
                            .saturating_add(token_usage.cache_read_tokens);
                        self.session_token_usage.cache_write_tokens = self
                            .session_token_usage
                            .cache_write_tokens
                            .saturating_add(token_usage.cache_write_tokens);
                    }
                    SystemEvent::UtilityRetry {
                        attempt,
                        max_retries,
                        retry_in_seconds,
                        ..
                    } => {
                        self.status_hint = Some(format!(
                            "Summary request failed · retrying {attempt} of {max_retries} in {retry_in_seconds}s"
                        ));
                        self.status_hint_ttl = 90;
                    }
                    SystemEvent::UtilityQueued { waiting: true, .. } => {
                        self.status_hint = Some("Waiting for a free slot".to_string());
                        self.status_hint_ttl = 90;
                    }
                    SystemEvent::CompactionStarted { session_id } => {
                        self.append_compaction_divider(session_id, "--- Compaction Started ---");
                    }
                    SystemEvent::CompactionCompleted {
                        session_id,
                        tokens_before,
                        tokens_after,
                        summary,
                        ..
                    } => {
                        if let Some(ref summary_text) = summary {
                            if !summary_text.trim().is_empty() {
                                self.append_compaction_summary(session_id, summary_text);
                            }
                        }
                        self.append_compaction_divider(session_id, "--- Compaction Completed ---");
                        self.status_hint = Some(format!(
                            "✓ Context compacted ({tokens_before} → {tokens_after} tokens)"
                        ));
                        self.status_hint_ttl = STATUS_HINT_TTL;
                    }
                    SystemEvent::SessionRenamed { title, .. } => {
                        self.session_title = title;
                    }
                    SystemEvent::WatchdogStatus {
                        enabled,
                        available,
                        frequency_seconds,
                        running,
                        ..
                    } => {
                        self.watchdog_enabled = enabled;
                        self.watchdog_available = available;
                        self.watchdog_frequency_seconds = frequency_seconds;
                        self.watchdog_running = running;
                        if running {
                            if self.pending_watchdog.is_none() {
                                let thinking = ThinkingState::new(
                                    "analyzing session state and progress...".to_string(),
                                );
                                let index = self.transcript.push(TranscriptItem::Watchdog {
                                    thinking: Some(thinking.clone()),
                                    message: None,
                                    kind: None,
                                    duration: None,
                                });
                                self.pending_watchdog = Some(crate::app::PendingWatchdog {
                                    transcript_index: index,
                                    started_at: std::time::Instant::now(),
                                    thinking,
                                    message: None,
                                    kind: None,
                                });
                            }
                        } else if let Some(pending) = self.pending_watchdog.take() {
                            let duration = pending.started_at.elapsed();
                            let mut thinking = pending.thinking.finish();
                            if thinking.thinking == "analyzing session state and progress..." {
                                thinking.thinking =
                                    "session consistent; no intervention needed".to_string();
                            }
                            self.transcript.replace_at(
                                pending.transcript_index,
                                TranscriptItem::Watchdog {
                                    thinking: Some(thinking),
                                    message: pending.message,
                                    kind: pending.kind,
                                    duration: Some(duration),
                                },
                            );
                        }
                    }
                    SystemEvent::ProjectCompactionSettings {
                        model,
                        context_limit,
                        session_model_context_window,
                        custom_prompt,
                        settings_valid,
                        ..
                    } => {
                        self.compaction_settings = Some(crate::telemetry::CompactionSettingsInfo {
                            model,
                            context_limit,
                            session_model_context_window,
                            custom_prompt,
                            settings_valid,
                        });
                    }
                    SystemEvent::WatchdogThinkingDelta { delta, .. } => {
                        if delta.is_empty() {
                            return;
                        }
                        if let Some(pending) = &mut self.pending_watchdog {
                            if pending.thinking.thinking
                                == "analyzing session state and progress..."
                            {
                                pending.thinking.thinking.clear();
                            }
                            pending.thinking.thinking.push_str(&delta);
                            let item = TranscriptItem::Watchdog {
                                thinking: Some(pending.thinking.clone()),
                                message: pending.message.clone(),
                                kind: pending.kind.clone(),
                                duration: None,
                            };
                            self.transcript.replace_at(pending.transcript_index, item);
                        }
                    }
                    SystemEvent::WatchdogMessage { kind, content, .. } => {
                        if let Some(pending) = self.pending_watchdog.take() {
                            let duration = pending.started_at.elapsed();
                            let thinking = pending.thinking.finish();
                            self.transcript.replace_at(
                                pending.transcript_index,
                                TranscriptItem::Watchdog {
                                    thinking: Some(thinking),
                                    message: Some(content),
                                    kind: Some(kind),
                                    duration: Some(duration),
                                },
                            );
                        } else {
                            self.transcript.push(TranscriptItem::Watchdog {
                                thinking: None,
                                message: Some(content),
                                kind: Some(kind),
                                duration: None,
                            });
                        }
                    }
                    SystemEvent::SessionModelChanged {
                        selected_model, ..
                    } => {
                        if let Some(model_id) = selected_model {
                            self.active_model = Some(model_id.clone());
                            let base = base_model_id(&model_id);
                            let found = self
                                .available_models
                                .iter()
                                .find(|m| m.id == model_id)
                                .or_else(|| {
                                    self.available_models
                                        .iter()
                                        .find(|m| base_model_id(&m.id) == base)
                                });
                            self.input.model_label = if let Some(m) = found {
                                crate::widgets::input::format_model_label(&m.provider, &m.name)
                            } else if let Some((provider, name)) = model_id.split_once('/') {
                                crate::widgets::input::format_model_label(provider, name)
                            } else {
                                model_id
                            };
                        } else {
                            self.active_model = None;
                            self.input.model_label.clear();
                        }
                    }
                    _ => {}
                }
            }
        }
    }

    /// Finalizes the current in-progress assistant card (freezing thinking timer and recording duration)
    /// and starts a new `PendingAssistant` / `TranscriptItem::Assistant` for the subsequent step.
    pub(crate) fn split_pending_step(
        &mut self,
        message_id: mahcode_core::MessageId,
    ) -> &mut PendingAssistant {
        if let Some(prev) = self.pending_assistant.take() {
            let thinking = prev.thinking.map(|t| t.finish());
            let item = TranscriptItem::Assistant {
                content: prev.content,
                thinking,
                tools: prev.tools.into_iter().map(|tool| tool.card).collect(),
                duration: Some(prev.started_at.elapsed()),
            };
            self.transcript.replace_at(prev.transcript_index, item);
        }
        let index = self.transcript.push(TranscriptItem::Assistant {
            content: String::new(),
            thinking: None,
            tools: Vec::new(),
            duration: None,
        });
        self.pending_assistant = Some(PendingAssistant {
            message_id,
            content: String::new(),
            thinking: None,
            tools: Vec::new(),
            transcript_index: index,
            started_at: std::time::Instant::now(),
        });
        self.pending_assistant
            .as_mut()
            .expect("pending assistant was just created")
    }
}
