//! Wake a Project Bot when one of its worker sessions finishes, faults, or
//! needs user input (permission prompt or question).
//!
//! A daemon task subscribes to both the system [`EventBus`] (terminal session
//! status changes — `Completed`, `Faulted`, and `Idle` with `last_outcome ==
//! "completed"`, as emitted by native and external engines — plus
//! `QuestionRequested`) and the live
//! [`PermissionCoordinator`] prompt stream. For each candidate worker session:
//! - Looks up `session.owner_session_id`.
//! - Only wakes if the owner is a Project Bot (`db.get_bot_by_session_id`) and
//!   `worker_session_id != owner_id`.
//! - Skips bots with an active stop latch or a pending question of their own.
//! - Deduplicates per `(worker_session_id, event_key)` so each transition
//!   wakes the bot at most once.
//! - Delivers via [`crate::mcp_send_message::deliver_auto`].

use crate::automated_messages::WORKER_WAKE_PREFIX;
use std::collections::{HashSet, VecDeque};
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

use mahcode_core::{Role, SessionId, SessionStatus, SystemEvent};
use tokio::sync::broadcast::{self, error::RecvError};
use tokio::task::JoinHandle;

use crate::permissions::PermissionPrompt;
use crate::routes::AppState;

/// Maximum UTF-8 characters included from the worker's last assistant message.
pub(crate) const WORKER_EXCERPT_MAX_CHARS: usize = 1200;
/// Maximum UTF-8 characters included in an attention summary line.
pub(crate) const ATTENTION_SUMMARY_MAX_CHARS: usize = 240;
/// Maximum number of deduplication keys retained in memory.
pub(crate) const MAX_DEDUP_ENTRIES: usize = 10_000;

/// Bounded FIFO deduplication set preventing unbounded growth over long uptimes.
pub(crate) struct BoundedDedup {
    set: HashSet<String>,
    order: VecDeque<String>,
    max: usize,
}

impl BoundedDedup {
    pub(crate) fn new(max: usize) -> Self {
        Self {
            set: HashSet::new(),
            order: VecDeque::new(),
            max: max.max(1),
        }
    }

    pub(crate) fn insert(&mut self, key: String) -> bool {
        if !self.set.insert(key.clone()) {
            return false;
        }
        self.order.push_back(key);
        while self.order.len() > self.max {
            if let Some(evicted) = self.order.pop_front() {
                self.set.remove(&evicted);
            }
        }
        true
    }
}

/// Boxed delivery future returned by a [`Deliver`] fn.
pub(crate) type DeliveryFuture = Pin<Box<dyn Future<Output = ()> + Send>>;
/// Delivers a wake-up message to a bot session (injectable for tests).
pub(crate) type Deliver = Arc<dyn Fn(SessionId, String) -> DeliveryFuture + Send + Sync>;

/// Candidate wake event normalized from the event bus or permission stream.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum WorkerWakeEvent {
    StatusChanged {
        session_id: SessionId,
        status: SessionStatus,
    },
    Attention {
        session_id: SessionId,
        reason: &'static str,
        summary: String,
        event_key: String,
    },
}

/// Start the daemon's bot worker wake-up task.
pub(crate) fn spawn_session_wake(state: AppState) -> JoinHandle<()> {
    let events = state.event_bus.subscribe();
    let permissions = state.permission_service.subscribe();
    let deliver_state = state.clone();
    let deliver: Deliver = Arc::new(move |bot_session_id, text| {
        let state = deliver_state.clone();
        Box::pin(async move { deliver_to_bot(state, bot_session_id, text).await })
    });
    tokio::spawn(run_session_wake_loop(state, events, permissions, deliver))
}

