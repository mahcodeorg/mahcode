//! Session lifecycle integration for the project watchdog.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use mahcode_agent::{CancellationToken, CompactionSettings, WatchdogEvaluationRequest, WatchdogEvaluator, WatchdogMode, WatchdogSettings};
use mahcode_core::tool::ToolRegistry;
use mahcode_core::{Message, Role, SessionId, SystemEvent};
use tokio::sync::watch;

use crate::db::SessionStopSource;
use crate::dispatch::resolve_provider_for_model;
use crate::routes::AppState;
use crate::watchdog_context::transcript_snapshot;
use crate::watchdog_tools::{QueuedWatchdogAction, WatchdogAction, WatchdogActionQueue, watchdog_action_tools};

type WatchdogUpdates = watch::Receiver<u64>;

#[derive(Clone)]
pub(crate) struct WatchdogTurnUpdates {
    pub owner: u64,
    pub receiver: WatchdogUpdates,
}

struct ActiveWatchdogTurn {
    owner: u64,
    workspace_root: PathBuf,
    sender: watch::Sender<u64>,
}

struct ProjectConfigUpdates {
    generation: AtomicU64,
    sender: watch::Sender<u64>,
}

fn project_generation_registry() -> &'static Mutex<std::collections::HashMap<PathBuf, Arc<ProjectConfigUpdates>>> {
    static GENERATIONS: OnceLock<Mutex<std::collections::HashMap<PathBuf, Arc<ProjectConfigUpdates>>>> = OnceLock::new();
    GENERATIONS.get_or_init(|| Mutex::new(std::collections::HashMap::new()))
}

fn project_updates(workspace_root: &Path) -> Arc<ProjectConfigUpdates> {
    let mut generations = project_generation_registry().lock()
        .expect("watchdog project generation lock poisoned");
    Arc::clone(generations.entry(workspace_root.to_path_buf())
        .or_insert_with(|| {
            let (sender, _) = watch::channel(0);
            Arc::new(ProjectConfigUpdates { generation: AtomicU64::new(0), sender })
        }))
}

fn watchdog_update_registry() -> &'static Mutex<std::collections::HashMap<SessionId, ActiveWatchdogTurn>> {
    static REGISTRY: OnceLock<Mutex<std::collections::HashMap<SessionId, ActiveWatchdogTurn>>> = OnceLock::new();
    REGISTRY.get_or_init(|| Mutex::new(std::collections::HashMap::new()))
}

/// Register a root-turn config channel before its runner starts.
pub(crate) fn register_turn_updates(session_id: SessionId, workspace_root: &Path) -> WatchdogTurnUpdates {
    static NEXT_OWNER: AtomicU64 = AtomicU64::new(1);
    let owner = NEXT_OWNER.fetch_add(1, Ordering::Relaxed);
    let workspace_root = workspace_root.to_path_buf();
    let generation = project_updates(&workspace_root).generation.load(Ordering::Acquire);
    let (sender, receiver) = watch::channel(generation);
    watchdog_update_registry().lock().expect("watchdog update registry lock poisoned")
        .insert(session_id, ActiveWatchdogTurn {
            owner,
            workspace_root,
            sender,
        });
    WatchdogTurnUpdates { owner, receiver }
}

/// Notify any active turn or stop evaluation that the project config changed.
pub(crate) fn notify_config_changed(workspace_root: &Path) -> u64 {
    let updates = project_updates(workspace_root);
    let generation = updates.generation.fetch_add(1, Ordering::AcqRel).wrapping_add(1);
    updates.sender.send_replace(generation);
    if let Ok(registry) = watchdog_update_registry().lock() {
        for active in registry.values().filter(|active| active.workspace_root == workspace_root) {
            active.sender.send_replace(generation);
        }
    }
    generation
}

fn subscribe_turn_updates(session_id: SessionId, owner: u64) -> Option<WatchdogUpdates> {
    watchdog_update_registry().lock().ok()?.get(&session_id)
        .filter(|active| active.owner == owner)
        .map(|active| active.sender.subscribe())
}

fn unregister_turn_updates(session_id: SessionId, owner: u64) {
    if let Ok(mut registry) = watchdog_update_registry().lock() {
        if registry.get(&session_id).is_some_and(|active| active.owner == owner) {
            registry.remove(&session_id);
        }
    }
}

pub(crate) fn project_config_generation(workspace_root: &Path) -> u64 {
    project_updates(workspace_root).generation.load(Ordering::Acquire)
}

