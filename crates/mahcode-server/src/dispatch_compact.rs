//! OpenCode-style context compaction turn dispatcher for `mahcode-server`.
//!
//! [`dispatch_compact`] handles [`ClientCommand::Compact`](crate::ws::ClientCommand::Compact)
//! (triggered by `/compact` in the TUI): it streams reasoning (`ThinkingDelta`)
//! and the synthesized Markdown summary (`TokenDelta`) live to the client,
//! persists the visual assistant message and a `<conversation-checkpoint>`
//! system anchor to SQLite (so future LLM turns start from the compacted
//! checkpoint while the user's visual scrollback history remains intact), and
//! emits start and completion events for the TUI.

use std::time::{Duration, Instant};

use futures_util::StreamExt;
use mahcode_agent::{
    compaction_config::CompactionSettings,
    compactor::{CompactionTrigger, ContextCompactor},
    runner::CancellationToken,
    system_prompts::DEFAULT_COMPACTION_PROMPT,
};
use mahcode_core::{Message, MessageId, SessionId, SessionStatus, SystemEvent, TokenUsage};
use mahcode_provider::{CompletionRequest, StreamChunk};

use crate::AppState;
use crate::dispatch::{
    load_or_create_session, load_session_history, publish_error, resolve_configured_model,
    resolve_provider_for_model,
};

const COMPACTION_STREAM_IDLE_TIMEOUT: Duration = Duration::from_secs(60);

async fn wait_for_project_update(updates: &mut Option<tokio::sync::watch::Receiver<u64>>) {
    match updates {
        Some(updates) => {
            let _ = updates.changed().await;
        }
        None => std::future::pending().await,
    }
}

async fn wait_for_watchdog_compact_change(
    state: &AppState,
    session_id: SessionId,
    validation: Option<&WatchdogCompactValidation>,
) {
    let Some(validation) = validation else {
        return std::future::pending().await;
    };
    loop {
        tokio::time::sleep(Duration::from_millis(250)).await;
        if !watchdog_compact_is_current(state, session_id, validation) {
            return;
        }
    }
}

/// Execute an OpenCode-style context compaction turn triggered by `/compact`.
///
/// Streams reasoning (`ThinkingDelta`) and the synthesized compaction summary
/// (`TokenDelta`) live to the TUI, persists the visual assistant summary and
/// a `<conversation-checkpoint>` system anchor to SQLite (so future LLM turns
/// start from the compacted checkpoint while the user's visual scrollback
/// history remains intact), and emits compaction start and completion events.
pub async fn dispatch_compact(state: AppState, session_id: SessionId, model: Option<String>) {
    // External engines own their context: mahcode's summariser would call a
    // non-HTTP `cli://` endpoint and fail. Claude Code compacts itself when
    // sent `/compact`; Antigravity and `codex exec` have no manual compaction.
    if let Ok(Some(record)) = state.db.get_session(&session_id) {
        let engine = crate::dispatch_external::detect_external_engine(
            model.as_deref(),
            &record.agent,
            record.selected_model.as_deref(),
        );
        match engine {
            Some(crate::dispatch_external::ExternalEngineKind::ClaudeCode) => {
                crate::dispatch::dispatch_turn(state, session_id, "/compact".to_string(), model).await;
                return;
            }
            Some(_) => {
                publish_error(
                    &state.event_bus,
                    session_id,
                    "This engine manages its own context; manual /compact is only supported for native and Claude Code sessions.".to_string(),
                );
                return;
            }
            None => {}
        }
    }
    let ticket = crate::turn_queue::QueuedTurn::enter(&state.db, session_id);
    let lock = state.db.turn_lock(session_id);
    let _guard = lock.lock().await;
    if !ticket.is_current() {
        tracing::info!(%session_id, "discarding queued compaction: session was stopped");
        return;
    }
    drop(ticket);
    dispatch_compact_locked(state, session_id, model, None, None).await;
}