/// Consume `events` and `permissions` until both channels close, waking any
/// owning Project Bot at most once per worker transition or attention prompt.
pub(crate) async fn run_session_wake_loop(
    state: AppState,
    mut events: broadcast::Receiver<SystemEvent>,
    mut permissions: broadcast::Receiver<PermissionPrompt>,
    deliver: Deliver,
) {
    let mut delivered = BoundedDedup::new(MAX_DEDUP_ENTRIES);
    let mut events_open = true;
    let mut permissions_open = true;

    while events_open || permissions_open {
        let candidate = tokio::select! {
            recv = events.recv(), if events_open => match recv {
                Ok(SystemEvent::SessionStatusChanged { session_id, status })
                    if matches!(
                        status,
                        SessionStatus::Completed | SessionStatus::Faulted | SessionStatus::Idle
                    ) =>
                {
                    Some(WorkerWakeEvent::StatusChanged { session_id, status })
                }
                Ok(SystemEvent::QuestionRequested { session_id, call_id, question, .. }) => {
                    Some(WorkerWakeEvent::Attention {
                        session_id,
                        reason: "question",
                        summary: truncate_utf8(question.trim(), ATTENTION_SUMMARY_MAX_CHARS),
                        event_key: format!("question:{session_id}:{call_id}"),
                    })
                }
                Ok(_) => None,
                Err(RecvError::Lagged(skipped)) => {
                    tracing::warn!(skipped, "session wake-up event subscriber lagged");
                    None
                }
                Err(RecvError::Closed) => {
                    events_open = false;
                    None
                }
            },
            recv = permissions.recv(), if permissions_open => match recv {
                Ok(prompt) => {
                    let detail = prompt
                        .detail
                        .as_deref()
                        .filter(|s| !s.trim().is_empty())
                        .map(|s| format!("{} — {}", prompt.tool_name, s.trim()))
                        .unwrap_or_else(|| {
                            let target = prompt.canonical_target.display().to_string();
                            if target.is_empty() {
                                prompt.tool_name.clone()
                            } else {
                                format!("{} ({target})", prompt.tool_name)
                            }
                        });
                    Some(WorkerWakeEvent::Attention {
                        session_id: prompt.session_id,
                        reason: "permission",
                        summary: truncate_utf8(&detail, ATTENTION_SUMMARY_MAX_CHARS),
                        event_key: format!("permission:{}:{}", prompt.session_id, prompt.request_id),
                    })
                }
                Err(RecvError::Lagged(skipped)) => {
                    tracing::warn!(skipped, "session wake-up permission subscriber lagged");
                    None
                }
                Err(RecvError::Closed) => {
                    permissions_open = false;
                    None
                }
            },
        };

        if let Some(event) = candidate {
            handle_wake_event(&state, event, &mut delivered, &deliver);
        }
    }
}

/// Process a single [`WorkerWakeEvent`]: verify bot ownership, stop latch, and
/// deduplication before spawning `deliver`.
pub(crate) fn handle_wake_event(
    state: &AppState,
    event: WorkerWakeEvent,
    delivered: &mut BoundedDedup,
    deliver: &Deliver,
) {
    let worker_id = match &event {
        WorkerWakeEvent::StatusChanged { session_id, .. }
        | WorkerWakeEvent::Attention { session_id, .. } => *session_id,
    };

    let worker = match state.db.get_session(&worker_id) {
        Ok(Some(session)) => session,
        Ok(None) => return,
        Err(error) => {
            tracing::warn!(%error, %worker_id, "session wake-up: worker lookup failed");
            return;
        }
    };

    let Some(owner_id) = worker.owner_session_id else {
        return;
    };
    if owner_id == worker_id {
        return;
    }
    // Prevent bot-to-bot wake bounce if one bot happens to own another.
    if state
        .db
        .get_bot_by_session_id(&worker_id)
        .ok()
        .flatten()
        .is_some()
    {
        return;
    }

    let bot = match state.db.get_bot_by_session_id(&owner_id) {
        Ok(Some(bot)) => bot,
        Ok(None) => return,
        Err(error) => {
            tracing::warn!(%error, %owner_id, "session wake-up: bot lookup failed");
            return;
        }
    };

    if state.db.has_stop_latch(&bot.session_id).unwrap_or(true) {
        tracing::info!(bot_session_id = %bot.session_id, %worker_id, "session wake-up skipped: bot was stopped");
        return;
    }

    let (dedup_key, text) = match event {
        WorkerWakeEvent::StatusChanged { status, .. } => {
            // Normal turns (native and external engines such as antigravity,
            // claude_code, and codex) finish as `Idle` with `last_outcome =
            // "completed"`; cancelled/input_required/reset idle transitions must
            // not emit a completion wake-up.
            let status_str = match status {
                SessionStatus::Idle => {
                    if worker.last_outcome.as_deref() != Some("completed") {
                        return;
                    }
                    "completed"
                }
                SessionStatus::Running => return,
                SessionStatus::Completed | SessionStatus::Faulted => status_label(status),
            };
            let stamp = worker
                .status_changed_at
                .map(|t| t.timestamp_millis())
                .unwrap_or(0);
            let key = format!("status:{worker_id}:{status_str}:{stamp}");
            let title = worker.title.as_deref().unwrap_or("Untitled");
            let ws_name = workspace_label(state, worker.workspace_id.as_deref());
            let excerpt = last_assistant_excerpt(state, &worker_id);
            let msg = format_terminal_wake(title, worker_id, &ws_name, status_str, &excerpt);
            (key, msg)
        }
        WorkerWakeEvent::Attention {
            reason,
            summary,
            event_key,
            ..
        } => {
            let title = worker.title.as_deref().unwrap_or("Untitled");
            let msg = format_attention_wake(title, worker_id, reason, &summary);
            (event_key, msg)
        }
    };

    if !delivered.insert(dedup_key) {
        return;
    }

    tokio::spawn(deliver(bot.session_id, text));
}