pub(crate) fn subscribe_project_updates(workspace_root: &Path) -> watch::Receiver<u64> {
    project_updates(workspace_root).sender.subscribe()
}

/// Whether the watchdog is effectively active for one session.
///
/// The project file must exist, parse, and enable the watchdog, *and* the
/// session must have opted in. A missing row in `session_watchdog` means the
/// session never opted in, so freshly created and pre-existing sessions stay
/// off until `/watchdog on` targets them explicitly.
fn session_watchdog_active(
    db: &crate::Database,
    session_id: &SessionId,
    settings: Option<&WatchdogSettings>,
) -> bool {
    settings.is_some_and(|settings| settings.enabled)
        && db.session_watchdog_enabled(session_id).unwrap_or(false)
}

/// Whether the project watchdog is available to this session (project file
/// valid and enabled), independent of the per-session opt-in.
fn project_watchdog_available(settings: Option<&WatchdogSettings>) -> bool {
    settings.is_some_and(|settings| settings.enabled)
}

/// Claim stop-mode work before the caller releases the root turn lock.
pub(crate) fn claim_stop_handoff(
    db: &crate::Database,
    workspace_root: &Path,
    session_id: &SessionId,
) -> bool {
    let settings = WatchdogSettings::load(workspace_root).ok().flatten();
    if !session_watchdog_active(db, session_id, settings.as_ref())
        || db.has_stop_latch(session_id).unwrap_or(true)
    {
        return false;
    }
    db.reserve_watchdog_stop(session_id).unwrap_or(false)
}

/// Load Watchdog settings and start a reconfigurable periodic loop for a root turn.
pub(crate) struct RootTurnWatchdog {
    pub state: AppState,
    pub session_id: SessionId,
    pub workspace_root: PathBuf,
    pub model_id: String,
    pub runner_cancellation: CancellationToken,
    pub turn_finished: CancellationToken,
    pub updates: Option<WatchdogTurnUpdates>,
}

pub(crate) fn start_for_turn(is_root: bool, turn: RootTurnWatchdog) {
    if !is_root {
        return;
    }
    let RootTurnWatchdog {
        state,
        session_id,
        workspace_root,
        model_id,
        runner_cancellation,
        turn_finished,
        updates,
    } = turn;
    let Some(mut updates) = updates.map(|updates| updates.receiver) else {
        return;
    };
    tokio::spawn(async move {
        loop {
            let settings = match WatchdogSettings::load(&workspace_root) {
                Ok(settings) => settings,
                Err(error) => {
                    tracing::warn!(%session_id, %error, "watchdog config is invalid");
                    None
                }
            };
            let active = session_watchdog_active(&state.db, &session_id, settings.as_ref());
            let next_tick = periodic_deadline(settings.as_ref()).filter(|_| active);
            if let Some(deadline) = next_tick {
                let expected_settings = settings.clone();
                tokio::select! {
                    _ = runner_cancellation.cancelled() => break,
                    _ = turn_finished.cancelled() => break,
                    changed = updates.changed() => {
                        if changed.is_err() { break; }
                        continue;
                    }
                    _ = wait_for_loaded_settings_change(&workspace_root, &expected_settings) => continue,
                    _ = tokio::time::sleep_until(deadline) => {
                        let due = settings.filter(|settings| settings.enabled && settings.frequency.is_some());
                        if let Some(settings) = due
                            && session_watchdog_active(&state.db, &session_id, Some(&settings))
                        {
                            if let Err(error) = evaluate_once(
                                state.clone(), EvaluationJob {
                                    session_id,
                                    workspace_root: workspace_root.clone(),
                                    model_id: model_id.clone(),
                                    settings,
                                    mode: WatchdogMode::Watching,
                                    runner_cancellation: Some(runner_cancellation.clone()),
                                    turn_finished: Some(turn_finished.clone()),
                                    config_updates: Some(updates.clone()),
                                    processing_claimed: false,
                                },
                            ).await {
                                tracing::warn!(%session_id, %error, "watchdog watching evaluation failed");
                            }
                        }
                    }
                }
            } else {
                let expected_settings = settings.clone();
                tokio::select! {
                    _ = runner_cancellation.cancelled() => break,
                    _ = turn_finished.cancelled() => break,
                    changed = updates.changed() => {
                        if changed.is_err() { break; }
                    }
                    _ = wait_for_loaded_settings_change(&workspace_root, &expected_settings) => {}
                }
            }
        }
    });
}

