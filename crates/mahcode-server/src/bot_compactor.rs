//! Generic split-tail rolling compactor for Project Bot sessions.
//!
//! Summarizes older conversation turns using a configurable native LLM model
//! while keeping recent complete user turns verbatim in SQLite and across all
//! providers (native, Claude Code, Antigravity, Codex). Never deletes
//! historical messages.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, LazyLock, RwLock};
use std::time::Duration;

use chrono::Utc;
use mahcode_agent::utility_queue::Urgency;
use mahcode_core::{Message, Role, SessionId, SessionStatus, SystemEvent, TokenUsage};
use serde::Serialize;
use tokio::sync::Mutex;
use tokio::sync::broadcast::error::RecvError;
use tokio::task::JoinHandle;
use uuid::Uuid;

use crate::AppState;
pub use crate::bot_compactor_split::{
    BOT_CHECKPOINT_DIVIDER_PREFIX, DEFAULT_BOT_COMPACTION_PROMPT, MAX_TAIL_ESTIMATED_TOKENS,
    SplitResult, build_native_checkpoint_history, estimate_message_tokens,
    estimate_post_compaction_tokens, format_external_seed_block, format_transcript_for_prompt,
    is_bot_checkpoint_divider, split_messages_preserving_tail,
};
use crate::db_bots::{BotCheckpointRecord, BotRecord, DEFAULT_KEEP_RECENT_TURNS};
use crate::dispatch::{load_session_history, resolve_configured_model};
use crate::dispatch_handoff::HANDOFF_MODEL_PREF_KEY;
use crate::utility_model::is_cli_model;
use crate::error::ServerError;

/// Inactivity window after which a bot with `auto_compact_on_idle` enabled
/// compacts once (1 hour, matching prompt cache expiry).
pub const BOT_IDLE_COMPACT_AFTER_SECS: i64 = 3600;

/// Interval between background idle-compaction sweeps (2 minutes).
pub const BOT_IDLE_SWEEP_INTERVAL: Duration = Duration::from_secs(120);

/// Process-wide registry of sessions currently running a bot compaction.
static ACTIVE_COMPACTIONS: LazyLock<RwLock<HashMap<SessionId, Urgency>>> =
    LazyLock::new(RwLock::default);

/// Someone now waits for the chat: move its compaction's queued calls up.
pub(crate) fn hurry(session_id: &SessionId) {
    let urgency = ACTIVE_COMPACTIONS
        .read()
        .ok()
        .and_then(|map| map.get(session_id).cloned());
    if let Some(urgency) = urgency {
        urgency.raise();
        crate::bot_context_update::hurry_session(session_id);
    }
}

/// Returns `true` when `session_id` has an active bot compaction in flight.
pub fn is_compacting(session_id: &SessionId) -> bool {
    ACTIVE_COMPACTIONS
        .read()
        .ok()
        .is_some_and(|map| map.contains_key(session_id))
}

/// RAII lifecycle guard for a bot compaction run.
///
/// Marks the session as `Running` in SQLite and emits
/// `SessionStatusChanged(Running)` + `CompactionStarted` on start. On every
/// exit path (success, error, cancellation, or panic drop), removes the session
/// from [`ACTIVE_COMPACTIONS`], restores `previous_status`, and emits the
/// matching completion or error event plus `SessionStatusChanged`.
pub(crate) struct CompactionRunGuard {
    state: AppState,
    session_id: SessionId,
    previous_status: SessionStatus,
    finished: bool,
}

impl CompactionRunGuard {
    pub(crate) fn start(
        state: &AppState,
        session_id: SessionId,
        previous_status: SessionStatus,
        urgency: Urgency,
    ) -> Self {
        if let Ok(mut map) = ACTIVE_COMPACTIONS.write() {
            map.insert(session_id, urgency);
        }
        let _ = state
            .db
            .update_session_status(&session_id, SessionStatus::Running);
        let _ = state.event_bus.publish(SystemEvent::SessionStatusChanged {
            session_id,
            status: SessionStatus::Running,
        });
        let _ = state
            .event_bus
            .publish(SystemEvent::CompactionStarted { session_id });
        Self {
            state: state.clone(),
            session_id,
            previous_status,
            finished: false,
        }
    }