pub(crate) fn status_label(status: SessionStatus) -> &'static str {
    match status {
        SessionStatus::Completed => "completed",
        SessionStatus::Faulted => "faulted",
        SessionStatus::Running => "running",
        SessionStatus::Idle => "idle",
    }
}

pub(crate) fn format_terminal_wake(
    title: &str,
    worker_id: SessionId,
    workspace_name: &str,
    status: &str,
    excerpt: &str,
) -> String {
    let header = format!(
        "{WORKER_WAKE_PREFIX}{title}\" ({worker_id}, workspace: {workspace_name}) finished: {status}]"
    );
    if excerpt.trim().is_empty() {
        format!("{header}\n(no assistant output)")
    } else {
        format!(
            "{header}\n{}",
            truncate_utf8(excerpt.trim(), WORKER_EXCERPT_MAX_CHARS)
        )
    }
}

pub(crate) fn format_attention_wake(
    title: &str,
    worker_id: SessionId,
    reason: &str,
    summary: &str,
) -> String {
    format!(
        "{WORKER_WAKE_PREFIX}{title}\" ({worker_id}) needs input ({reason}): {}]",
        truncate_utf8(summary.trim(), ATTENTION_SUMMARY_MAX_CHARS)
    )
}

/// Truncate `text` to at most `max_chars` Unicode scalar values.
pub(crate) fn truncate_utf8(text: &str, max_chars: usize) -> String {
    if text.chars().count() <= max_chars {
        return text.to_string();
    }
    let end = text
        .char_indices()
        .nth(max_chars)
        .map(|(idx, _)| idx)
        .unwrap_or(text.len());
    format!("{}…", text[..end].trim_end())
}

fn workspace_label(state: &AppState, workspace_id: Option<&str>) -> String {
    let Some(ws_id) = workspace_id else {
        return "primary".to_string();
    };
    match state.db.get_workspace(ws_id) {
        Ok(Some(ws)) => ws
            .display_name
            .as_deref()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or(&ws.name)
            .to_string(),
        _ => "unknown".to_string(),
    }
}

fn last_assistant_excerpt(state: &AppState, worker_id: &SessionId) -> String {
    let Ok(messages) = state.db.list_messages(worker_id) else {
        return String::new();
    };
    messages
        .into_iter()
        .rev()
        .find(|m| m.role == Role::Assistant && !m.content.trim().is_empty())
        .map(|m| truncate_utf8(m.content.trim(), WORKER_EXCERPT_MAX_CHARS))
        .unwrap_or_default()
}

async fn deliver_to_bot(state: AppState, bot_session_id: SessionId, text: String) {
    if state.db.has_stop_latch(&bot_session_id).unwrap_or(true) {
        tracing::info!(%bot_session_id, "session wake-up skipped: bot was stopped");
        return;
    }
    if !matches!(state.db.pending_question_call(&bot_session_id), Ok(None)) {
        tracing::info!(%bot_session_id, "session wake-up skipped: bot question pending");
        return;
    }
    match crate::mcp_send_message::deliver_auto(&state, bot_session_id, text).await {
        Ok(delivery) => {
            tracing::info!(%bot_session_id, delivery, "session wake-up delivered");
        }
        Err(error) => {
            tracing::warn!(%error, %bot_session_id, "session wake-up delivery failed");
        }
    }
}

#[cfg(test)]
#[path = "session_wake_tests.rs"]
mod session_wake_tests;
