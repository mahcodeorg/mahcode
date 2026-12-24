//! The context size of a compacted session until the model reports one.
//!
//! Compaction is non-destructive, so `session_message_stats()` still sees the
//! usage of replies from before the checkpoint. Until a reply lands after the
//! divider, the size is estimated from the history the next request will carry.
//! The estimate stamped on the divider is not trusted: earlier builds counted
//! tool output twice and at full length.

use std::collections::HashMap;
use std::sync::{LazyLock, Mutex};

use mahcode_agent::context_size::sent_tokens;
use mahcode_core::{Message, Role, SessionId};

use crate::AppState;
use crate::bot_compactor::apply_bot_checkpoint_to_native_history;
use crate::bot_compactor_split::is_bot_checkpoint_divider;
use crate::db::MessageRecord;
use crate::db_bots::BotCheckpointRecord;
use crate::dispatch::load_session_history;
use crate::dispatch_external::detect_external_engine;

/// Estimates by checkpoint id, with the history they were made from: the
/// session list asks often and sizing reads the whole session.
static ESTIMATES: LazyLock<Mutex<HashMap<String, (Fingerprint, u64)>>> =
    LazyLock::new(Mutex::default);

type Fingerprint = (usize, Option<String>);

fn has_usage_after(messages: &[MessageRecord], divider: usize) -> bool {
    messages[divider + 1..].iter().any(|m| {
        m.role == Role::Assistant
            && !is_bot_checkpoint_divider(&m.content)
            && m.token_usage
                .as_ref()
                .is_some_and(|u| u.context_tokens.is_some_and(|c| c > 0) || u.input_tokens > 0)
    })
}

fn divider_index(messages: &[MessageRecord], cp: &BotCheckpointRecord) -> Option<usize> {
    let id = cp.divider_message_id.as_deref()?;
    messages.iter().position(|m| m.id.to_string() == id)
}

fn estimate(state: &AppState, cp: &BotCheckpointRecord, messages: &[MessageRecord]) -> Option<u64> {
    let fingerprint = (messages.len(), messages.last().map(|m| m.id.to_string()));
    let cached = ESTIMATES.lock().ok()?.get(&cp.id).cloned();
    if let Some((seen, tokens)) = cached
        && seen == fingerprint
    {
        return Some(tokens);
    }
    let history = load_session_history(&state.db, &cp.session_id).ok()?;
    let overhead = prompt_overhead(state, cp.session_id, &history);
    let request = apply_bot_checkpoint_to_native_history(state, cp.session_id, history);
    let tokens = sent_tokens(&request) as u64 + overhead;
    ESTIMATES
        .lock()
        .ok()?
        .insert(cp.id.clone(), (fingerprint, tokens));
    Some(tokens)
}

/// A first request is measured only while its history is this small, so that
/// the estimate's own error stays small beside the measurement.
const MAX_MEASURED_HISTORY_TOKENS: usize = 5_000;
/// A larger remainder is not a system prompt and tool list.
const MAX_PROMPT_OVERHEAD_TOKENS: u64 = 64_000;

/// Tokens a request of this session carries besides its history: the system
/// prompt and the tool definitions. Read off the first reply's real usage; 0
/// when that cannot be told. Native sessions only: an external engine reports
/// a whole turn of its own steps in one reply.
pub(crate) fn prompt_overhead(state: &AppState, session_id: SessionId, history: &[Message]) -> u64 {
    let Ok(Some(session)) = state.db.get_session(&session_id) else {
        return 0;
    };
    if detect_external_engine(None, &session.agent, session.selected_model.as_deref()).is_some() {
        return 0;
    }
    let first = history.iter().enumerate().find_map(|(index, m)| {
        let real = m.token_usage.as_ref()?.context_tokens.filter(|&t| t > 0)?;
        (m.role == Role::Assistant).then_some((index, real))
    });
    let Some((index, real)) = first else {
        return 0;
    };
    let measured = sent_tokens(&history[..index]);
    if measured > MAX_MEASURED_HISTORY_TOKENS {
        return 0;
    }
    let overhead = real.saturating_sub(measured as u64);
    if overhead > MAX_PROMPT_OVERHEAD_TOKENS { 0 } else { overhead }
}

/// Returns the current context token count for a session, accounting for its
/// latest bot compaction checkpoint `cp`.
pub(crate) fn effective_context_tokens_for_checkpoint(
    state: &AppState,
    cp: &BotCheckpointRecord,
    stats_context_tokens: Option<u64>,
) -> Option<u64> {
    let Ok(messages) = state.db.list_messages(&cp.session_id) else {
        return stats_context_tokens;
    };
    if divider_index(&messages, cp).is_some_and(|idx| has_usage_after(&messages, idx)) {
        return stats_context_tokens;
    }
    estimate(state, cp, &messages).or(stats_context_tokens)
}

/// Clients read the context size off the divider row until a reply follows it,
/// so serve the latest one with the current estimate. The stored row is kept.
pub(crate) fn correct_divider_usage(
    state: &AppState,
    session_id: SessionId,
    page: &mut [MessageRecord],
) {
    let Ok(Some(cp)) = state.db.latest_bot_checkpoint(&session_id) else {
        return;
    };
    let Some(shown) = divider_index(page, &cp) else {
        return;
    };
    let Ok(messages) = state.db.list_messages(&session_id) else {
        return;
    };
    if divider_index(&messages, &cp).is_none_or(|idx| has_usage_after(&messages, idx)) {
        return;
    }
    let Some(tokens) = estimate(state, &cp, &messages) else {
        return;
    };
    if let Some(usage) = page[shown].token_usage.as_mut() {
        usage.input_tokens = tokens;
        usage.context_tokens = Some(tokens);
    }
}

#[cfg(test)]
#[path = "bot_context_size_tests.rs"]
mod tests;
