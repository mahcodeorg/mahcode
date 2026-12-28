//! Automation scheduler loop and run lifecycle.
//!
//! The loop wakes at most every 30 s (sooner when an automation is due or
//! one is created/changed), fires due automations through the same
//! session-launch path as MCP `create_session` + `send_message`, records a
//! run row per firing and recomputes `next_run_at` strictly after "now".
//! A watcher task per run waits until the produced session tree is idle and
//! stores the outcome; runs left `running` by a daemon restart are reconciled
//! from the session's persisted status on the next tick. A one-time schedule is
//! removed once its scheduled run delivered the prompt and finished.

use std::collections::HashSet;
use std::str::FromStr;
use std::sync::{LazyLock, Mutex};
use std::time::Duration;

use chrono::{DateTime, Utc};
use mahcode_core::{MessageId, SessionId, SystemEvent};
use uuid::Uuid;

use crate::automations::{AutomationError, record_schedule};
use crate::db::automations::{AutomationRecord, AutomationRunRecord};
use crate::routes_session_api::SessionStatusReport;
use crate::session_launch::{NewSession, create_session_in_project, spawn_user_turn};
use crate::{AppState, ServerError};

/// A due run later than this is a missed run (daemon was down or asleep).
pub const CATCH_UP_GRACE_SECONDS: i64 = 120;
/// Longest scheduler sleep.
pub const MAX_SLEEP: Duration = Duration::from_secs(30);

/// Runs whose watcher task is alive in this process.
static WATCHED: LazyLock<Mutex<HashSet<String>>> = LazyLock::new(Mutex::default);
static WAKE: LazyLock<tokio::sync::Notify> = LazyLock::new(tokio::sync::Notify::new);

/// Ask the scheduler loop to re-read automations now.
pub(crate) fn wake_scheduler() {
    WAKE.notify_one();
}

fn watched() -> std::sync::MutexGuard<'static, HashSet<String>> {
    WATCHED.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Removes a run from [`WATCHED`] when its watcher ends (even by panic).
struct WatchGuard(String);

impl Drop for WatchGuard {
    fn drop(&mut self) {
        watched().remove(&self.0);
    }
}

fn publish_run(state: &AppState, run_id: &str) {
    if let Ok(Some(run)) = state.db.get_automation_run(run_id) {
        let _ = state.event_bus.publish(SystemEvent::AutomationRun {
            automation_id: run.automation_id,
            run_id: run.id,
            status: run.status,
            session_id: run.session_id,
        });
    }
}

fn finish(state: &AppState, run_id: &str, mut status: &str, mut error: Option<&str>) {
    // `None` when no prompt was ever handed over (or the run predates the check).
    let delivered = state
        .db
        .automation_run_message(run_id)
        .ok()
        .flatten()
        .map(|id| state.db.message_exists(id).unwrap_or(false) && !crate::held_messages::was_unanswered(id));
    if let Some(delivered) = delivered {
        if let Err(error) = state.db.set_automation_run_delivered(run_id, delivered) {
            tracing::warn!(%error, run_id, "automation: failed to store prompt delivery");
        }
        if !delivered && status == "succeeded" {
            (status, error) = ("failed", Some("the prompt was never delivered"));
        }
    }
    match state.db.finish_automation_run(run_id, status, error, Utc::now()) {
        Ok(true) => {
            publish_run(state, run_id);
            if let Ok(Some(run)) = state.db.get_automation_run(run_id) {
                remove_if_spent(state, &run.automation_id);
            }
        }
        Ok(false) => {}
        Err(error) => tracing::warn!(%error, run_id, "automation: failed to store run outcome"),
    }
}

/// Delete the automation if it is a one-time schedule that has run.
fn remove_if_spent(state: &AppState, automation_id: &str) {
    let Ok(Some(record)) = state.db.get_automation(automation_id) else { return };
    match state.db.delete_spent_once_automation(automation_id) {
        Ok(true) => crate::automations::publish_updated(state, &record, true),
        Ok(false) => {}
        Err(error) => tracing::warn!(%error, automation_id, "automation: failed to remove one-time schedule"),
    }
}