    fn finish(
        mut self,
        original_message_count: usize,
        compacted_message_count: usize,
        tokens_before: usize,
        tokens_after: usize,
        summary: String,
    ) {
        self.finished = true;
        if let Ok(mut set) = ACTIVE_COMPACTIONS.write() {
            set.remove(&self.session_id);
        }
        restore_session_status(&self.state, self.session_id, self.previous_status);
        let _ = self
            .state
            .event_bus
            .publish(SystemEvent::CompactionCompleted {
                session_id: self.session_id,
                original_message_count,
                compacted_message_count,
                tokens_before,
                tokens_after,
                summary: Some(summary),
            });
        let _ = self
            .state
            .event_bus
            .publish(SystemEvent::SessionHistoryChanged {
                session_id: self.session_id,
            });
        let _ = self
            .state
            .event_bus
            .publish(SystemEvent::SessionStatusChanged {
                session_id: self.session_id,
                status: self.previous_status,
            });
    }

    fn fail(mut self, message: String) {
        self.finished = true;
        finish_compaction_error(
            &self.state,
            self.session_id,
            self.previous_status,
            message,
        );
    }
}

impl Drop for CompactionRunGuard {
    fn drop(&mut self) {
        if !self.finished {
            finish_compaction_error(
                &self.state,
                self.session_id,
                self.previous_status,
                "Compaction interrupted before completion.".to_string(),
            );
        }
    }
}

fn restore_session_status(state: &AppState, session_id: SessionId, previous_status: SessionStatus) {
    if previous_status == SessionStatus::Idle {
        let _ = state
            .db
            .finish_session_run(&session_id, SessionStatus::Idle, "completed");
    } else {
        let _ = state
            .db
            .update_session_status(&session_id, previous_status);
    }
}

fn finish_compaction_error(
    state: &AppState,
    session_id: SessionId,
    previous_status: SessionStatus,
    message: String,
) {
    if let Ok(mut set) = ACTIVE_COMPACTIONS.write() {
        set.remove(&session_id);
    }
    restore_session_status(state, session_id, previous_status);
    let _ = state.event_bus.publish(SystemEvent::ErrorOccurred {
        session_id: Some(session_id),
        message,
    });
    let _ = state.event_bus.publish(SystemEvent::SessionStatusChanged {
        session_id,
        status: previous_status,
    });
}

/// Result of calling [`compact_bot_session`].
#[derive(Debug, Clone, Serialize)]
pub struct BotCompactOutcome {
    pub checkpoint_id: Option<String>,
    pub summary: Option<String>,
    pub compactor_model: Option<String>,
    pub kept_tail_messages: usize,
    pub compacted_messages: usize,
    pub noop: bool,
    pub context_refresh_started: bool,
}

pub(crate) fn resolve_compactor_model(
    state: &AppState,
    bot_override: Option<&str>,
    caller_override: Option<&str>,
) -> Result<String, ServerError> {
    let handoff_pref = state
        .db
        .get_preference(HANDOFF_MODEL_PREF_KEY)
        .ok()
        .flatten()
        .filter(|s| !s.trim().is_empty());

    let bot_candidate = bot_override.map(str::trim).filter(|s| !s.is_empty());
    let caller_candidate = caller_override
        .map(str::trim)
        .filter(|s| !s.is_empty() && !is_cli_model(s));

    let candidate = bot_candidate
        .or(caller_candidate)
        .or(handoff_pref.as_deref());

    if candidate.is_some_and(is_cli_model) {
        return Err(ServerError::BadRequest(
            "Compaction requires a native LLM model; external CLI engines are not supported for summarization.".into(),
        ));
    }

    let selected = resolve_configured_model(state, candidate)
        .map_err(|err| ServerError::BadRequest(err.to_string()))?;

    if is_cli_model(&selected) {
        return Err(ServerError::BadRequest(
            "Compaction requires a native LLM model; external CLI engines are not supported for summarization.".into(),
        ));
    }
    Ok(selected)
}

