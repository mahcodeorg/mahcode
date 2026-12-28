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
use mahcode_core::{Message, MessageId, Role, SessionId, SessionStatus, SystemEvent, TokenUsage};
use serde::Serialize;
use tokio::sync::Mutex;
use tokio::sync::broadcast::error::RecvError;
use tokio::task::JoinHandle;
use uuid::Uuid;

use crate::AppState;
pub use crate::bot_compactor_split::{
    BOT_CHECKPOINT_DIVIDER_PREFIX, DEFAULT_BOT_COMPACTION_PROMPT, MAX_TAIL_ESTIMATED_TOKENS,
    SplitResult, build_native_checkpoint_history,
    estimate_post_compaction_tokens, format_external_seed_block, format_transcript_for_prompt,
    is_bot_checkpoint_divider, split_messages_preserving_tail,
};
use crate::db_bots::{BotCheckpointRecord, BotRecord, DEFAULT_KEEP_RECENT_TURNS};
pub(crate) use crate::bot_context_size::effective_context_tokens_for_checkpoint;
use crate::dispatch::{load_session_history, resolve_configured_model};
use crate::utility_model::is_cli_model;
use crate::error::ServerError;

/// Inactivity window after which a bot with `auto_compact_on_idle` enabled
/// compacts once (1 hour, matching prompt cache expiry).
pub const BOT_IDLE_COMPACT_AFTER_SECS: i64 = 3600;

/// Inactivity after which a bot's new messages are read into its Bot Context
/// (40 minutes), so the page is fresh when idle compaction is due.
pub const BOT_IDLE_CONTEXT_AFTER_SECS: i64 = 2400;

/// Inactivity after which idle compaction stops waiting for the Bot Context
/// update (75 minutes).
pub const BOT_IDLE_COMPACT_MAX_WAIT_SECS: i64 = 4500;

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
        crate::compaction_live::start(session_id);
        let _ = state
            .db
            .update_session_status_preserving_read(&session_id, SessionStatus::Running);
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

    pub(crate) fn finish(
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
        crate::compaction_live::finish(
            self.session_id,
            tokens_after,
            compacted_message_count,
            &summary,
        );
        restore_session_status(&self.state, self.session_id, self.previous_status);
        let _ = self
            .state
            .event_bus
            .publish(SystemEvent::SessionStatusChanged {
                session_id: self.session_id,
                status: self.previous_status,
            });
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
        publish_session_read_changed(&self.state, self.session_id);
    }

    /// The user stopped it: the compaction ends, and nothing went wrong.
    pub(crate) fn stopped(mut self) {
        self.finished = true;
        if let Ok(mut set) = ACTIVE_COMPACTIONS.write() {
            set.remove(&self.session_id);
        }
        crate::compaction_live::stopped(self.session_id);
        restore_session_status(&self.state, self.session_id, self.previous_status);
        let _ = self
            .state
            .event_bus
            .publish(SystemEvent::SessionStatusChanged {
                session_id: self.session_id,
                status: self.previous_status,
            });
        publish_session_read_changed(&self.state, self.session_id);
    }

    pub(crate) fn fail(mut self, message: String) {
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
            .finish_session_run_preserving_read(&session_id, SessionStatus::Idle, "completed");
    } else {
        let _ = state
            .db
            .update_session_status_preserving_read(&session_id, previous_status);
    }
}