/// Clear one-time schedules that finished before this daemon started. Enabled
/// ones are left to the scheduler.
pub(crate) fn remove_spent(state: &AppState) {
    let Ok(records) = state.db.list_automations(None) else { return };
    for record in records.iter().filter(|record| !record.enabled) {
        remove_if_spent(state, &record.id);
    }
}

fn new_run(automation_id: &str, trigger: &str, scheduled_for: DateTime<Utc>, now: DateTime<Utc>, status: &str, error: Option<String>) -> AutomationRunRecord {
    AutomationRunRecord {
        id: Uuid::new_v4().to_string(),
        automation_id: automation_id.to_string(),
        session_id: None,
        trigger: trigger.to_string(),
        scheduled_for,
        started_at: now,
        finished_at: (status != "running").then_some(now),
        status: status.to_string(),
        error,
    }
}

/// Record a run that did not start a session.
pub(crate) fn record_skipped(state: &AppState, automation: &AutomationRecord, trigger: &str, scheduled_for: DateTime<Utc>, now: DateTime<Utc>, reason: &str) -> Result<AutomationRunRecord, ServerError> {
    let run = new_run(&automation.id, trigger, scheduled_for, now, "skipped", Some(reason.to_string()));
    state.db.insert_automation_run(&run)?;
    publish_run(state, &run.id);
    Ok(run)
}

/// Whether a previous run of `automation_id` is still in progress.
pub(crate) fn previous_run_busy(state: &AppState, automation_id: &str) -> bool {
    let runs = match state.db.running_automation_runs() {
        Ok(runs) => runs,
        Err(_) => return false,
    };
    runs.iter().filter(|run| run.automation_id == automation_id).any(|run| {
        watched().contains(&run.id)
            || run
                .session_id
                .as_deref()
                .and_then(|id| SessionId::from_str(id).ok())
                .and_then(|id| crate::routes_session_api::status_snapshot(state, id).ok())
                .is_some_and(|report| report.processing)
    })
}

/// Map a finished session's status to a run outcome.
pub(crate) fn outcome(report: &SessionStatusReport) -> (&'static str, Option<String>) {
    match report.status {
        "completed" => ("succeeded", None),
        "input_required" => ("failed", Some("the agent asked a question and is waiting for input; open the session to answer".into())),
        "cancelled" => ("failed", Some("the run was cancelled".into())),
        "idle" => ("failed", Some("the agent turn did not start".into())),
        _ => {
            let detail = report.result.as_deref().map(|text| text.chars().take(500).collect::<String>());
            ("failed", Some(detail.map_or_else(|| "the agent turn failed".to_string(), |d| format!("the agent turn failed: {d}"))))
        }
    }
}