fn periodic_deadline(settings: Option<&WatchdogSettings>) -> Option<tokio::time::Instant> {
    settings.filter(|settings| settings.enabled).and_then(|settings| settings.frequency)
        .map(|seconds| tokio::time::Instant::now() + Duration::from_secs(seconds))
}

async fn wait_for_loaded_settings_change(
    workspace_root: &Path,
    expected: &Option<WatchdogSettings>,
) {
    loop {
        tokio::time::sleep(Duration::from_millis(250)).await;
        if WatchdogSettings::load(workspace_root).ok().flatten().as_ref() != expected.as_ref() {
            return;
        }
    }
}

/// Reserve stop-mode processing while the completed root turn still owns its lock.
pub(crate) fn finish_root_turn(
    state: AppState,
    is_root: bool,
    session_id: SessionId,
    workspace_root: PathBuf,
    model_id: String,
    owner: Option<u64>,
) {
    if !is_root {
        return;
    }
    let Some(owner) = owner else { return; };
    let Some(updates) = subscribe_turn_updates(session_id, owner) else {
        unregister_turn_updates(session_id, owner);
        return;
    };
    let settings = WatchdogSettings::load(&workspace_root).ok().flatten();
    if !session_watchdog_active(&state.db, &session_id, settings.as_ref())
        || state.db.has_stop_latch(&session_id).unwrap_or(true)
    {
        let had_reservation = state.db.watchdog_stop_reserved(&session_id).unwrap_or(false);
        let _ = state.db.clear_watchdog_stop_reservation(&session_id);
        unregister_turn_updates(session_id, owner);
        if had_reservation {
            let _ = state.event_bus.publish(watchdog_status_event(&state, session_id));
        }
        return;
    }
    if claim_stop_handoff(&state.db, &workspace_root, &session_id) {
        start_stop_reaction(state, session_id, workspace_root, model_id, owner, updates);
    } else if state.db.watchdog_stop_reserved(&session_id).unwrap_or(false) {
        // Adopt the existing reservation. Its previous owner will relinquish
        // it when the replaced channel closes; retaining the row keeps `/wait`
        // running until this turn's reaction is promoted.
        start_stop_reaction(state, session_id, workspace_root, model_id, owner, updates);
    } else {
        unregister_turn_updates(session_id, owner);
    }
}

fn start_stop_reaction(
    state: AppState,
    session_id: SessionId,
    workspace_root: PathBuf,
    model_id: String,
    owner: u64,
    updates: WatchdogUpdates,
) {
    let _ = state.event_bus.publish(watchdog_status_event(&state, session_id));
    tokio::spawn(async move {
        react_to_stop_with_updates(
            state, session_id, &workspace_root, &model_id, true, updates,
        ).await;
        unregister_turn_updates(session_id, owner);
    });
}

/// Build the initial status event sent whenever a TUI subscribes to a session.
pub(crate) fn watchdog_status_event(state: &AppState, session_id: SessionId) -> SystemEvent {
    let settings = state.db.get_session(&session_id).ok().flatten()
        .and_then(|session| state.db.get_project_by_id(&session.project_id).ok().flatten())
        .and_then(|project| WatchdogSettings::load(Path::new(&project.path)).ok().flatten());
    // `available` reports whether the project file enables the watchdog at all,
    // while `enabled` reports whether it is active for *this* session. A session
    // with an enabled project file but no opt-in shows available/off.
    let available = project_watchdog_available(settings.as_ref());
    SystemEvent::WatchdogStatus {
        session_id,
        enabled: session_watchdog_active(&state.db, &session_id, settings.as_ref()),
        available,
        frequency_seconds: settings.as_ref().and_then(|settings| {
            available.then_some(settings.frequency).flatten()
        }),
        running: state.db.watchdog_processing(&session_id).unwrap_or(false),
    }
}

/// Build the project settings snapshot for a subscribed session.
pub(crate) fn compaction_settings_event(state: &AppState, session_id: SessionId) -> SystemEvent {
    let model_id = state.db.get_session(&session_id).ok().flatten()
        .and_then(|session| session.selected_model)
        .or_else(|| state.default_model.clone());
    compaction_settings_event_for_model(state, session_id, model_id.as_deref())
}

/// Build a snapshot using an explicit session model selected for a new turn.
pub(crate) fn compaction_settings_event_for_model(
    state: &AppState,
    session_id: SessionId,
    model_id: Option<&str>,
) -> SystemEvent {
    let model_context_window = model_id
        .and_then(|model| state.model_context_window(model))
        .and_then(|window| u64::try_from(window).ok());
    let settings = state.db.get_session(&session_id).ok().flatten()
        .and_then(|session| state.db.get_project_by_id(&session.project_id).ok().flatten())
        .map(|project| CompactionSettings::load(Path::new(&project.path)).map_err(|_| ()));
    compaction_settings_event_for_loaded_settings(session_id, model_context_window, settings)
}