/// Run a non-destructive split-tail compaction on any session (bot or regular,
/// native or external engine), acquiring the session's turn lock with
/// `try_lock`.
pub async fn compact_session(
    state: &AppState,
    session_id: SessionId,
    model_override: Option<&str>,
) -> Result<BotCompactOutcome, ServerError> {
    let lock = state.db.turn_lock(session_id);
    let _guard = lock
        .try_lock()
        .map_err(|_| ServerError::RunningSession(session_id.to_string()))?;
    let bot = state.db.get_bot_by_session_id(&session_id)?;
    let how = Urgency::waiting();
    compact_session_inner(state, session_id, bot.as_ref(), model_override, false, true, how).await
}

/// Run a non-destructive split-tail compaction on any session when the caller
/// already holds `state.db.turn_lock(session_id)`.
///
/// Because the caller holds the turn lock, an existing `Running` status in
/// SQLite does not block compaction (for example after a queued `/compact` or
/// watchdog handoff); `ACTIVE_COMPACTIONS` still guards against concurrent
/// compactions.
pub(crate) async fn compact_session_locked(
    state: &AppState,
    session_id: SessionId,
    model_override: Option<&str>,
) -> Result<BotCompactOutcome, ServerError> {
    let bot = state.db.get_bot_by_session_id(&session_id)?;
    let how = Urgency::waiting();
    compact_session_inner(state, session_id, bot.as_ref(), model_override, true, true, how).await
}

/// Run a non-destructive split-tail compaction on the bot identified by `bot_id`.
///
/// Refuses with [`ServerError::RunningSession`] if a turn or another compaction
/// is currently active. Marks the session `Running` and publishes
/// [`SystemEvent::CompactionStarted`] while summarizing, then on success
/// persists a visual divider message and a [`BotCheckpointRecord`] with
/// `pending_external_seed = true`, clears `session_engine_bindings` so all
/// external CLIs start fresh on the next turn, and publishes
/// [`SystemEvent::CompactionCompleted`] and
/// [`SystemEvent::SessionHistoryChanged`].
pub async fn compact_bot_session(
    state: &AppState,
    bot_id: &str,
) -> Result<BotCompactOutcome, ServerError> {
    compact_bot(state, bot_id, true, Urgency::waiting()).await
}

/// `explicit` is a person or bot asking; automatic triggers pass `false`.
async fn compact_bot(
    state: &AppState,
    bot_id: &str,
    explicit: bool,
    urgency: Urgency,
) -> Result<BotCompactOutcome, ServerError> {
    let bot = state
        .db
        .get_bot(bot_id)?
        .ok_or_else(|| ServerError::NotFoundBot(format!("bot not found: {bot_id}")))?;

    let lock = state.db.turn_lock(bot.session_id);
    let _guard = lock
        .try_lock()
        .map_err(|_| ServerError::RunningSession(bot.session_id.to_string()))?;

    let session_id = bot.session_id;
    compact_session_inner(state, session_id, Some(&bot), None, false, explicit, urgency).await
}