/// Run a watchdog queued compaction only if its evaluation epoch is still current.
pub(crate) async fn dispatch_watchdog_compact(
    state: AppState,
    session_id: SessionId,
    model: Option<String>,
    epoch: u64,
    expected_settings: mahcode_agent::WatchdogSettings,
    expected_config_generation: u64,
    workspace_root: std::path::PathBuf,
) {
    let mut config_updates = crate::watchdog_runtime::subscribe_project_updates(&workspace_root);
    let validation = WatchdogCompactValidation {
        epoch,
        expected_settings,
        expected_config_generation,
    };
    let lock = state.db.turn_lock(session_id);
    let _guard = tokio::select! {
        _ = config_updates.changed() => return,
        _ = wait_for_watchdog_compact_change(&state, session_id, Some(&validation)) => return,
        guard = lock.lock() => guard,
    };
    if !watchdog_compact_is_current(&state, session_id, &validation) {
        return;
    }
    dispatch_compact_locked(
        state,
        session_id,
        model,
        Some(validation),
        Some(config_updates),
    )
    .await;
}

async fn dispatch_compact_locked(
    state: AppState,
    session_id: SessionId,
    model: Option<String>,
    watchdog_validation: Option<WatchdogCompactValidation>,
    mut config_updates: Option<tokio::sync::watch::Receiver<u64>>,
) {
    let session_record = match load_or_create_session(&state, session_id, "Compacted Session") {
        Ok((record, _)) => record,
        Err(error) => {
            publish_error(
                &state.event_bus,
                session_id,
                format!("failed to load session for compaction: {error}"),
            );
            return;
        }
    };

    let project = match state.db.get_project_by_id(&session_record.project_id) {
        Ok(Some(project)) => project,
        Ok(None) => {
            publish_error(&state.event_bus, session_id, "project not found".into());
            return;
        }
        Err(error) => {
            publish_error(
                &state.event_bus,
                session_id,
                format!("failed to load project: {error}"),
            );
            return;
        }
    };
    let workspace_root = std::path::PathBuf::from(project.path);
    let settings = match CompactionSettings::load(&workspace_root) {
        Ok(settings) => settings,
        Err(error) => {
            let session_model_id = session_record
                .selected_model
                .as_deref()
                .or(state.default_model.as_deref());
            let _ = state.event_bus.publish(
                crate::watchdog_runtime::invalid_compaction_settings_event(
                    &state,
                    session_id,
                    session_model_id,
                ),
            );
            publish_error(&state.event_bus, session_id, error.to_string());
            return;
        }
    };
    let session_model_id = session_record
        .selected_model
        .as_deref()
        .or(state.default_model.as_deref());
    let _ = state.event_bus.publish(
        crate::watchdog_runtime::compaction_settings_event_for_model(
            &state,
            session_id,
            session_model_id,
        ),
    );
    let selected_model_id =
        match resolve_configured_model(&state, settings.model.as_deref().or(model.as_deref())) {
            Ok(id) => id,
            Err(error) => {
                publish_error(&state.event_bus, session_id, error.to_string());
                return;
            }
        };

    let mut history = match load_session_history(&state.db, &session_id) {
        Ok(messages) => messages,
        Err(error) => {
            publish_error(
                &state.event_bus,
                session_id,
                format!("failed to read message history: {error}"),
            );
            return;
        }
    };
    // Use the same normalized, bounded tool-output history as automatic
    // compaction so large outputs cannot dominate or overflow synthesis.
    mahcode_agent::context::ContextAssembler::bound_tool_history(&mut history);

    let _ = state
        .db
        .update_session_status(&session_id, SessionStatus::Running);
    let _ = state.event_bus.publish(SystemEvent::SessionStatusChanged {
        session_id,
        status: SessionStatus::Running,
    });

    let turn_start = Instant::now();
    let message_id = MessageId::new();

    if history.is_empty() {
        let _ = state.event_bus.publish(SystemEvent::TokenDelta {
            session_id,
            message_id,
            delta: "No conversation history to compact yet.".to_string(),
        });
        let _ = state.event_bus.publish(SystemEvent::TurnCompleted {
            session_id,
            duration_ms: turn_start.elapsed().as_millis() as u64,
        });
        let _ = state
            .db
            .finish_session_run(&session_id, SessionStatus::Idle, "completed");
        let _ = state.event_bus.publish(SystemEvent::SessionStatusChanged {
            session_id,
            status: SessionStatus::Idle,
        });
        return;
    }

    let cancel_token = CancellationToken::new();
    {
        let mut map = state
            .active_cancellations
            .write()
            .expect("cancellation map lock poisoned");
        map.insert(session_id, cancel_token.clone());
    }

    let original_message_count = history.len();
    let tokens_before = ContextCompactor::estimate_tokens(&history);

    let provider = resolve_provider_for_model(&state, &selected_model_id);
    let normalized_model = selected_model_id
        .split_once('/')
        .expect("configured model IDs were validated")
        .1
        .to_string();

    let mut request_messages = Vec::with_capacity(history.len() + 2);
    let prompt = settings
        .prompt
        .as_deref()
        .unwrap_or(DEFAULT_COMPACTION_PROMPT);
    let trigger = if watchdog_validation.is_some() {
        CompactionTrigger::Automatic
    } else {
        CompactionTrigger::Manual
    };
    request_messages.push(Message::system(
        session_id,
        format!("{prompt}\n\nThis compaction was triggered {trigger}. Do not call tools; return only the checkpoint content."),
    ));
    request_messages.extend(history);
    request_messages.push(Message::user(
        session_id,
        "Summarize our conversation so far into the structured Markdown compaction checkpoint.",
    ));

    let mut request = CompletionRequest::new(normalized_model, request_messages);
    request.opencode_session_id = session_record.opencode_session_id;
    request.supports_images = state.model_supports_images(&selected_model_id);

    let _ = state
        .event_bus
        .publish(SystemEvent::CompactionStarted { session_id });

    let mut summary_buf = String::new();
    let mut thinking_buf = String::new();
    let mut stream_err: Option<String> = None;
    let mut cancelled = false;
    let config_change =
        wait_for_watchdog_compact_change(&state, session_id, watchdog_validation.as_ref());
    tokio::pin!(config_change);

    let stream_result = tokio::select! {
        result = tokio::time::timeout(COMPACTION_STREAM_IDLE_TIMEOUT, provider.stream(&request)) => {
            Some(match result {
                Ok(Ok(stream)) => Ok(stream),
                Ok(Err(error)) => Err(error.to_string()),
                Err(_) => Err(format!(
                    "compaction provider did not open a response stream within {} seconds",
                    COMPACTION_STREAM_IDLE_TIMEOUT.as_secs(),
                )),
            })
        },
        () = cancel_token.cancelled() => {
            cancelled = true;
            None
        },
        () = wait_for_project_update(&mut config_updates) => {
            cancelled = true;
            cancel_token.cancel();
            None
        },
        () = &mut config_change => {
            cancelled = true;
            cancel_token.cancel();
            None
        },
    };
    match stream_result {
        Some(Ok(mut stream)) => loop {
            let next = tokio::select! {
                item = tokio::time::timeout(COMPACTION_STREAM_IDLE_TIMEOUT, stream.next()) => {
                    match item {
                        Ok(item) => item,
                        Err(_) => {
                            stream_err = Some(format!(
                                "compaction provider stream sent no event for {} seconds",
                                COMPACTION_STREAM_IDLE_TIMEOUT.as_secs(),
                            ));
                            break;
                        }
                    }
                },
                () = cancel_token.cancelled() => {
                    cancelled = true;
                    break;
                },
                () = wait_for_project_update(&mut config_updates) => {
                    cancelled = true;
                    cancel_token.cancel();
                    break;
                },
                () = &mut config_change => {
                    cancelled = true;
                    cancel_token.cancel();
                    break;
                },
            };
            let Some(chunk) = next else { break };
            if cancel_token.is_cancelled() {
                cancelled = true;
                break;
            }
            match chunk {
                Ok(StreamChunk::Thinking(delta)) => {
                    if !delta.is_empty() {
                        thinking_buf.push_str(&delta);
                        let _ = state.event_bus.publish(SystemEvent::ThinkingDelta {
                            session_id,
                            message_id,
                            delta,
                        });
                    }
                }
                Ok(StreamChunk::Content(delta)) => {
                    if !delta.is_empty() {
                        summary_buf.push_str(&delta);
                        let _ = state.event_bus.publish(SystemEvent::TokenDelta {
                            session_id,
                            message_id,
                            delta,
                        });
                    }
                }
                Ok(StreamChunk::Done(_)) => break,
                Ok(_) => {}
                Err(err) => {
                    stream_err = Some(err.to_string());
                    break;
                }
            }
        },
        Some(Err(error)) => stream_err = Some(error),
        None => {}
    }

    {
        let mut map = state
            .active_cancellations
            .write()
            .expect("cancellation map lock poisoned");
        map.remove(&session_id);
    }

    if let Some(err) = stream_err {
        let _ = state
            .db
            .update_session_status(&session_id, SessionStatus::Faulted);
        let _ = state.event_bus.publish(SystemEvent::SessionStatusChanged {
            session_id,
            status: SessionStatus::Faulted,
        });
        publish_error(
            &state.event_bus,
            session_id,
            format!("compaction failed: {err}"),
        );
        return;
    }

    if watchdog_validation
        .as_ref()
        .is_some_and(|validation| !watchdog_compact_is_current(&state, session_id, validation))
    {
        cancelled = true;
    }
    let mut continue_after_compaction = false;
    if !cancelled && !summary_buf.trim().is_empty() {
        let clean_summary = summary_buf
            .trim()
            .strip_prefix("<conversation-checkpoint>")
            .unwrap_or(summary_buf.trim())
            .strip_suffix("</conversation-checkpoint>")
            .unwrap_or(summary_buf.trim())
            .trim()
            .to_string();

        let checkpoint =
            format!("<conversation-checkpoint>\n{clean_summary}\n</conversation-checkpoint>");
        let checkpoint_sys_msg = Message::system(session_id, checkpoint.clone());
        let tokens_after = ContextCompactor::estimate_tokens(&[checkpoint_sys_msg]);

        // 1. Persist the visual Assistant compaction message (with thinking trace)
        //    so reloading the session later keeps the summary visible in the transcript.
        let mut visual_msg = Message::assistant(session_id, clean_summary.clone());
        visual_msg.id = message_id;
        if !thinking_buf.trim().is_empty() {
            visual_msg.thinking = Some(thinking_buf);
        }
        // 2. Persist the System `<conversation-checkpoint>` anchor immediately after
        //    so `load_session_history` starts from this checkpoint on subsequent turns
        //    and `populate_transcript_from_messages` resets `session_token_usage`.
        let mut sys_msg = Message::system(session_id, checkpoint);
        sys_msg.token_usage = Some(TokenUsage {
            input_tokens: tokens_after as u64,
            output_tokens: 0,
            reasoning_tokens: 0,
            cache_read_tokens: 0,
            cache_write_tokens: 0,
            cost_nanos: 0,
            list_cost_nanos: 0,
        });
        let continuation = watchdog_validation.as_ref().map(|_| {
            Message::system(
                session_id,
                "Automatic context compaction occurred. Rehydrate relevant details from the checkpoint and recent messages, then continue the active task from its current state. This is an additive runtime instruction; preserve your existing profile and system instructions.",
            )
        });
        if let Err(error) = state.db.insert_message_once(&visual_msg) {
            mark_compaction_faulted(&state, session_id);
            publish_error(
                &state.event_bus,
                session_id,
                format!("failed to persist compacted summary: {error}"),
            );
            return;
        }
        let mut checkpoint_messages = vec![sys_msg];
        if let Some(continuation) = continuation {
            checkpoint_messages.push(continuation);
        }
        if let Err(error) = state.db.insert_checkpoint_messages(&checkpoint_messages) {
            mark_compaction_faulted(&state, session_id);
            publish_error(
                &state.event_bus,
                session_id,
                format!("failed to persist compacted checkpoint: {error}"),
            );
            return;
        }

        let _ = state.event_bus.publish(SystemEvent::CompactionCompleted {
            session_id,
            original_message_count,
            compacted_message_count: 1,
            tokens_before,
            tokens_after,
            summary: Some(clean_summary),
        });
        continue_after_compaction = watchdog_validation.is_some();
    }

    if continue_after_compaction {
        if watchdog_validation
            .as_ref()
            .is_some_and(|validation| !watchdog_compact_is_current(&state, session_id, validation))
        {
            let _ = state
                .db
                .finish_session_run(&session_id, SessionStatus::Idle, "cancelled");
            let _ = state.event_bus.publish(SystemEvent::TurnCompleted {
                session_id,
                duration_ms: turn_start.elapsed().as_millis() as u64,
            });
            let _ = state.event_bus.publish(SystemEvent::SessionStatusChanged {
                session_id,
                status: SessionStatus::Idle,
            });
            return;
        }
        crate::dispatch::dispatch_turn_locked(
            state.clone(),
            session_id,
            Vec::new(),
            model,
            None,
            None,
        )
        .await;
        return;
    }

    let _ = state.event_bus.publish(SystemEvent::TurnCompleted {
        session_id,
        duration_ms: turn_start.elapsed().as_millis() as u64,
    });
    let _ = state.db.finish_session_run(
        &session_id,
        SessionStatus::Idle,
        if cancelled { "cancelled" } else { "completed" },
    );
    let _ = state.event_bus.publish(SystemEvent::SessionStatusChanged {
        session_id,
        status: SessionStatus::Idle,
    });
}