/// Build a snapshot from the exact config read performed by compaction dispatch.
pub(crate) fn compaction_settings_event_for_loaded_settings(
    session_id: SessionId,
    model_context_window: Option<u64>,
    settings: Option<Result<CompactionSettings, ()>>,
) -> SystemEvent {
    match settings {
        Some(Ok(settings)) => SystemEvent::ProjectCompactionSettings {
            session_id,
            model: settings.model,
            context_limit: settings.context_limit.and_then(|limit| u64::try_from(limit).ok()),
            session_model_context_window: model_context_window,
            custom_prompt: settings.prompt.is_some(),
            settings_valid: true,
        },
        _ => SystemEvent::ProjectCompactionSettings {
            session_id,
            model: None,
            context_limit: None,
            session_model_context_window: model_context_window,
            custom_prompt: false,
            settings_valid: false,
        },
    }
}

pub(crate) fn invalid_compaction_settings_event(
    state: &AppState,
    session_id: SessionId,
    model_id: Option<&str>,
) -> SystemEvent {
    let model_context_window = model_id
        .and_then(|model| state.model_context_window(model))
        .and_then(|window| u64::try_from(window).ok());
    compaction_settings_event_for_loaded_settings(session_id, model_context_window, None)
}

/// Run stop-mode evaluation after the caller has released the root turn lock.
#[cfg(test)]
pub(crate) async fn react_to_stop(
    state: AppState,
    session_id: SessionId,
    workspace_root: &Path,
    model_id: &str,
    reservation_claimed: bool,
) {
    let updates = watch::channel(0).1;
    react_to_stop_with_updates(
        state, session_id, workspace_root, model_id, reservation_claimed, updates,
    ).await;
}