/// Start a run now: either deliver a stamped ping into `target_bot_id`'s
/// existing session, or create a new session, send the prompt, and watch it.
/// Target lookup and session-creation failures are recorded as a failed run,
/// not returned.
pub(crate) fn start_run(state: &AppState, automation: &AutomationRecord, trigger: &str, scheduled_for: DateTime<Utc>, now: DateTime<Utc>) -> Result<AutomationRunRecord, ServerError> {
    if let Some(bot_id) = automation.target_bot_id.as_deref() {
        return start_bot_ping_run(state, automation, bot_id, trigger, scheduled_for, now);
    }
    let run = new_run(&automation.id, trigger, scheduled_for, now, "running", None);
    state.db.insert_automation_run(&run)?;
    watched().insert(run.id.clone());
    let guard = WatchGuard(run.id.clone());
    publish_run(state, &run.id);
    let session = state
        .db
        .get_project_by_id(&automation.project_id)?
        .ok_or_else(|| ServerError::NotFoundProject(automation.project_id.clone()))
        .and_then(|project| {
            let title = format!("{} · {}", automation.name, chrono::Local::now().format("%Y-%m-%d %H:%M"));
            create_session_in_project(state, NewSession {
                project: &project,
                agent: automation.agent.as_deref().unwrap_or("Code"),
                title: Some(title),
                model: automation.model.clone(),
                ttl_seconds: automation.session_ttl_seconds,
                automation_id: Some(&automation.id),
                owner_session_id: None,
                hidden: false,
            })
        });
    let session = match session {
        Ok(session) => session,
        Err(error) => {
            finish(state, &run.id, "failed", Some(&format!("failed to create session: {error}")));
            drop(guard);
            return Ok(state.db.get_automation_run(&run.id)?.unwrap_or(run));
        }
    };
    state.db.set_automation_run_session(&run.id, &session.id.to_string())?;
    publish_run(state, &run.id);
    let (message_id, turn) = spawn_user_turn(state, session.id, automation.prompt.clone(), automation.model.clone());
    state.db.set_automation_run_message(&run.id, message_id)?;
    let watcher_state = state.clone();
    let run_id = run.id.clone();
    tokio::spawn(async move {
        let _guard = guard;
        let _ = turn.await;
        match wait_until_idle(&watcher_state, session.id).await {
            Ok(report) => {
                let (status, error) = outcome(&report);
                finish(&watcher_state, &run_id, status, error.as_deref());
            }
            Err(error) => finish(&watcher_state, &run_id, "failed", Some(&format!("session unavailable: {error}"))),
        }
    });
    Ok(state.db.get_automation_run(&run.id)?.unwrap_or(run))
}

fn start_bot_ping_run(
    state: &AppState,
    automation: &AutomationRecord,
    bot_id: &str,
    trigger: &str,
    scheduled_for: DateTime<Utc>,
    now: DateTime<Utc>,
) -> Result<AutomationRunRecord, ServerError> {
    let run = new_run(&automation.id, trigger, scheduled_for, now, "running", None);
    state.db.insert_automation_run(&run)?;
    watched().insert(run.id.clone());
    let guard = WatchGuard(run.id.clone());
    publish_run(state, &run.id);
    let Some(bot) = state.db.get_bot(bot_id)? else {
        finish(
            state,
            &run.id,
            "failed",
            Some(&format!("target bot not found: {bot_id}")),
        );
        drop(guard);
        return Ok(state.db.get_automation_run(&run.id)?.unwrap_or(run));
    };
    let bot_session_id = bot.session_id;
    state
        .db
        .set_automation_run_session(&run.id, &bot_session_id.to_string())?;
    publish_run(state, &run.id);
    let ping = crate::automated_messages::scheduled_ping(&automation.name, &automation.prompt);
    let message_id = MessageId::new();
    state.db.set_automation_run_message(&run.id, message_id)?;
    // A schedule made while answering another bot runs no freer than that.
    if let Some(limit) = state.db.automation_limit(&automation.id)? {
        state.db.limit_message(message_id, &limit)?;
    }
    let watcher_state = state.clone();
    let run_id = run.id.clone();
    tokio::spawn(async move {
        let _guard = guard;
        let mut events = watcher_state.event_bus.subscribe();
        crate::quota_block::clear_quota_blocked_and_publish(&watcher_state, bot_session_id);
        let (held_messages, held_model) =
            crate::held_messages::drain_quota_held_for_delivery(&watcher_state, bot_session_id);
        let delivery = if !held_messages.is_empty() {
            let mut combined = Vec::with_capacity(1 + held_messages.len());
            combined.push((ping, Some(message_id)));
            combined.extend(held_messages);
            let ticket =
                crate::turn_queue::QueuedTurn::enter_skip_quota_preflight(&watcher_state.db, bot_session_id);
            let dispatch_state = watcher_state.clone();
            tokio::spawn(async move {
                crate::turn_queue::dispatch_turn_queued(
                    dispatch_state,
                    bot_session_id,
                    combined,
                    held_model,
                    None,
                    None,
                    ticket,
                )
                .await;
            });
            "combined"
        } else {
            match crate::mcp_send_message::deliver_auto_as(
                &watcher_state,
                bot_session_id,
                message_id,
                ping,
            )
            .await
            {
                Ok(delivery) => delivery,
                Err(error) => {
                    finish(
                        &watcher_state,
                        &run_id,
                        "failed",
                        Some(&format!("failed to deliver bot ping: {error}")),
                    );
                    return;
                }
            }
        };
        if delivery != "steered" {
            let deadline = tokio::time::Instant::now() + Duration::from_secs(2);
            loop {
                if crate::routes_session_api::status_snapshot(&watcher_state, bot_session_id)
                    .is_ok_and(|report| report.processing)
                {
                    break;
                }
                let remaining = deadline.saturating_duration_since(tokio::time::Instant::now());
                if remaining.is_zero() {
                    break;
                }
                match tokio::time::timeout(remaining, events.recv()).await {
                    Ok(Ok(SystemEvent::SessionStatusChanged { session_id, .. }))
                        if session_id == bot_session_id =>
                    {
                        break;
                    }
                    Ok(Ok(_)) | Ok(Err(tokio::sync::broadcast::error::RecvError::Lagged(_))) => {
                        continue;
                    }
                    Ok(Err(tokio::sync::broadcast::error::RecvError::Closed)) | Err(_) => break,
                }
            }
        }
        match wait_until_idle(&watcher_state, bot_session_id).await {
            Ok(report) => {
                let (status, error) = outcome(&report);
                finish(&watcher_state, &run_id, status, error.as_deref());
            }
            Err(error) => finish(
                &watcher_state,
                &run_id,
                "failed",
                Some(&format!("bot session unavailable: {error}")),
            ),
        }
    });
    Ok(state.db.get_automation_run(&run.id)?.unwrap_or(run))
}

