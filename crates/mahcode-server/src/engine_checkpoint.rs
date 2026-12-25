//! Making already-summarized knowledge survive an engine migration.

use mahcode_agent::summary_guard::{
    CHECKPOINT_BUDGET_CHARS, MIN_CARRY_OVER_CHARS, baseline_from_messages, condense,
};
use mahcode_core::{Message, Role, SessionId};

use crate::AppState;
use crate::bot_compactor_split::is_bot_checkpoint_divider;
use crate::db::MessageRecord;
use crate::db_bots::BotCheckpointRecord;

const CHECKPOINT_PREFIX: &str = "<conversation-checkpoint>";

/// Rewrite `messages` so a `bot_checkpoints` summary (stored beside the
/// transcript, not in it) takes the place of the turns it covers.
pub(crate) fn with_bot_checkpoint(
    state: &AppState,
    session_id: SessionId,
    messages: Vec<MessageRecord>,
) -> Vec<MessageRecord> {
    match state.db.latest_bot_checkpoint(&session_id) {
        Ok(Some(cp)) => apply_checkpoint_record(messages, &cp),
        Ok(None) => messages,
        Err(error) => {
            tracing::warn!(%session_id, %error, "failed to load checkpoint for migration");
            messages
        }
    }
}

fn apply_checkpoint_record(
    messages: Vec<MessageRecord>,
    cp: &BotCheckpointRecord,
) -> Vec<MessageRecord> {
    let position = |id: &Option<String>| {
        id.as_deref()
            .and_then(|id| messages.iter().position(|m| m.id.to_string() == id))
    };
    // Without its divider the history was replaced since (handoff override).
    let Some(divider) = position(&cp.divider_message_id) else {
        return messages;
    };
    let is_inline =
        |m: &MessageRecord| m.role == Role::System && m.content.starts_with(CHECKPOINT_PREFIX);
    if messages[divider + 1..].iter().any(is_inline) {
        return messages;
    }
    let start = position(&cp.tail_start_message_id).unwrap_or(divider + 1);
    let mut anchor = messages[divider].clone();
    anchor.content = format!(
        "{CHECKPOINT_PREFIX}\n{}\n</conversation-checkpoint>",
        cp.summary.trim()
    );
    std::iter::once(anchor)
        .chain(
            messages
                .into_iter()
                .skip(start)
                .filter(|m| !is_inline(m) && !is_bot_checkpoint_divider(&m.content)),
        )
        .collect()
}

/// The `[Earlier conversation summary]` block of a migrated transcript. A
/// summary too large for the engine is condensed line by line, not cut.
pub(crate) fn summary_block(body: &str, max_chars: usize) -> String {
    let cap = (max_chars / 2)
        .max((CHECKPOINT_BUDGET_CHARS + MIN_CARRY_OVER_CHARS).min(max_chars.saturating_mul(3) / 4));
    if body.chars().count() > cap {
        tracing::warn!(cap, "condensing an oversized summary for engine migration");
    }
    format!(
        "[Earlier conversation summary]\n{}\n\n",
        condense(body, cap)
    )
}

/// The session's seed briefing, when none of the `replayed` entries holds it.
pub(crate) fn omitted_briefing(tail: &[MessageRecord], replayed: &[String]) -> Option<String> {
    let messages: Vec<Message> = tail
        .iter()
        .map(|m| {
            let mut message = Message::user(m.session_id, m.content.clone());
            message.role = m.role;
            message
        })
        .collect();
    let briefing = baseline_from_messages(&messages)?;
    (!replayed.iter().any(|entry| entry.contains(&briefing))).then_some(briefing)
}
