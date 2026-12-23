//! Wake a session when one of its native background processes finishes.
//!
//! A daemon task listens for `ProcessFinished` on the event bus and delivers
//! `[background process <id> finished: …]` plus the last lines of the log to
//! the owning session through the MCP `send_message` auto path
//! ([`crate::mcp_send_message::deliver_auto`]): an idle session starts a turn,
//! a running turn is steered (falling back to a new turn if it ends first).
//!
//! Not woken: engine processes (their own engine reports them), processes
//! killed by the user or agent (`Killed`), processes whose start tool already
//! reported the exit inline ([`ProcessHost::mark_reported`]), child sessions
//! (view-only; their processes stay visible in the panel), and sessions with
//! a stop latch (the user stopped them). Each process wakes at most once.

use crate::automated_messages::PROCESS_WAKE_PREFIX;
use std::collections::HashSet;
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

use chrono::Duration as ChronoDuration;
use mahcode_core::{BackgroundProcess, ProcessEngine, ProcessStatus, SessionId, SystemEvent};
use tokio::sync::broadcast::{self, error::RecvError};
use tokio::task::JoinHandle;

use crate::process_registry::read_tail;
use crate::routes::AppState;

/// Log lines included in a wake-up message.
pub(crate) const WAKE_TAIL_LINES: usize = 40;
const WAKE_TAIL_BYTES: usize = 16 * 1024;

/// Boxed delivery future returned by a [`Deliver`] fn.
pub(crate) type DeliveryFuture = Pin<Box<dyn Future<Output = ()> + Send>>;
/// Delivers a wake-up message to a session (injectable for tests).
pub(crate) type Deliver = Arc<dyn Fn(SessionId, String) -> DeliveryFuture + Send + Sync>;

/// Start the daemon's wake-up task.
pub(crate) fn spawn_process_wake(state: AppState) -> JoinHandle<()> {
    let events = state.event_bus.subscribe();
    let registry = state.processes.clone();
    let deliver: Deliver = Arc::new(move |session_id, text| {
        let state = state.clone();
        Box::pin(async move { deliver_to_session(state, session_id, text).await })
    });
    tokio::spawn(run_wake_loop(
        events,
        move |process| registry.take_reported(&process.id),
        deliver,
    ))
}

/// Whether a finished process should wake its session at all.
pub(crate) fn should_wake(process: &BackgroundProcess) -> bool {
    process.engine == ProcessEngine::Native
        && matches!(process.status, ProcessStatus::Exited | ProcessStatus::Lost)
}

/// Consume `events` until the bus closes, delivering one wake-up per
/// qualifying finished process. `already_reported` is consulted (once) for
/// every candidate; deliveries run concurrently.
pub(crate) async fn run_wake_loop(
    mut events: broadcast::Receiver<SystemEvent>,
    already_reported: impl Fn(&BackgroundProcess) -> bool,
    deliver: Deliver,
) {
    let mut delivered = HashSet::new();
    loop {
        let process = match events.recv().await {
            Ok(SystemEvent::ProcessFinished { process, .. }) => process,
            Ok(_) => continue,
            Err(RecvError::Lagged(skipped)) => {
                tracing::warn!(skipped, "process wake-up subscriber lagged");
                continue;
            }
            Err(RecvError::Closed) => return,
        };
        if !should_wake(&process) || already_reported(&process) {
            continue;
        }
        if !delivered.insert(process.id.clone()) {
            continue;
        }
        let text = wake_message(&process, &read_tail(&process.log_path, WAKE_TAIL_BYTES).0);
        tokio::spawn(deliver(process.session_id, text));
    }
}

/// `[background process <id> finished: <status> exit <code> after <dur>]`,
/// the command, then the last [`WAKE_TAIL_LINES`] lines of `log`.
pub(crate) fn wake_message(process: &BackgroundProcess, log: &str) -> String {
    let exit = process
        .exit_code
        .map_or_else(|| "unknown".to_string(), |code| code.to_string());
    let duration = process
        .ended_at
        .map(|end| end - process.started_at)
        .unwrap_or_else(ChronoDuration::zero);
    let mut text = format!(
        "{PROCESS_WAKE_PREFIX}{} finished: {} exit {exit} after {}]\n$ {}",
        process.id,
        process.status.as_str(),
        format_duration(duration),
        process.command,
    );
    let lines: Vec<&str> = log.lines().collect();
    let tail = &lines[lines.len().saturating_sub(WAKE_TAIL_LINES)..];
    if tail.is_empty() {
        text.push_str("\n(no output)");
    } else {
        text.push('\n');
        text.push_str(&tail.join("\n"));
    }
    text
}

/// `45s`, `3m 05s`, `2h 01m`.
pub(crate) fn format_duration(duration: ChronoDuration) -> String {
    let secs = duration.num_seconds().max(0);
    match secs {
        0..60 => format!("{secs}s"),
        60..3600 => format!("{}m {:02}s", secs / 60, secs % 60),
        _ => format!("{}h {:02}m", secs / 3600, (secs % 3600) / 60),
    }
}

async fn deliver_to_session(state: AppState, session_id: SessionId, text: String) {
    let session = match state.db.get_session(&session_id) {
        Ok(Some(session)) => session,
        Ok(None) => return,
        Err(error) => {
            tracing::warn!(%error, %session_id, "background process wake-up: session lookup failed");
            return;
        }
    };
    if session.parent_session_id.is_some() {
        tracing::debug!(%session_id, "background process wake-up skipped: child session");
        return;
    }
    if state.db.has_stop_latch(&session_id).unwrap_or(true) {
        tracing::info!(%session_id, "background process wake-up skipped: session was stopped");
        return;
    }
    if !matches!(state.db.pending_question_call(&session_id), Ok(None)) {
        tracing::info!(%session_id, "background process wake-up skipped: question pending");
        return;
    }
    match crate::mcp_send_message::deliver_auto(&state, session_id, text).await {
        Ok(delivery) => {
            tracing::info!(%session_id, delivery, "background process wake-up delivered")
        }
        Err(error) => tracing::warn!(%error, %session_id, "background process wake-up failed"),
    }
}

#[cfg(test)]
#[path = "process_wake_tests.rs"]
mod process_wake_tests;