async fn compact_session_inner(
    state: &AppState,
    session_id: SessionId,
    bot: Option<&BotRecord>,
    model_override: Option<&str>,
    allow_running_status: bool,
    explicit: bool,
    urgency: Urgency,
) -> Result<BotCompactOutcome, ServerError> {
    let previous_status = match state.db.get_session(&session_id)? {
        Some(session) if session.status == SessionStatus::Running && !allow_running_status => {
            return Err(ServerError::RunningSession(session_id.to_string()));
        }
        Some(session) if session.status == SessionStatus::Running => SessionStatus::Idle,
        Some(session) => session.status,
        None => SessionStatus::Idle,
    };

    if is_compacting(&session_id) {
        return Err(ServerError::RunningSession(session_id.to_string()));
    }

    let keep_recent_turns = bot
        .map(|b| b.keep_recent_turns.max(1) as usize)
        .unwrap_or(DEFAULT_KEEP_RECENT_TURNS as usize);
    let prev_checkpoint = state.db.latest_bot_checkpoint(&session_id)?;
    let history = load_session_history(&state.db, &session_id)?;
    let original_message_count = history.len();
    let split = split_messages_preserving_tail(
        &history,
        prev_checkpoint
            .as_ref()
            .and_then(|cp| cp.tail_start_message_id.as_deref()),
        keep_recent_turns,
    );

    let context_bot = bot.filter(|b| b.context_enabled);
    if split.older.is_empty() {
        // Nothing to summarize, but an explicit request still refreshes the page.
        let mut context_refresh_started = false;
        if explicit && let Some(bot) = context_bot {
            drop(crate::bot_context_update::spawn_update(state, &bot.id, "compaction"));
            context_refresh_started = true;
        }
        return Ok(BotCompactOutcome {
            checkpoint_id: prev_checkpoint.as_ref().map(|cp| cp.id.clone()),
            summary: prev_checkpoint.map(|cp| cp.summary),
            compactor_model: None,
            kept_tail_messages: split.tail.len(),
            compacted_messages: 0,
            noop: true,
            context_refresh_started,
        });
    }

    let selected_model_id = resolve_compactor_model(
        state,
        bot.and_then(|b| b.compactor_model.as_deref()),
        model_override,
    )?;
    let prompt = bot
        .and_then(|b| b.compactor_prompt.as_deref())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(DEFAULT_BOT_COMPACTION_PROMPT);

    let tokens_before: usize = history.iter().map(estimate_message_tokens).sum();
    let raw_context_tokens = state
        .db
        .session_message_stats()
        .ok()
        .and_then(|map| map.get(&session_id).and_then(|s| s.context_tokens));
    let context_tokens_before = prev_checkpoint
        .as_ref()
        .map_or(raw_context_tokens, |cp| {
            effective_context_tokens_for_checkpoint(state, cp, raw_context_tokens)
        })
        .map(|v| v as i64);

    let run_guard = CompactionRunGuard::start(state, session_id, previous_status, urgency.clone());

    // Summary and context update run side by side; a failed or slow update
    // never fails the compaction, and committed context edits always stay.
    let context_started = tokio::time::Instant::now();
    // A session stop also ends the wait for the context update, which then
    // carries on in the background.
    let stop_scope = crate::utility_model::CancelScope::register(session_id);
    let stop = stop_scope.token();
    // The first reading of a long history takes too long to hold the chat for.
    let context_task = context_bot.and_then(|b| {
        if state.db.context_state(&b.id).is_ok_and(|s| s.built) {
            Some(crate::bot_context_update::spawn_held_update(state, &b.id, &urgency))
        } else {
            drop(crate::bot_context_update::spawn_update(
                state,
                &b.id,
                "compaction",
            ));
            None
        }
    });
    let summarized = urgency
        .clone()
        .scope(crate::bot_compactor_summary::summarize_older(
            state,
            session_id,
            &selected_model_id,
            prompt,
            prev_checkpoint.as_ref(),
            &split.older,
        ))
        .await;
    if summarized.is_ok() && context_task.as_ref().is_some_and(|task| !task.is_finished()) {
        let _ = state
            .event_bus
            .publish(SystemEvent::CompactionSummaryReady { session_id });
    }
    // The wait is bounded from the start, not from when the summary is ready.
    let wait = crate::bot_context_update::COMPACTION_WAIT.saturating_sub(context_started.elapsed());
    if let Some(task) = context_task {
        tokio::select! {
            () = task.wait(wait) => {}
            () = stop.cancelled() => {}
        }
    }
    drop(stop_scope);
    let summary = match summarized {
        Ok(summary) => summary,
        Err(err) => {
            run_guard.fail(err.to_string());
            return Err(err);
        }
    };

    let (context_page, notes_covered) = match context_bot {
        Some(b) => state.db.context_snapshot(&b.id).unwrap_or_else(|error| {
            tracing::warn!(bot_id = %b.id, %error, "failed to snapshot bot context");
            (None, 0)
        }),
        None => (None, 0),
    };
    let tokens_after = estimate_post_compaction_tokens(&summary, &split.tail)
        + context_page.as_ref().map_or(0, |p| p.chars().count() / 4);
    let divider_content = format!(
        "{BOT_CHECKPOINT_DIVIDER_PREFIX} Context compacted (kept last {} turns verbatim)\n\n{summary}",
        split.kept_turns
    );
    let mut divider_msg = Message::system(session_id, divider_content);
    divider_msg.token_usage = Some(TokenUsage {
        input_tokens: tokens_after as u64,
        context_tokens: Some(tokens_after as u64),
        ..Default::default()
    });
    let divider_id = state.db.insert_message(&divider_msg)?;

    let cp_id = Uuid::new_v4().to_string();
    let cp = BotCheckpointRecord {
        id: cp_id.clone(),
        bot_id: bot.map(|b| b.id.clone()),
        session_id,
        summary: summary.clone(),
        tail_start_message_id: split.tail_start_message_id.map(|id| id.to_string()),
        divider_message_id: Some(divider_id.to_string()),
        compactor_model: selected_model_id.clone(),
        context_tokens_before,
        pending_external_seed: true,
        created_at: Utc::now().timestamp_millis(),
    };
    state.db.insert_bot_checkpoint(&cp)?;
    if let Some(b) = context_bot
        && let Err(error) = state.db.context_store_snapshot(
            &cp_id,
            &b.id,
            context_page.as_deref(),
            notes_covered,
        )
    {
        tracing::warn!(bot_id = %b.id, %error, "failed to store bot context snapshot");
    }

    // Reset external engine bindings so Claude Code, Antigravity, and Codex
    // each start a fresh conversation seeded with the checkpoint + verbatim tail.
    state.db.clear_engine_bindings(&session_id)?;

    run_guard.finish(
        original_message_count,
        split.tail.len() + 1,
        context_tokens_before.map_or(tokens_before, |v| v.max(0) as usize),
        tokens_after,
        summary.clone(),
    );

    Ok(BotCompactOutcome {
        checkpoint_id: Some(cp_id),
        summary: Some(summary),
        compactor_model: Some(selected_model_id),
        kept_tail_messages: split.tail.len(),
        compacted_messages: split.older.len(),
        noop: false,
        context_refresh_started: false,
    })
}