struct WatchdogCompactValidation {
    epoch: u64,
    expected_settings: mahcode_agent::WatchdogSettings,
    expected_config_generation: u64,
}

fn watchdog_compact_is_current(
    state: &AppState,
    session_id: SessionId,
    validation: &WatchdogCompactValidation,
) -> bool {
    use mahcode_core::Role;

    if state.db.stop_latch_source(&session_id).ok().flatten()
        == Some(crate::db::SessionStopSource::ManualUser)
    {
        return false;
    }
    let Ok(Some(session)) = state.db.get_session(&session_id) else {
        return false;
    };
    let Ok(Some(project)) = state.db.get_project_by_id(&session.project_id) else {
        return false;
    };
    let root = std::path::PathBuf::from(project.path);
    if mahcode_agent::WatchdogSettings::load(&root)
        .ok()
        .flatten()
        .as_ref()
        != Some(&validation.expected_settings)
        || crate::watchdog_runtime::project_config_generation(&root)
            != validation.expected_config_generation
    {
        return false;
    }
    let Ok(messages) = state.db.list_messages(&session_id) else {
        return false;
    };
    u64::try_from(
        messages
            .iter()
            .filter(|message| message.role == Role::User)
            .count(),
    )
    .ok()
        == Some(validation.epoch)
}

fn mark_compaction_faulted(state: &AppState, session_id: SessionId) {
    let _ = state
        .db
        .finish_session_run(&session_id, SessionStatus::Faulted, "failed");
    let _ = state.event_bus.publish(SystemEvent::SessionStatusChanged {
        session_id,
        status: SessionStatus::Faulted,
    });
}

#[cfg(test)]
#[path = "dispatch_compact_tests.rs"]
mod tests;
