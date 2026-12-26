//! Context compaction turn dispatcher for `mahcode-server`.
//!
//! [`dispatch_compact`] handles [`ClientCommand::Compact`](crate::ws::ClientCommand::Compact)
//! (triggered by `/compact` in the TUI, web, or mobile clients) across ALL
//! sessions and engines (native, Claude Code, Codex, Antigravity) by delegating
//! to mahcode's generic split-tail compactor in [`crate::bot_compactor`].

use std::time::{Duration, Instant};

use mahcode_core::{SessionId, SessionStatus, SystemEvent};

use crate::{AppState, ServerError};
use crate::dispatch::publish_error;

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

/// Execute a context compaction turn triggered by `/compact` on any session
/// (regular or bot, native or external engine).
///
/// Always runs through mahcode's generic split-tail compactor instead of
/// forwarding engine-specific `/compact` commands. For external engines
/// (`claude-code`, `codex`, `antigravity`), the compactor writes a
/// non-destructive checkpoint divider, sets `pending_external_seed = true`, and
/// clears `session_engine_bindings` so the next turn re-seeds cleanly with
/// `<compacted-history>` + `<recent-transcript>`.
pub async fn dispatch_compact(state: AppState, session_id: SessionId, model: Option<String>) {
    let ticket = crate::turn_queue::QueuedTurn::enter(&state.db, session_id);
    let lock = state.db.turn_lock(session_id);
    let _guard = lock.lock().await;
    if !ticket.is_current() {
        tracing::info!(%session_id, "discarding queued compaction: session was stopped");
        return;
    }
    drop(ticket);
    dispatch_compact_locked(state, session_id, model, None).await;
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
    // Nobody asked for this one: without a model it may use, it just waits.
    let bot = state.db.get_bot_by_session_id(&session_id).ok().flatten();
    if matches!(
        crate::bot_compactor::resolve_compactor_model(
            &state,
            bot.as_ref().and_then(|bot| bot.compactor_model.as_deref()),
            model.as_deref(),
            Some(session_id),
        ),
        Err(crate::ServerError::UtilityModelNeeded(_))
    ) {
        return;
    }
    let lock = state.db.turn_lock(session_id);
    let _guard = tokio::select! {
        _ = config_updates.changed() => return,
        _ = wait_for_watchdog_compact_change(&state, session_id, Some(&validation)) => return,
        guard = lock.lock() => guard,
    };
    if !watchdog_compact_is_current(&state, session_id, &validation) {
        return;
    }
    dispatch_compact_locked(state, session_id, model, Some(validation)).await;
}

async fn dispatch_compact_locked(
    state: AppState,
    session_id: SessionId,
    model: Option<String>,
    watchdog_validation: Option<WatchdogCompactValidation>,
) {
    let turn_start = Instant::now();
    let result = if watchdog_validation.is_some() {
        let cancel_watch =
            wait_for_watchdog_compact_change(&state, session_id, watchdog_validation.as_ref());
        tokio::select! {
            res = crate::bot_compactor::compact_session_locked(&state, session_id, model.as_deref()) => res,
            () = cancel_watch => {
                let _ = state
                    .db
                    .finish_session_run_preserving_read(&session_id, SessionStatus::Idle, "cancelled");
                let _ = state.event_bus.publish(SystemEvent::TurnCompleted {
                    session_id,
                    duration_ms: turn_start.elapsed().as_millis() as u64,
                });
                let _ = state.event_bus.publish(SystemEvent::SessionStatusChanged {
                    session_id,
                    status: SessionStatus::Idle,
                });
                crate::bot_compactor::publish_session_read_changed(&state, session_id);
                return;
            }
        }
    } else {
        crate::bot_compactor::compact_session_locked(&state, session_id, model.as_deref()).await
    };

    match result {
        Ok(outcome) if outcome.noop => {
            let _ = state.event_bus.publish(SystemEvent::CompactionCompleted {
                session_id,
                original_message_count: outcome.kept_tail_messages,
                compacted_message_count: 0,
                tokens_before: 0,
                tokens_after: 0,
                summary: None,
            });
            let _ = state.event_bus.publish(SystemEvent::TurnCompleted {
                session_id,
                duration_ms: turn_start.elapsed().as_millis() as u64,
            });
            let _ = state
                .db
                .finish_session_run_preserving_read(&session_id, SessionStatus::Idle, "completed");
            let _ = state.event_bus.publish(SystemEvent::SessionStatusChanged {
                session_id,
                status: SessionStatus::Idle,
            });
            crate::bot_compactor::publish_session_read_changed(&state, session_id);
        }
        Ok(_outcome) => {
            if watchdog_validation.is_some() {
                if watchdog_validation.as_ref().is_some_and(|validation| {
                    !watchdog_compact_is_current(&state, session_id, validation)
                }) {
                    let _ = state
                        .db
                        .finish_session_run_preserving_read(&session_id, SessionStatus::Idle, "cancelled");
                    let _ = state.event_bus.publish(SystemEvent::TurnCompleted {
                        session_id,
                        duration_ms: turn_start.elapsed().as_millis() as u64,
                    });
                    let _ = state.event_bus.publish(SystemEvent::SessionStatusChanged {
                        session_id,
                        status: SessionStatus::Idle,
                    });
                    crate::bot_compactor::publish_session_read_changed(&state, session_id);
                    return;
                }
                let continuation = mahcode_core::Message::system(
                    session_id,
                    "Automatic context compaction occurred. Rehydrate relevant details from the checkpoint and recent messages, then continue the active task from its current state. This is an additive runtime instruction; preserve your existing profile and system instructions.",
                );
                let _ = state.db.insert_message(&continuation);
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
        }
        // The compaction itself reports a failed or stopped summary.
        Err(ServerError::UtilityModel(_)) => {}
        Err(error) => {
            // Pre-guard errors (e.g. invalid model or busy session) need an event.
            publish_error(&state.event_bus, session_id, error.to_string());
        }
    }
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
    let root = crate::routes_git::resolve_session_workspace(&project, &session);
    if !state.db.session_watchdog_enabled(&session_id).unwrap_or(false)
        || mahcode_agent::WatchdogSettings::load(&root)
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

#[cfg(test)]
#[path = "dispatch_compact_tests.rs"]
mod tests;