/// Apply the latest bot compaction checkpoint (if any) to a native session's
/// provider history, returning `history` unchanged for non-bot or uncompacted
/// sessions.
pub(crate) fn apply_bot_checkpoint_to_native_history(
    state: &AppState,
    session_id: SessionId,
    history: Vec<Message>,
) -> Vec<Message> {
    let mut history = match state.db.latest_bot_checkpoint(&session_id) {
        Ok(Some(cp)) => {
            let mut history = build_native_checkpoint_history(
                session_id,
                &cp.summary,
                cp.tail_start_message_id.as_deref(),
                history,
            );
            if let Some(anchor) = history.first_mut() {
                let block = crate::bot_context_inject::checkpoint_block(state, &cp);
                anchor.content =
                    crate::bot_context_inject::prefixed(block, std::mem::take(&mut anchor.content));
            }
            history
        }
        _ => history,
    };
    crate::bot_context_inject::apply_delivered_notes(state, session_id, &mut history);
    history
}

/// Build the one-time seed block for a fresh external CLI conversation when the
/// bot session has an unconsumed compaction checkpoint (`pending_external_seed`).
///
/// Strips a trailing `Role::User` message matching `current_user_prompt` so the
/// incoming prompt (already persisted to SQLite before dispatch) is never
/// duplicated in `<recent-transcript>`.
pub(crate) fn build_external_checkpoint_seed(
    state: &AppState,
    session_id: SessionId,
    current_user_prompt: &str,
) -> Option<(String, String)> {
    let cp = state.db.latest_bot_checkpoint(&session_id).ok().flatten()?;
    if !cp.pending_external_seed {
        return None;
    }
    let history = load_session_history(&state.db, &session_id).ok()?;
    let start_idx = cp
        .tail_start_message_id
        .as_deref()
        .and_then(|id| history.iter().position(|m| m.id.to_string() == id))
        .unwrap_or(0);
    let mut tail: Vec<Message> = history
        .into_iter()
        .skip(start_idx)
        .filter(|m| !is_bot_checkpoint_divider(&m.content))
        .collect();
    let incoming = current_user_prompt.trim();
    if !incoming.is_empty()
        && tail
            .last()
            .is_some_and(|m| m.role == Role::User && m.content.trim() == incoming)
    {
        tail.pop();
    }
    crate::automated_messages::senders(&state.db, session_id).mark_messages(&mut tail);
    let seed = crate::bot_context_inject::prefixed(
        crate::bot_context_inject::checkpoint_block(state, &cp),
        format_external_seed_block(&cp.summary, &tail),
    );
    Some((cp.id, seed))
}

