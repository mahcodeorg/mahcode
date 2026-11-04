//! Session lifecycle integration for the project watchdog.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use mahcode_agent::{CancellationToken, WatchdogEvaluationRequest, WatchdogEvaluator, WatchdogMode, WatchdogSettings};
use mahcode_core::tool::ToolRegistry;
use mahcode_core::{Message, Role, SessionId, SystemEvent};
use tokio::time::MissedTickBehavior;

use crate::db::SessionStopSource;
use crate::dispatch::resolve_provider_for_model;
use crate::routes::AppState;
use crate::watchdog_context::transcript_snapshot;
use crate::watchdog_tools::{QueuedWatchdogAction, WatchdogAction, WatchdogActionQueue, watchdog_action_tools};

/// Claim stop-mode work before the caller releases the root turn lock.
pub(crate) fn claim_stop_handoff(
    db: &crate::Database,
    workspace_root: &Path,
    session_id: &SessionId,
) -> bool {
    if WatchdogSettings::load(workspace_root).ok().flatten().is_none()
        || db.has_stop_latch(session_id).unwrap_or(true)
    {
        return false;
    }
    db.reserve_watchdog_stop(session_id).unwrap_or(false)
}

/// Start the configured periodic watcher alongside the root turn, if enabled.
pub(crate) fn start_periodic(
    state: AppState,
    session_id: SessionId,
    workspace_root: PathBuf,
    model_id: String,
    settings: WatchdogSettings,
    runner_cancellation: CancellationToken,
    turn_finished: CancellationToken,
) {
    let Some(seconds) = settings.frequency else { return };
    tokio::spawn(async move {
        let mut interval = tokio::time::interval(Duration::from_secs(seconds));
        interval.set_missed_tick_behavior(MissedTickBehavior::Skip);
        interval.tick().await;
        loop {
            tokio::select! {
                _ = runner_cancellation.cancelled() => break,
                _ = turn_finished.cancelled() => break,
                _ = interval.tick() => {
                    if runner_cancellation.is_cancelled() || turn_finished.is_cancelled() { break; }
                    if let Err(error) = evaluate_once(
                        state.clone(), EvaluationJob {
                            session_id,
                            workspace_root: workspace_root.clone(),
                            model_id: model_id.clone(),
                            settings: settings.clone(),
                            mode: WatchdogMode::Watching,
                            runner_cancellation: Some(runner_cancellation.clone()),
                            turn_finished: Some(turn_finished.clone()),
                            processing_claimed: false,
                        },
                    ).await {
                        tracing::warn!(%session_id, %error, "watchdog watching evaluation failed");
                    }
                }
            }
        }
    });
}

/// Load Watchdog settings and start the periodic loop for a root turn.
pub(crate) fn start_for_turn(
    state: AppState,
    is_root: bool,
    session_id: SessionId,
    workspace_root: PathBuf,
    model_id: String,
    runner_cancellation: CancellationToken,
    turn_finished: CancellationToken,
) {
    if !is_root {
        return;
    }
    match WatchdogSettings::load(&workspace_root) {
        Ok(Some(settings)) if settings.frequency.is_some() => start_periodic(
            state,
            session_id,
            workspace_root,
            model_id,
            settings,
            runner_cancellation,
            turn_finished,
        ),
        Ok(_) => {}
        Err(error) => crate::dispatch::publish_error(
            &state.event_bus,
            session_id,
            error.to_string(),
        ),
    }
}

/// Reserve stop-mode processing while the completed root turn still owns its lock.
pub(crate) fn finish_root_turn(
    state: AppState,
    is_root: bool,
    session_id: SessionId,
    workspace_root: PathBuf,
    model_id: String,
) {
    if !is_root || !claim_stop_handoff(&state.db, &workspace_root, &session_id) {
        return;
    }
    let _ = state.event_bus.publish(watchdog_status_event(&state, session_id));
    tokio::spawn(async move {
        react_to_stop(state, session_id, &workspace_root, &model_id, true).await;
    });
}

/// Build the initial status event sent whenever a TUI subscribes to a session.
pub(crate) fn watchdog_status_event(state: &AppState, session_id: SessionId) -> SystemEvent {
    let settings = state.db.get_session(&session_id).ok().flatten()
        .and_then(|session| state.db.get_project_by_id(&session.project_id).ok().flatten())
        .and_then(|project| WatchdogSettings::load(Path::new(&project.path)).ok().flatten());
    SystemEvent::WatchdogStatus {
        session_id,
        enabled: settings.is_some(),
        frequency_seconds: settings.as_ref().and_then(|settings| settings.frequency),
        running: state.db.watchdog_processing(&session_id).unwrap_or(false),
    }
}