async fn react_to_stop_with_updates(
    state: AppState,
    session_id: SessionId,
    workspace_root: &Path,
    model_id: &str,
    reservation_claimed: bool,
    mut updates: WatchdogUpdates,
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
        let observed_settings = match WatchdogSettings::load(workspace_root) {
            Ok(Some(settings)) if session_watchdog_active(&state.db, &session_id, Some(&settings)) => settings,
            _ => return,
        };
        let guard = tokio::select! {
            changed = updates.changed() => {
                if changed.is_err() {
                    reservation_guard.owns_reservation = false;
                    return;
                }
                if !session_watchdog_active(&state.db, &session_id, WatchdogSettings::load(workspace_root).ok().flatten().as_ref()) {
                    return;
                }
                continue;
            }
            _ = wait_for_file_settings_change(workspace_root, &observed_settings) => {
                if !session_watchdog_active(&state.db, &session_id, WatchdogSettings::load(workspace_root).ok().flatten().as_ref()) {
                    return;
                }
                continue;
            }
            guard = lock.clone().lock_owned() => guard,
        };
        if updates.has_changed().is_err() {
            reservation_guard.owns_reservation = false;
            return;
        }
        if state.db.has_stop_latch(&session_id).unwrap_or(true) {
            return;
        }
        if !aggregate_tree_quiescent(&state.db, session_id).unwrap_or(false) {
            return;
        }
        let settings = match WatchdogSettings::load(workspace_root) {
            Ok(Some(settings)) if session_watchdog_active(&state.db, &session_id, Some(&settings)) => settings,
            Ok(Some(_)) => return,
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
                        config_updates: Some(updates.clone()),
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
    config_updates: Option<WatchdogUpdates>,
    processing_claimed: bool,
}

async fn wait_for_config_update(updates: &mut Option<WatchdogUpdates>) {
    match updates {
        Some(updates) => { let _ = updates.changed().await; }
        None => std::future::pending().await,
    }
}

async fn wait_for_settings_change(
    workspace_root: &Path,
    expected: &WatchdogSettings,
    updates: &mut Option<WatchdogUpdates>,
) {
    tokio::select! {
        _ = wait_for_config_update(updates) => {},
        _ = wait_for_file_settings_change(workspace_root, expected) => {},
    }
}

async fn wait_for_file_settings_change(workspace_root: &Path, expected: &WatchdogSettings) {
    loop {
        tokio::time::sleep(Duration::from_millis(250)).await;
        if WatchdogSettings::load(workspace_root).ok().flatten().as_ref() != Some(expected) {
            return;
        }
    }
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
        mut config_updates,
        processing_claimed,
    } = job;
    let expected_config_generation = project_config_generation(&workspace_root);
    let settings_are_current = || {
        settings.enabled
            && session_watchdog_active(&state.db, &session_id, Some(&settings))
            && WatchdogSettings::load(&workspace_root).ok().flatten().as_ref() == Some(&settings)
    };
    if !processing_claimed && !settings_are_current() {
        return Ok(());
    }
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
    if !settings_are_current() {
        return Ok(());
    }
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
    let bus = state.event_bus.clone();
    let on_thinking = Arc::new(move |delta: &str| {
        let _ = bus.publish(SystemEvent::WatchdogThinkingDelta {
            session_id,
            delta: delta.to_string(),
        });
    });
    let evaluation = evaluator.evaluate(WatchdogEvaluationRequest {
        session_id,
        model: provider_model,
        settings: &settings,
        mode,
        activity: &activity,
        transcript_snapshot: snapshot,
        cancel_token: eval_cancellation.clone(),
        on_thinking: Some(on_thinking),
    });
    let result = if let (Some(runner_cancel), Some(finished)) = (runner_cancellation.as_ref(), turn_finished.as_ref()) {
        tokio::select! {
            _ = runner_cancel.cancelled() => { eval_cancellation.cancel(); Ok(()) }
            _ = finished.cancelled() => { eval_cancellation.cancel(); Ok(()) }
            _ = wait_for_settings_change(&workspace_root, &settings, &mut config_updates) => { eval_cancellation.cancel(); Ok(()) }
            result = evaluation => result.map(|_| ()).map_err(|error| error.to_string()),
        }
    } else if let Some(runner_cancel) = runner_cancellation.as_ref() {
        tokio::select! {
            _ = runner_cancel.cancelled() => { eval_cancellation.cancel(); Ok(()) }
            _ = wait_for_settings_change(&workspace_root, &settings, &mut config_updates) => { eval_cancellation.cancel(); Ok(()) }
            result = evaluation => result.map(|_| ()).map_err(|error| error.to_string()),
        }
    } else {
        tokio::select! {
            _ = wait_for_settings_change(&workspace_root, &settings, &mut config_updates) => { eval_cancellation.cancel(); Ok(()) }
            result = evaluation => result.map(|_| ()).map_err(|error| error.to_string()),
        }
    };
    if eval_cancellation.is_cancelled() {
        return Ok(());
    }
    result?;
    if runner_cancellation.as_ref().is_some_and(CancellationToken::is_cancelled)
        || turn_finished.as_ref().is_some_and(CancellationToken::is_cancelled)
        || config_updates.as_ref().is_some_and(|updates| updates.has_changed().unwrap_or(true))
    { return Ok(()); }
    let actions = action_queue.lock().map_err(|_| "watchdog action queue unavailable".to_string())?.drain(..).collect::<Vec<_>>();
    for action in actions {
        if eval_cancellation.is_cancelled()
            || config_updates.as_ref().is_some_and(|updates| updates.has_changed().unwrap_or(true))
        { break; }
        work_guard.keep_until_followup |= apply_action(
            &state,
            action,
            WatchdogActionContext {
                workspace_root: &workspace_root,
                model_id: &model_id,
                settings: &settings,
                user_epoch,
                config_generation: expected_config_generation,
                cancel_active_runner: runner_cancellation.is_some(),
            },
        )?;
    }
    Ok(())
}

struct WatchdogActionContext<'a> {
    workspace_root: &'a Path,
    model_id: &'a str,
    settings: &'a WatchdogSettings,
    user_epoch: u64,
    config_generation: u64,
    cancel_active_runner: bool,
}