/// Returns the current context token count for a session, accounting for its
/// latest bot compaction checkpoint.
///
/// Because bot compaction is non-destructive, `session_message_stats()` still
/// sees pre-compaction assistant messages until a new assistant turn with
/// `token_usage` lands after the checkpoint divider. When no post-divider
/// assistant usage exists yet, this returns the post-compaction estimate
/// (stamped on the divider if present, or computed from summary + kept tail).
pub(crate) fn effective_context_tokens_for_checkpoint(
    state: &AppState,
    cp: &BotCheckpointRecord,
    stats_context_tokens: Option<u64>,
) -> Option<u64> {
    let Ok(messages) = state.db.list_messages(&cp.session_id) else {
        return stats_context_tokens;
    };
    let divider_idx = cp
        .divider_message_id
        .as_deref()
        .and_then(|id| messages.iter().position(|m| m.id.to_string() == id));
    if let Some(idx) = divider_idx {
        let has_post_divider_usage = messages[idx + 1..].iter().any(|m| {
            m.role == Role::Assistant
                && !is_bot_checkpoint_divider(&m.content)
                && m.token_usage
                    .as_ref()
                    .is_some_and(|u| u.context_tokens.is_some_and(|c| c > 0) || u.input_tokens > 0)
        });
        if has_post_divider_usage {
            return stats_context_tokens;
        }
        if let Some(stamped) = messages[idx]
            .token_usage
            .as_ref()
            .and_then(|u| u.context_tokens.filter(|&c| c > 0))
        {
            return Some(stamped);
        }
    }
    let Ok(history) = load_session_history(&state.db, &cp.session_id) else {
        return stats_context_tokens;
    };
    let tail_start = cp
        .tail_start_message_id
        .as_deref()
        .and_then(|id| history.iter().position(|m| m.id.to_string() == id))
        .unwrap_or(0);
    let tail: Vec<Message> = history[tail_start..]
        .iter()
        .filter(|m| !is_bot_checkpoint_divider(&m.content))
        .cloned()
        .collect();
    let context = crate::bot_context_inject::checkpoint_block(state, cp)
        .map_or(0, |block| block.chars().count() / 4);
    Some((estimate_post_compaction_tokens(&cp.summary, &tail) + context) as u64)
}

/// Returns `true` when `session_id` has produced a new non-divider assistant
/// message since the latest compaction checkpoint (preventing re-compaction on
/// stale pre-compaction `context_tokens`).
pub(crate) fn has_assistant_turn_since_checkpoint(
    state: &AppState,
    session_id: &SessionId,
) -> bool {
    let Ok(Some(cp)) = state.db.latest_bot_checkpoint(session_id) else {
        return true;
    };
    let Ok(messages) = state.db.list_messages(session_id) else {
        return false;
    };
    let after_idx = cp
        .divider_message_id
        .as_deref()
        .and_then(|id| messages.iter().position(|m| m.id.to_string() == id))
        .map(|idx| idx + 1)
        .unwrap_or(0);
    messages[after_idx..]
        .iter()
        .any(|m| m.role == Role::Assistant && !is_bot_checkpoint_divider(&m.content))
}