async fn wait_until_idle(state: &AppState, session_id: SessionId) -> Result<SessionStatusReport, ServerError> {
    let mut events = state.event_bus.subscribe();
    loop {
        let report = crate::routes_session_api::status_snapshot(state, session_id)?;
        // A prompt still waiting for its turn has not been delivered yet.
        let queued = state.db.turn_queue_depth(session_id) > 0;
        if !queued && (!report.processing || report.question.is_some()) {
            return Ok(report);
        }
        let _ = tokio::time::timeout(Duration::from_secs(2), events.recv()).await;
    }
}

/// Fire now unless overlap=skip and a previous run is busy.
fn fire(state: &AppState, automation: &AutomationRecord, trigger: &str, scheduled_for: DateTime<Utc>, now: DateTime<Utc>) -> Result<AutomationRunRecord, ServerError> {
    if automation.overlap == "skip" && previous_run_busy(state, &automation.id) {
        return record_skipped(state, automation, trigger, scheduled_for, now, "previous run is still in progress (overlap=skip)");
    }
    start_run(state, automation, trigger, scheduled_for, now)
}

/// `POST /api/automations/{id}/run`: manual run now (respects overlap).
pub fn run_now(state: &AppState, id: &str, now: DateTime<Utc>) -> Result<AutomationRunRecord, AutomationError> {
    let automation = state.db.get_automation(id)?.ok_or_else(|| AutomationError::NotFound(format!("automation not found: {id}")))?;
    Ok(fire(state, &automation, "manual", now, now)?)
}

/// Finish `running` runs that no live watcher owns (daemon restart, deleted session).
pub(crate) fn reconcile(state: &AppState) {
    let Ok(runs) = state.db.running_automation_runs() else { return };
    for run in runs.into_iter().filter(|run| !watched().contains(&run.id)) {
        let Some(session_id) = run.session_id.as_deref().and_then(|id| SessionId::from_str(id).ok()) else {
            finish(state, &run.id, "failed", Some("interrupted before the session was created (daemon restart?)"));
            continue;
        };
        match crate::routes_session_api::status_snapshot(state, session_id) {
            Ok(report) if report.processing && report.question.is_none() => {}
            Ok(report) => {
                let (status, error) = outcome(&report);
                finish(state, &run.id, status, error.as_deref());
            }
            Err(_) => finish(state, &run.id, "failed", Some("the session was deleted before the run finished")),
        }
    }
}