/// Run stop-mode evaluation after the caller has released the root turn lock.
pub(crate) async fn react_to_stop(
    state: AppState,
    session_id: SessionId,
    workspace_root: &Path,
    model_id: &str,
    reservation_claimed: bool,
) {
    if !reservation_claimed {
        return;
    }
    let mut reservation_guard = WatchdogStopReservationGuard {
        db: Arc::clone(&state.db),
        session_id,
        owns_reservation: true,
    };
    let lock = state.db.turn_lock(session_id);
    loop {
        let guard = lock.clone().lock_owned().await;
        if state.db.has_stop_latch(&session_id).unwrap_or(true) {
            return;
        }
        if !aggregate_tree_quiescent(&state.db, session_id).unwrap_or(false) {
            return;
        }
        let settings = match WatchdogSettings::load(workspace_root) {
            Ok(Some(settings)) => settings,
            Ok(None) => return,
            Err(error) => {
                tracing::warn!(%session_id, %error, "watchdog configuration is invalid");
                return;
            }
        };
        if state.db.has_stop_latch(&session_id).unwrap_or(true) {
            return;
        }
        match state.db.promote_watchdog_stop_reservation(&session_id) {
            Ok(true) => {
                reservation_guard.owns_reservation = false;
                let current_model_id = current_session_model_id(&state, session_id, model_id);
                if let Err(error) = evaluate_once(
                    state.clone(), EvaluationJob {
                        session_id,
                        workspace_root: workspace_root.to_path_buf(),
                        model_id: current_model_id,
                        settings,
                        mode: WatchdogMode::ReactingToStop,
                        runner_cancellation: None,
                        turn_finished: None,
                        processing_claimed: true,
                    },
                ).await {
                    tracing::warn!(%session_id, %error, "watchdog stop evaluation failed");
                }
                return;
            }
            Ok(false) if state.db.watchdog_stop_reserved(&session_id).unwrap_or(false) => {
                drop(guard);
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
            Ok(false) => return,
            Err(error) => {
                tracing::warn!(%session_id, %error, "failed to promote watchdog stop reservation");
                return;
            }
        }
    }
}

fn current_session_model_id(state: &AppState, session_id: SessionId, fallback: &str) -> String {
    state.db.get_session(&session_id).ok().flatten()
        .and_then(|session| session.selected_model)
        .unwrap_or_else(|| fallback.to_string())
}

fn aggregate_tree_quiescent(db: &crate::Database, session_id: SessionId) -> Result<bool, String> {
    let tree = db.list_session_tree(&session_id).map_err(|error| error.to_string())?;
    if tree.iter().any(|session| session.status == mahcode_core::SessionStatus::Running) {
        return Ok(false);
    }
    let ids = tree.iter().map(|item| item.id).collect::<Vec<_>>();
    Ok(!db.has_pending_reaction_for_tree(&ids).map_err(|error| error.to_string())?)
}

struct EvaluationJob {
    session_id: SessionId,
    workspace_root: PathBuf,
    model_id: String,
    settings: WatchdogSettings,
    mode: WatchdogMode,
    runner_cancellation: Option<CancellationToken>,
    turn_finished: Option<CancellationToken>,
    processing_claimed: bool,
}

async fn evaluate_once(state: AppState, job: EvaluationJob) -> Result<(), String> {
    let EvaluationJob {
        session_id,
        workspace_root,
        model_id,
        settings,
        mode,
        runner_cancellation,
        turn_finished,
        processing_claimed,
    } = job;
    if !processing_claimed
        && !state.db.begin_watchdog_processing(&session_id).map_err(|error| error.to_string())?
    {
        return Ok(());
    }
    let mut work_guard = WatchdogWorkGuard {
        db: Arc::clone(&state.db),
        session_id,
        keep_until_followup: false,
        event_bus: state.event_bus.clone(),
        session_root: workspace_root.clone(),
    };
    let _ = state.event_bus.publish(watchdog_status_event(&state, session_id));
    let watchdog_model_id = settings.model.as_deref()
        .map(|requested| crate::dispatch::resolve_configured_model(&state, Some(requested)))
        .transpose()
        .map_err(|error| error.to_string())?
        .unwrap_or_else(|| model_id.clone());
    let provider = resolve_provider_for_model(&state, &watchdog_model_id);
    let provider_model = watchdog_model_id.split_once('/')
        .map(|(_, model)| model)
        .ok_or_else(|| format!("watchdog model '{watchdog_model_id}' is invalid"))?;
    let user_epoch = u64::try_from(user_message_count(&state, session_id)?)
        .map_err(|_| "user message epoch exceeds supported range".to_string())?;
    let snapshot = transcript_snapshot(&state.db, session_id, settings.context_messages)
        .map_err(|error| error.to_string())?;
    let tree = state.db.list_session_tree(&session_id).map_err(|error| error.to_string())?;
    let active_children = tree.iter().skip(1).filter(|child| child.status == mahcode_core::SessionStatus::Running).count();
    let root_status = state.db.get_session(&session_id).map_err(|error| error.to_string())?
        .map(|session| format!("{:?}", session.status).to_lowercase()).unwrap_or_else(|| "unknown".into());
    let activity = format!("trigger mode={mode:?}; root_status={root_status}; active_subagents={active_children}; transcript_snapshot=database rows, completed content only; current streamed tokens may be absent");
    let action_queue: WatchdogActionQueue = Default::default();
    let mut tools = ToolRegistry::new();
    let question_pending = state.db.pending_question_call(&session_id).map_err(|error| error.to_string())?.is_some();
    if !question_pending {
        for tool in watchdog_action_tools(action_queue.clone(), user_epoch) { tools.register(tool); }
    }
    let evaluator = WatchdogEvaluator::new(provider, tools, &workspace_root);
    let eval_cancellation = CancellationToken::new();
    let temporary_registration = runner_cancellation.is_none();
    let _active_guard = if temporary_registration {
        state.active_cancellations.write().map_err(|_| "cancel map unavailable".to_string())?
            .insert(session_id, eval_cancellation.clone());
        Some(ActiveCancellationGuard { state: state.clone(), session_id, token: eval_cancellation.clone() })
    } else { None };
    let evaluation = evaluator.evaluate(WatchdogEvaluationRequest {
        session_id,
        model: provider_model,
        settings: &settings,
        mode,
        activity: &activity,
        transcript_snapshot: snapshot,
        cancel_token: eval_cancellation.clone(),
    });
    let result = if let (Some(runner_cancel), Some(finished)) = (runner_cancellation.as_ref(), turn_finished.as_ref()) {
        tokio::select! {
            _ = runner_cancel.cancelled() => { eval_cancellation.cancel(); Ok(()) }
            _ = finished.cancelled() => { eval_cancellation.cancel(); Ok(()) }
            result = evaluation => result.map(|_| ()).map_err(|error| error.to_string()),
        }
    } else if let Some(runner_cancel) = runner_cancellation.as_ref() {
        tokio::select! {
            _ = runner_cancel.cancelled() => { eval_cancellation.cancel(); Ok(()) }
            result = evaluation => result.map(|_| ()).map_err(|error| error.to_string()),
        }
    } else {
        evaluation.await.map(|_| ()).map_err(|error| error.to_string())
    };
    if eval_cancellation.is_cancelled() {
        return Ok(());
    }
    result?;
    if runner_cancellation.as_ref().is_some_and(CancellationToken::is_cancelled)
        || turn_finished.as_ref().is_some_and(CancellationToken::is_cancelled)
    { return Ok(()); }
    let actions = action_queue.lock().map_err(|_| "watchdog action queue unavailable".to_string())?.drain(..).collect::<Vec<_>>();
    for action in actions {
        if eval_cancellation.is_cancelled() { break; }
        work_guard.keep_until_followup |= apply_action(
            &state, action, &workspace_root, &model_id, &settings, user_epoch,
            runner_cancellation.is_some(),
        )?;
    }
    Ok(())
}

fn apply_action(
    state: &AppState,
    queued: QueuedWatchdogAction,
    workspace_root: &Path,
    model_id: &str,
    settings: &WatchdogSettings,
    epoch: u64,
    cancel_active_runner: bool,
) -> Result<bool, String> {
    if queued.epoch != epoch || u64::try_from(user_message_count(state, queued.session_id)?).ok() != Some(epoch) { return Ok(false); }
    let current = WatchdogSettings::load(workspace_root).map_err(|error| error.to_string())?;
    if current.as_ref() != Some(settings) { return Ok(false); }
    let latch = state.db.stop_latch_source(&queued.session_id).map_err(|error| error.to_string())?;
    if latch == Some(SessionStopSource::ManualUser) { return Ok(false); }
    match queued.action {
        WatchdogAction::SendMessage(content) => {
            if state.db.pending_question_call(&queued.session_id).map_err(|error| error.to_string())?.is_some() { return Ok(false); }
            if latch == Some(SessionStopSource::Watchdog) { state.db.clear_stop_latch(&queued.session_id).map_err(|error| error.to_string())?; }
            persist_watchdog_note(state, queued.session_id, "follow-up", &content)?;
            schedule_resume(state.clone(), queued.session_id, model_id.to_string());
            return Ok(true);
        }
        WatchdogAction::SteerMessage(content) => {
            if state.db.pending_question_call(&queued.session_id).map_err(|error| error.to_string())?.is_some() { return Ok(false); }
            persist_watchdog_note(state, queued.session_id, "steer", &content)?;
            if cancel_active_runner
                && let Some(token) = state.active_cancellations.read().map_err(|_| "cancel map unavailable".to_string())?.get(&queued.session_id).cloned()
            { token.cancel(); }
            schedule_resume(state.clone(), queued.session_id, model_id.to_string());
            return Ok(true);
        }
        WatchdogAction::StopSession => {
            state.db.set_stop_latch(&queued.session_id, SessionStopSource::Watchdog).map_err(|error| error.to_string())?;
            if cancel_active_runner
                && let Some(token) = state.active_cancellations.read().map_err(|_| "cancel map unavailable".to_string())?.get(&queued.session_id).cloned()
            { token.cancel(); }
        }
        WatchdogAction::Compact => {
            let state = state.clone();
            let session_id = queued.session_id;
            let epoch = queued.epoch;
            let model = settings.model.clone().or_else(|| Some(model_id.to_string()));
            let expected_settings = settings.clone();
            tokio::spawn(async move {
                crate::dispatch_compact::dispatch_watchdog_compact(
                    state.clone(), session_id, model, epoch, expected_settings,
                ).await;
                let _ = state.db.finish_watchdog_processing(&session_id);
                let _ = state.event_bus.publish(watchdog_status_event(&state, session_id));
            });
            return Ok(true);
        }
    }
    Ok(false)
}

fn user_message_count(state: &AppState, session_id: SessionId) -> Result<usize, String> {
    state.db.list_messages(&session_id).map(|messages| messages.iter().filter(|message| message.role == Role::User).count()).map_err(|error| error.to_string())
}

fn persist_watchdog_note(state: &AppState, session_id: SessionId, kind: &str, content: &str) -> Result<(), String> {
    let message = Message::system(session_id, format!("[Watchdog {kind}]\n{content}"));
    state.db.insert_message(&message).map_err(|error| error.to_string())?;
    let _ = state.event_bus.publish(SystemEvent::WatchdogMessage {
        session_id,
        message_id: message.id,
        kind: kind.to_string(),
        content: content.to_string(),
    });
    Ok(())
}

fn schedule_resume(state: AppState, session_id: SessionId, model: String) {
    tokio::spawn(async move {
        let lock = state.db.turn_lock(session_id);
        let _guard = lock.lock().await;
        if state.db.stop_latch_source(&session_id).ok().flatten() == Some(SessionStopSource::ManualUser) {
            let _ = state.db.finish_watchdog_processing(&session_id);
            let _ = state.event_bus.publish(watchdog_status_event(&state, session_id));
            return;
        }
        Box::pin(crate::dispatch::dispatch_turn_locked(state.clone(), session_id, Vec::new(), Some(model), None, None)).await;
        let _ = state.db.finish_watchdog_processing(&session_id);
        let _ = state.event_bus.publish(watchdog_status_event(&state, session_id));
    });
}

#[cfg(test)]
#[path = "watchdog_runtime_tests.rs"]
mod tests;

struct WatchdogWorkGuard {
    db: Arc<crate::Database>,
    session_id: SessionId,
    keep_until_followup: bool,
    event_bus: mahcode_core::EventBus,
    session_root: PathBuf,
}

struct WatchdogStopReservationGuard {
    db: Arc<crate::Database>,
    session_id: SessionId,
    owns_reservation: bool,
}

impl Drop for WatchdogStopReservationGuard {
    fn drop(&mut self) {
        if self.owns_reservation {
            let _ = self.db.clear_watchdog_stop_reservation(&self.session_id);
        }
    }
}

struct ActiveCancellationGuard {
    state: AppState,
    session_id: SessionId,
    token: CancellationToken,
}

impl Drop for ActiveCancellationGuard {
    fn drop(&mut self) {
        if let Ok(mut active) = self.state.active_cancellations.write()
            && active.get(&self.session_id).is_some_and(|current| std::sync::Arc::ptr_eq(&current.flag(), &self.token.flag()))
        {
            active.remove(&self.session_id);
        }
    }
}

impl Drop for WatchdogWorkGuard {
    fn drop(&mut self) {
        if !self.keep_until_followup {
            let _ = self.db.finish_watchdog_processing(&self.session_id);
            let settings = WatchdogSettings::load(&self.session_root).ok().flatten();
            let _ = self.event_bus.publish(SystemEvent::WatchdogStatus {
                session_id: self.session_id,
                enabled: settings.is_some(),
                frequency_seconds: settings.and_then(|settings| settings.frequency),
                running: false,
            });
        }
    }
}
