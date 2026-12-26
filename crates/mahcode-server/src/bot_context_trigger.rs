//! When an automatic Bot Context update starts: the chat has gone quiet, or a
//! busy chat is close to its size-triggered compaction.

use chrono::{DateTime, Utc};

use crate::AppState;
use crate::bot_context_update::{is_turn_busy, is_updating, pending_messages, try_spawn_update};
use crate::db_bot_context::ContextState;
use crate::db_bots::BotRecord;

/// Share of `auto_compact_tokens` from which the page of a busy chat is brought
/// up to date ahead of compaction.
const NEAR_LIMIT_PERCENT: u64 = 85;
/// How long to wait after a failed attempt, and between attempts while the first
/// reading of the history is unfinished.
const RETRY_AFTER_MS: i64 = 600_000;

/// The last attempt failed or the first reading is unfinished.
fn unfinished(at: &ContextState) -> bool {
    at.last_error.is_some() || !at.built
}

fn must_wait(at: &ContextState, now: DateTime<Utc>) -> bool {
    unfinished(at)
        && at
            .last_attempt_at
            .is_some_and(|last| now.timestamp_millis() - last < RETRY_AFTER_MS)
}

/// Close to the size limit, but not yet at it.
fn near_limit(bot: &BotRecord, context_tokens: u64) -> bool {
    bot.auto_compact_tokens
        .and_then(|v| u64::try_from(v).ok())
        .is_some_and(|limit| {
            context_tokens < limit
                && context_tokens.saturating_mul(100) >= limit.saturating_mul(NEAR_LIMIT_PERCENT)
        })
}

/// Names the stretch between two compactions.
fn compaction_cycle(state: &AppState, bot: &BotRecord) -> Option<String> {
    let checkpoint = state.db.latest_bot_checkpoint(&bot.session_id).ok()?;
    Some(checkpoint.map(|cp| cp.id).unwrap_or_default())
}

/// The trigger of the update the background sweep should start at `now`, if
/// any. `quiet`: the chat has been idle long enough to be read now.
pub(crate) fn sweep_trigger(
    state: &AppState,
    bot: &BotRecord,
    now: DateTime<Utc>,
    quiet: bool,
) -> Option<&'static str> {
    if !bot.context_enabled || is_updating(state, &bot.id) {
        return None;
    }
    let at = state.db.context_state(&bot.id).ok()?;
    if must_wait(&at, now) {
        return None;
    }
    if pending_messages(state, bot) == 0 {
        // An unbuilt page is due even so, to mark it built.
        return (!at.built).then_some("idle");
    }
    if crate::utility_choice::missing_for(state, bot) {
        return None;
    }
    if quiet && !is_turn_busy(state, &bot.session_id) {
        return Some("idle");
    }
    // Only a retry: the first update near the limit starts when a turn ends.
    let retry = unfinished(&at)
        && at.limit_cycle == compaction_cycle(state, bot)
        && near_limit(bot, crate::bot_compactor::bot_context_tokens(state, &bot.session_id));
    retry.then_some("limit")
}

/// After a turn: start the one update of this compaction cycle if the chat is
/// close to its size limit and has unread messages.
pub(crate) async fn update_before_compaction(state: AppState, bot_id: String) {
    let Ok(Some(bot)) = state.db.get_bot(&bot_id) else {
        return;
    };
    // The turn's status is published before its lock is released, and a turn
    // still locked does not count as read.
    drop(state.db.turn_lock(bot.session_id).lock().await);
    if !bot.context_enabled
        || is_updating(&state, &bot.id)
        || crate::bot_compactor::is_compacting(&bot.session_id)
    {
        return;
    }
    let (Ok(at), Some(cycle)) = (
        state.db.context_state(&bot.id),
        compaction_cycle(&state, &bot),
    ) else {
        return;
    };
    let started_already = at.limit_cycle.as_ref() == Some(&cycle) && !unfinished(&at);
    let tokens = crate::bot_compactor::bot_context_tokens(&state, &bot.session_id);
    if started_already
        || must_wait(&at, Utc::now())
        || !near_limit(&bot, tokens)
        || pending_messages(&state, &bot) == 0
        || crate::utility_choice::missing_for(&state, &bot)
    {
        return;
    }
    if try_spawn_update(&state, &bot.id, "limit").is_some()
        && let Err(error) = state.db.context_set_limit_cycle(&bot.id, &cycle)
    {
        tracing::warn!(bot_id = %bot.id, %error, "failed to record the context update");
    }
}