/// One scheduler pass at `now`. Never panics on per-automation errors.
pub fn tick(state: &AppState, now: DateTime<Utc>) {
    reconcile(state);
    let due = match state.db.due_automations(now) {
        Ok(due) => due,
        Err(error) => {
            tracing::warn!(%error, "automation scheduler: failed to list due automations");
            return;
        }
    };
    for automation in due {
        let Some(scheduled_for) = automation.next_run_at else { continue };
        let compiled = match record_schedule(&automation).and_then(|s| s.compile().map_err(AutomationError::InvalidSchedule)) {
            Ok(compiled) => compiled,
            Err(error) => {
                tracing::warn!(%error, automation_id = %automation.id, "automation has an invalid schedule; disabling");
                let _ = new_failed(state, &automation, scheduled_for, now, &format!("invalid schedule: {error}"));
                let _ = state.db.set_automation_next_run(&automation.id, None, false);
                crate::automations::publish_updated(state, &automation, false);
                continue;
            }
        };
        let missed = now.signed_duration_since(scheduled_for) > chrono::Duration::seconds(CATCH_UP_GRACE_SECONDS);
        let result = match (missed, automation.catch_up.as_str()) {
            (false, _) => fire(state, &automation, "schedule", scheduled_for, now),
            (true, "run_once") => fire(state, &automation, "catch_up", scheduled_for, now),
            (true, _) => record_skipped(state, &automation, "catch_up", scheduled_for, now, "missed while the daemon was not running (catch_up=skip)"),
        };
        if let Err(error) = result {
            tracing::warn!(%error, automation_id = %automation.id, "automation run failed to start");
            let _ = new_failed(state, &automation, scheduled_for, now, &error.to_string());
        }
        // A one-shot schedule is done once it has fired (or been skipped).
        let next = if compiled.is_once() { None } else { compiled.next_after(now) };
        if let Err(error) = state.db.set_automation_next_run(&automation.id, next, next.is_some()) {
            tracing::warn!(%error, automation_id = %automation.id, "automation: failed to store next run");
        }
        // The run may already have finished and removed a one-time schedule.
        if state.db.get_automation(&automation.id).is_ok_and(|row| row.is_some()) {
            crate::automations::publish_updated(state, &automation, false);
        }
    }
}

fn new_failed(state: &AppState, automation: &AutomationRecord, scheduled_for: DateTime<Utc>, now: DateTime<Utc>, error: &str) -> Result<(), ServerError> {
    let run = new_run(&automation.id, "schedule", scheduled_for, now, "failed", Some(error.to_string()));
    state.db.insert_automation_run(&run)?;
    publish_run(state, &run.id);
    Ok(())
}

/// Spawn the scheduler loop; abort the handle on shutdown.
pub fn spawn_automation_scheduler(state: AppState) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        // Finish interrupted runs first, then clear what had already run.
        reconcile(&state);
        remove_spent(&state);
        loop {
            let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| tick(&state, Utc::now())));
            if outcome.is_err() {
                tracing::error!("automation scheduler tick panicked; continuing");
            }
            let sleep = state
                .db
                .soonest_automation_run()
                .ok()
                .flatten()
                .map(|next| next.signed_duration_since(Utc::now()).to_std().unwrap_or_default())
                .map_or(MAX_SLEEP, |wait| wait.clamp(Duration::from_millis(500), MAX_SLEEP));
            tokio::select! {
                () = tokio::time::sleep(sleep) => {}
                () = WAKE.notified() => {}
            }
        }
    })
}

#[cfg(test)]
#[path = "automation_runner_tests.rs"]
mod tests;
#[cfg(test)]
#[path = "automation_spent_tests.rs"]
mod spent_tests;