fn apply_action(
    state: &AppState,
    queued: QueuedWatchdogAction,
    context: WatchdogActionContext<'_>,
) -> Result<bool, String> {
    let WatchdogActionContext {
        workspace_root, model_id, settings, user_epoch, config_generation,
        cancel_active_runner,
    } = context;
    if queued.epoch != user_epoch || u64::try_from(user_message_count(state, queued.session_id)?).ok() != Some(user_epoch) { return Ok(false); }
    let current = WatchdogSettings::load(workspace_root).map_err(|error| error.to_string())?;
    if current.as_ref() != Some(settings)
        || !session_watchdog_active(&state.db, &queued.session_id, current.as_ref())
        || project_config_generation(workspace_root) != config_generation
    { return Ok(false); }
    let latch = state.db.stop_latch_source(&queued.session_id).map_err(|error| error.to_string())?;
    if latch == Some(SessionStopSource::ManualUser) { return Ok(false); }
    match queued.action {
        WatchdogAction::SendMessage(content) => {
            if state.db.pending_question_call(&queued.session_id).map_err(|error| error.to_string())?.is_some() { return Ok(false); }
            if latch == Some(SessionStopSource::Watchdog) { state.db.clear_stop_latch(&queued.session_id).map_err(|error| error.to_string())?; }
            schedule_resume(state.clone(), queued.session_id, DeferredResume {
                model: model_id.to_string(),
                expected_settings: settings.clone(),
                expected_epoch: user_epoch,
                expected_config_generation: config_generation,
                note_kind: "follow-up",
                note_content: content,
            });
            return Ok(true);
        }
        WatchdogAction::SteerMessage(content) => {
            if state.db.pending_question_call(&queued.session_id).map_err(|error| error.to_string())?.is_some() { return Ok(false); }
            if cancel_active_runner
                && let Some(token) = state.active_cancellations.read().map_err(|_| "cancel map unavailable".to_string())?.get(&queued.session_id).cloned()
            { token.cancel(); }
            schedule_resume(state.clone(), queued.session_id, DeferredResume {
                model: model_id.to_string(),
                expected_settings: settings.clone(),
                expected_epoch: user_epoch,
                expected_config_generation: config_generation,
                note_kind: "steer",
                note_content: content,
            });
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
            // `settings.model` only selects the watchdog evaluator; the compaction
            // and its continuation turn must stay on the session's own model.
            let model = Some(model_id.to_string());
            let expected_settings = settings.clone();
            let expected_config_generation = config_generation;
            let workspace_root = workspace_root.to_path_buf();
            tokio::spawn(async move {
                crate::dispatch_compact::dispatch_watchdog_compact(
                    state.clone(), session_id, model, epoch, expected_settings,
                    expected_config_generation, workspace_root.clone(),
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

struct DeferredResume {
    model: String,
    expected_settings: WatchdogSettings,
    expected_epoch: u64,
    expected_config_generation: u64,
    note_kind: &'static str,
    note_content: String,
}

fn schedule_resume(state: AppState, session_id: SessionId, resume: DeferredResume) {
    let DeferredResume {
        model,
        expected_settings,
        expected_epoch,
        expected_config_generation,
        note_kind,
        note_content,
    } = resume;
    tokio::spawn(async move {
        let lock = state.db.turn_lock(session_id);
        let _guard = lock.lock().await;
        let project_root = state.db.get_session(&session_id).ok().flatten()
            .and_then(|session| state.db.get_project_by_id(&session.project_id).ok().flatten())
            .map(|project| PathBuf::from(project.path));
        let settings_still_current = project_root.as_deref().is_some_and(|root| {
            WatchdogSettings::load(root).ok().flatten().as_ref() == Some(&expected_settings)
        });
        let session_still_opted_in = state
            .db
            .session_watchdog_enabled(&session_id)
            .unwrap_or(false);
        let config_generation_is_current = project_root.as_deref().is_some_and(|root| {
            project_config_generation(root) == expected_config_generation
        });
        let epoch_still_current = user_message_count(&state, session_id)
            .ok().and_then(|count| u64::try_from(count).ok()) == Some(expected_epoch);
        if !settings_still_current
            || !session_still_opted_in
            || !expected_settings.enabled
            || !epoch_still_current
            || !config_generation_is_current
            || state.db.stop_latch_source(&session_id).ok().flatten() == Some(SessionStopSource::ManualUser)
        {
            let _ = state.db.finish_watchdog_processing(&session_id);
            let _ = state.event_bus.publish(watchdog_status_event(&state, session_id));
            return;
        }
        if let Err(error) = persist_watchdog_note(&state, session_id, note_kind, &note_content) {
            tracing::warn!(%session_id, %error, "failed to persist watchdog follow-up");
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
            let available = project_watchdog_available(settings.as_ref());
            let enabled = session_watchdog_active(&self.db, &self.session_id, settings.as_ref());
            let _ = self.event_bus.publish(SystemEvent::WatchdogStatus {
                session_id: self.session_id,
                enabled,
                available,
                frequency_seconds: settings.and_then(|settings| {
                    available.then_some(settings.frequency).flatten()
                }),
                running: false,
            });
        }
    }
}