/// Background listener that triggers automatic split-tail compaction when a
/// bot finishes a turn at or above its configured `auto_compact_tokens`.
pub(crate) fn spawn_bot_auto_compact(state: AppState) -> JoinHandle<()> {
    let mut events = state.event_bus.subscribe();
    let in_flight: Arc<Mutex<HashSet<SessionId>>> = Arc::new(Mutex::new(HashSet::new()));
    tokio::spawn(async move {
        loop {
            let event = match events.recv().await {
                Ok(ev) => ev,
                Err(RecvError::Lagged(skipped)) => {
                    tracing::warn!(skipped, "bot auto-compact event subscriber lagged");
                    continue;
                }
                Err(RecvError::Closed) => break,
            };
            let SystemEvent::SessionStatusChanged { session_id, status } = event else {
                continue;
            };
            if !matches!(status, SessionStatus::Completed | SessionStatus::Idle) {
                continue;
            }
            let Ok(Some(bot)) = state.db.get_bot_by_session_id(&session_id) else {
                continue;
            };
            let Some(threshold) = bot.auto_compact_tokens.filter(|&v| v > 0) else {
                continue;
            };
            let raw_context_tokens = state
                .db
                .session_message_stats()
                .ok()
                .and_then(|map| map.get(&session_id).and_then(|s| s.context_tokens));
            let context_tokens = state
                .db
                .latest_bot_checkpoint(&session_id)
                .ok()
                .flatten()
                .map_or(raw_context_tokens, |cp| {
                    effective_context_tokens_for_checkpoint(&state, &cp, raw_context_tokens)
                })
                .unwrap_or(0);
            if context_tokens < threshold as u64 {
                continue;
            }
            if !has_assistant_turn_since_checkpoint(&state, &session_id) {
                continue;
            }
            {
                let mut guard = in_flight.lock().await;
                if !guard.insert(session_id) {
                    continue;
                }
            }
            let task_state = state.clone();
            let task_in_flight = in_flight.clone();
            let bot_id = bot.id.clone();
            tokio::spawn(async move {
                // The turn just ended, so its user is likely still there.
                match compact_bot(&task_state, &bot_id, false, Urgency::waiting()).await {
                    Ok(outcome) if !outcome.noop => {
                        tracing::info!(
                            %session_id,
                            bot_id = %bot_id,
                            compacted = outcome.compacted_messages,
                            kept_tail = outcome.kept_tail_messages,
                            "bot auto-compaction completed"
                        );
                    }
                    Ok(_) => {}
                    Err(error) => {
                        tracing::warn!(
                            %session_id,
                            bot_id = %bot_id,
                            %error,
                            "bot auto-compaction failed"
                        );
                    }
                }
                task_in_flight.lock().await.remove(&session_id);
            });
        }
    })
}

/// Pure eligibility check for idle bot auto-compaction.
///
/// Returns `true` only when:
/// - There is at least one non-divider `user` or `assistant` message;
/// - Time since the last non-divider `user` or `assistant` message is
///   `>= idle_after_secs`;
/// - **Anti-loop guard**: there is at least one non-divider `user` or
///   `assistant` message newer than `latest_checkpoint` (checked by divider
///   position when found, falling back to `created_at` timestamp).
pub(crate) fn bot_needs_idle_compaction(
    messages: &[crate::db::MessageRecord],
    latest_checkpoint: Option<&BotCheckpointRecord>,
    now: chrono::DateTime<Utc>,
    idle_after_secs: i64,
) -> bool {
    let Some(last_msg) = messages.iter().rev().find(|m| {
        matches!(m.role, Role::User | Role::Assistant) && !is_bot_checkpoint_divider(&m.content)
    }) else {
        return false;
    };

    if now.signed_duration_since(last_msg.created_at).num_seconds() < idle_after_secs {
        return false;
    }

    if let Some(cp) = latest_checkpoint {
        let has_newer = match cp
            .divider_message_id
            .as_deref()
            .and_then(|id| messages.iter().position(|m| m.id.to_string() == id))
        {
            Some(idx) => messages[idx + 1..].iter().any(|m| {
                matches!(m.role, Role::User | Role::Assistant)
                    && !is_bot_checkpoint_divider(&m.content)
            }),
            None => last_msg.created_at.timestamp_millis() > cp.created_at,
        };
        if !has_newer {
            return false;
        }
    }

    true
}