/// Publish the session's persisted read state so live clients reconcile
/// immediately after a compaction or summarization status restore.
pub(crate) fn publish_session_read_changed(state: &AppState, session_id: SessionId) {
    if let Ok(Some(session)) = state.db.get_session(&session_id) {
        let _ = state.event_bus.publish(SystemEvent::SessionReadChanged {
            session_id,
            last_read_at: session.last_read_at,
            unread: session.unread,
        });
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
    crate::compaction_live::fail(session_id, message.clone());
    restore_session_status(state, session_id, previous_status);
    let _ = state.event_bus.publish(SystemEvent::ErrorOccurred {
        session_id: Some(session_id),
        message,
    });
    let _ = state.event_bus.publish(SystemEvent::SessionStatusChanged {
        session_id,
        status: previous_status,
    });
    publish_session_read_changed(state, session_id);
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
}

pub(crate) fn resolve_compactor_model(
    state: &AppState,
    bot_override: Option<&str>,
    caller_override: Option<&str>,
    session_id: Option<SessionId>,
) -> Result<String, ServerError> {
    let sessions = session_id.as_slice();
    let candidate = crate::utility_choice::pick(
        state,
        sessions,
        crate::utility_choice::Named {
            for_this: bot_override,
            passed: caller_override.filter(|model| !is_cli_model(model.trim())),
            settings: vec![crate::utility_choice::setting(state)],
        },
    )
    .ok_or_else(|| crate::utility_choice::needed(state, sessions))?;
    let candidate = Some(candidate.as_str());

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
    compact_session_inner(state, session_id, bot.as_ref(), model_override, false, how).await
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
    compact_session_inner(state, session_id, bot.as_ref(), model_override, true, how).await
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
    compact_bot(state, bot_id, Urgency::waiting()).await
}

async fn compact_bot(
    state: &AppState,
    bot_id: &str,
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
    compact_session_inner(state, session_id, Some(&bot), None, false, urgency).await
}

async fn compact_session_inner(
    state: &AppState,
    session_id: SessionId,
    bot: Option<&BotRecord>,
    model_override: Option<&str>,
    allow_running_status: bool,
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
        return Ok(BotCompactOutcome {
            checkpoint_id: prev_checkpoint.as_ref().map(|cp| cp.id.clone()),
            summary: prev_checkpoint.map(|cp| cp.summary),
            compactor_model: None,
            kept_tail_messages: split.tail.len(),
            compacted_messages: 0,
            noop: true,
        });
    }

    let selected_model_id = resolve_compactor_model(
        state,
        bot.and_then(|b| b.compactor_model.as_deref()),
        model_override,
        Some(session_id),
    )?;
    let prompt = bot
        .and_then(|b| b.compactor_prompt.as_deref())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(DEFAULT_BOT_COMPACTION_PROMPT);

    let tokens_before = mahcode_agent::context_size::sent_tokens(&history);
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
    crate::compaction_live::set_input_meta(
        session_id,
        crate::compaction_live::InputMeta {
            total_messages: original_message_count,
            kept_tail_count: split.tail.len(),
            kept_turns: split.kept_turns,
            tokens_before,
            context_tokens_before,
        },
    );

    // Compaction never starts or waits for a Bot Context update: the page as it
    // is now goes into the checkpoint. The idle sweep keeps it fresh.
    let epoch = state.db.turn_epoch(session_id);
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
    let summary = match summarized {
        Ok(summary) => summary,
        Err(err) => {
            if state.db.turn_epoch(session_id) == epoch {
                run_guard.fail(err.to_string());
            } else {
                run_guard.stopped();
            }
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
        + context_page.as_ref().map_or(0, |p| p.chars().count() / 4)
        + crate::bot_context_size::prompt_overhead(state, session_id, &history) as usize;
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
    strip_trailing_current_prompt(&mut tail, current_user_prompt);
    crate::automated_messages::senders(&state.db, session_id).mark_messages(&mut tail);
    let seed = crate::bot_context_inject::prefixed(
        crate::bot_context_inject::checkpoint_block(state, &cp),
        format_external_seed_block(&cp.summary, &tail),
    );
    Some((cp.id, seed))
}

fn strip_trailing_current_prompt(tail: &mut Vec<Message>, current_user_prompt: &str) {
    let incoming = current_user_prompt.trim();
    if incoming.is_empty() {
        return;
    }
    let mut idx = tail.len();
    while idx > 0 && tail[idx - 1].role == Role::User {
        idx -= 1;
        let joined = tail[idx..]
            .iter()
            .map(|m| m.content.as_str())
            .collect::<Vec<_>>()
            .join("\n\n");
        if joined.trim() == incoming {
            tail.truncate(idx);
            return;
        }
    }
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

/// The context size of a bot's session, as its size limit sees it.
pub(crate) fn bot_context_tokens(state: &AppState, session_id: &SessionId) -> u64 {
    let raw = state
        .db
        .session_message_stats()
        .ok()
        .and_then(|map| map.get(session_id).and_then(|s| s.context_tokens));
    state
        .db
        .latest_bot_checkpoint(session_id)
        .ok()
        .flatten()
        .map_or(raw, |cp| effective_context_tokens_for_checkpoint(state, &cp, raw))
        .unwrap_or(0)
}

fn latest_message_id(state: &AppState, session_id: &SessionId) -> Option<MessageId> {
    state
        .db
        .list_messages(session_id)
        .ok()
        .and_then(|msgs| msgs.last().map(|m| m.id))
}

/// Background listener on finished turns: compacts a bot at or above its
/// configured `auto_compact_tokens`, and below that brings its Bot Context up to
/// date when the limit is close.
pub(crate) fn spawn_bot_auto_compact(state: AppState) -> JoinHandle<()> {
    let mut events = state.event_bus.subscribe();
    let in_flight: Arc<Mutex<HashSet<SessionId>>> = Arc::new(Mutex::new(HashSet::new()));
    let failed_at_head: Arc<Mutex<HashMap<SessionId, Option<MessageId>>>> =
        Arc::new(Mutex::new(HashMap::new()));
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
            if is_compacting(&session_id)
                || state.db.turn_lock(session_id).try_lock().is_err()
                || state
                    .db
                    .get_session(&session_id)
                    .ok()
                    .flatten()
                    .is_some_and(|s| s.status == SessionStatus::Running)
            {
                continue;
            }
            let Ok(Some(bot)) = state.db.get_bot_by_session_id(&session_id) else {
                continue;
            };
            let Some(threshold) = bot.auto_compact_tokens.filter(|&v| v > 0) else {
                continue;
            };
            let context_tokens = bot_context_tokens(&state, &session_id);
            if context_tokens < threshold as u64 {
                if bot.context_enabled {
                    tokio::spawn(crate::bot_context_trigger::update_before_compaction(
                        state.clone(),
                        bot.id,
                    ));
                }
                continue;
            }
            if !has_assistant_turn_since_checkpoint(&state, &session_id) {
                continue;
            }
            if crate::utility_choice::missing_for(&state, &bot) {
                continue;
            }
            // Stop cancelled it: do not start it again before the next message.
            if state.db.stop_latch_source(&session_id).ok().flatten()
                == Some(crate::db::SessionStopSource::ManualUser)
            {
                continue;
            }
            let head_id = latest_message_id(&state, &session_id);
            if failed_at_head
                .lock()
                .await
                .get(&session_id)
                .is_some_and(|prev| *prev == head_id)
            {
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
            let task_failed_at_head = failed_at_head.clone();
            let bot_id = bot.id.clone();
            tokio::spawn(async move {
                // The turn just ended, so its user is likely still there.
                match compact_bot(&task_state, &bot_id, Urgency::waiting()).await {
                    Ok(outcome) if !outcome.noop => {
                        task_failed_at_head.lock().await.remove(&session_id);
                        tracing::info!(
                            %session_id,
                            bot_id = %bot_id,
                            compacted = outcome.compacted_messages,
                            kept_tail = outcome.kept_tail_messages,
                            "bot auto-compaction completed"
                        );
                    }
                    Ok(_) => {
                        task_failed_at_head.lock().await.remove(&session_id);
                    }
                    Err(ServerError::RunningSession(_)) => {
                        tracing::debug!(
                            %session_id,
                            bot_id = %bot_id,
                            "bot auto-compaction skipped: session became busy"
                        );
                    }
                    Err(error) => {
                        task_failed_at_head.lock().await.insert(session_id, head_id);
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

/// The last user or assistant message of the chat itself.
fn last_chat_message(messages: &[crate::db::MessageRecord]) -> Option<&crate::db::MessageRecord> {
    messages.iter().rev().find(|m| {
        matches!(m.role, Role::User | Role::Assistant) && !is_bot_checkpoint_divider(&m.content)
    })
}

/// Seconds since the bot's chat last had a user or assistant message.
fn idle_secs(state: &AppState, bot: &BotRecord, now: chrono::DateTime<Utc>) -> Option<i64> {
    let messages = state.db.list_messages(&bot.session_id).ok()?;
    let last = last_chat_message(&messages)?;
    Some(now.signed_duration_since(last.created_at).num_seconds())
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
    let Some(last_msg) = last_chat_message(messages) else {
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
        && !crate::utility_choice::missing_for(state, bot)
}

/// Start a context update in the background when one is due.
fn sweep_context(state: &AppState, bot: &BotRecord, now: chrono::DateTime<Utc>) {
    if !bot.context_enabled {
        return;
    }
    let quiet = idle_secs(state, bot, now).is_some_and(|s| s >= BOT_IDLE_CONTEXT_AFTER_SECS);
    if let Some(trigger) = crate::bot_context_trigger::sweep_trigger(state, bot, now, quiet) {
        drop(crate::bot_context_update::try_spawn_update(state, &bot.id, trigger));
    }
}

/// Whether idle compaction should leave this bot to a later sweep, so that it
/// gets the finished page: an update is running or messages are still unread,
/// and the chat has not been idle for [`BOT_IDLE_COMPACT_MAX_WAIT_SECS`].
fn waits_for_context(state: &AppState, bot: &BotRecord, now: chrono::DateTime<Utc>) -> bool {
    bot.context_enabled
        && idle_secs(state, bot, now).is_some_and(|s| s < BOT_IDLE_COMPACT_MAX_WAIT_SECS)
        && (crate::bot_context_update::is_updating(state, &bot.id)
            || crate::bot_context_update::pending_messages(state, bot) > 0)
}

/// Run a single background sweep over all bots: Bot Context updates and idle
/// compaction for `auto_compact_on_idle` bots.
///
/// Idle compaction skips busy sessions, sessions already compacting, sessions
/// idle for less than [`BOT_IDLE_COMPACT_AFTER_SECS`], sessions with no new
/// non-divider messages since their latest checkpoint (anti-loop guard), noop
/// splits, and bots that [`waits_for_context`]. Context updates are never
/// awaited here. Returns the number of non-noop compactions completed.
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
        if is_compacting(&bot.session_id) {
            continue;
        }
        // First, so that an update started now holds back the compaction.
        sweep_context(state, &bot, now);
        if idle_compaction_due(state, &bot, now) && !waits_for_context(state, &bot, now) {
            due.push(bot);
        }
    }
    // Side by side, so one bot's slow compaction does not delay the others.
    let compactions = due.iter().map(|bot| async move {
        // Nobody asked: it waits behind others until someone opens or
        // messages the chat.
        match compact_bot(state, &bot.id, Urgency::background()).await {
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
            Ok(_) | Err(ServerError::RunningSession(_)) => 0,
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

#[cfg(test)]
#[path = "bot_compactor_failure_tests.rs"]
mod failure_tests;