/// Whether `bot` should be idle-compacted now.
fn idle_compaction_due(state: &AppState, bot: &BotRecord, now: chrono::DateTime<Utc>) -> bool {
    if !bot.auto_compact_on_idle || is_compacting(&bot.session_id) {
        return false;
    }
    let session = match state.db.get_session(&bot.session_id) {
        Ok(Some(s)) => s,
        Ok(None) => return false,
        Err(error) => {
            tracing::warn!(bot_id = %bot.id, %error, "failed to load bot session for idle sweep");
            return false;
        }
    };
    if session.status == SessionStatus::Running
        || state.db.turn_lock(bot.session_id).try_lock().is_err()
    {
        return false;
    }
    let messages = match state.db.list_messages(&bot.session_id) {
        Ok(rows) => rows,
        Err(error) => {
            tracing::warn!(bot_id = %bot.id, %error, "failed to load messages for idle sweep");
            return false;
        }
    };
    let latest_cp = match state.db.latest_bot_checkpoint(&bot.session_id) {
        Ok(cp) => cp,
        Err(error) => {
            tracing::warn!(bot_id = %bot.id, %error, "failed to load checkpoint for idle sweep");
            return false;
        }
    };
    bot_needs_idle_compaction(&messages, latest_cp.as_ref(), now, BOT_IDLE_COMPACT_AFTER_SECS)
}

/// Start the hourly context update in the background when it is due.
fn sweep_context(state: &AppState, bot: &BotRecord, now: chrono::DateTime<Utc>) {
    if crate::bot_context_update::hourly_due(state, bot, now) {
        crate::bot_context_update::try_spawn_update(state, &bot.id, "hourly");
    }
}

/// Run a single background sweep over all bots: idle compaction for
/// `auto_compact_on_idle` bots and the hourly context update.
///
/// Idle compaction skips busy sessions, sessions already compacting, sessions
/// idle for less than [`BOT_IDLE_COMPACT_AFTER_SECS`], sessions with no new
/// non-divider messages since their latest checkpoint (anti-loop guard), and
/// noop splits. When it is due it also updates the context, so the hourly
/// update does not run as well. Context updates are never awaited here.
/// Returns the number of non-noop compactions completed.
pub(crate) async fn sweep_idle_bot_compactions(
    state: &AppState,
    now: chrono::DateTime<Utc>,
) -> usize {
    let bots = match state.db.list_bots(None) {
        Ok(rows) => rows,
        Err(error) => {
            tracing::warn!(%error, "failed to list bots during idle compaction sweep");
            return 0;
        }
    };

    let mut due = Vec::new();
    for bot in bots {
        if idle_compaction_due(state, &bot, now) {
            due.push(bot);
        } else if !is_compacting(&bot.session_id) {
            sweep_context(state, &bot, now);
        }
    }
    // Side by side, so one bot's slow compaction does not delay the others.
    let compactions = due.iter().map(|bot| async move {
        // Nobody asked: it waits behind others until someone opens or
        // messages the chat.
        match compact_bot(state, &bot.id, false, Urgency::background()).await {
            Ok(outcome) if !outcome.noop => {
                tracing::info!(
                    session_id = %bot.session_id,
                    bot_id = %bot.id,
                    compacted = outcome.compacted_messages,
                    kept_tail = outcome.kept_tail_messages,
                    "bot idle auto-compaction completed"
                );
                1
            }
            Ok(_) => {
                sweep_context(state, bot, now);
                0
            }
            Err(ServerError::RunningSession(_)) => 0,
            Err(error) => {
                tracing::warn!(
                    session_id = %bot.session_id,
                    bot_id = %bot.id,
                    %error,
                    "bot idle auto-compaction failed"
                );
                0
            }
        }
    });
    futures_util::future::join_all(compactions).await.into_iter().sum()
}

/// Spawn the periodic background sweep for `auto_compact_on_idle` bots.
pub(crate) fn spawn_bot_idle_compact(state: AppState) -> JoinHandle<()> {
    tokio::spawn(async move {
        let mut interval = tokio::time::interval(BOT_IDLE_SWEEP_INTERVAL);
        interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        interval.tick().await;
        loop {
            interval.tick().await;
            let _ = sweep_idle_bot_compactions(&state, Utc::now()).await;
        }
    })
}
