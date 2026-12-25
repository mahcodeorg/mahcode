//! Catch-up for RESUMED external engine conversations: the mahcode messages
//! exchanged while another model was active in the session (native turns
//! never reach the engine's own stored conversation), replayed once into the
//! engine's stdin. Mahcode's persisted history is never changed.

use chrono::{DateTime, Utc};
use mahcode_agent::attribution::Senders;
use mahcode_core::{Role, SessionId};

use crate::AppState;
use crate::db::MessageRecord;
use crate::engine_migration::{fit_newest, format_entry};
use crate::engine_switch::estimate_tokens;

const HEADER: &str = "[mahcode: messages exchanged while another model was active in this session]";
const OMITTED: &str = "[earlier messages omitted]";
const FOOTER: &str = "[end of catch-up]";

/// The messages a resumed conversation missed, ready to prefix its prompt.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct CatchUp {
    pub text: String,
    /// Messages in `text`.
    pub included: usize,
    /// Older messages that did not fit.
    pub omitted: usize,
}

/// Format the catch-up block for `messages` (already limited to those after
/// the engine's last sync point, oldest first). Keeps User/Assistant messages
/// with non-empty content, drops exactly one occurrence (the newest) of the
/// current user prompt, and keeps the newest messages within `max_tokens`.
/// `None` when nothing remains.
pub(crate) fn catch_up_block(
    messages: &[MessageRecord],
    senders: &Senders,
    current_prompt: &str,
    max_tokens: usize,
) -> Option<CatchUp> {
    let current = messages
        .iter()
        .rposition(|m| m.role == Role::User && m.content == current_prompt);
    let kept: Vec<String> = messages
        .iter()
        .enumerate()
        .filter(|(i, _)| Some(*i) != current)
        .filter_map(|(_, m)| format_entry(m.role, &senders.mark(m.role, m.id, &m.content), &[]))
        .collect();
    if kept.is_empty() {
        return None;
    }
    let (start, omitted) = fit_newest(&kept, max_tokens);
    let mut text = format!("{HEADER}\n\n");
    if start > 0 {
        text.push_str(&format!("{OMITTED}\n\n"));
    }
    for entry in &kept[start..] {
        text.push_str(entry);
    }
    text.push_str(&format!("{FOOTER}\n\n"));
    Some(CatchUp { text, included: kept.len() - start, omitted })
}

/// The catch-up block for a resumed engine turn in `session_id`, from the
/// messages created after `synced_at`. When they do not fit and were compacted
/// meanwhile, the summary stands for the older ones. `None` for legacy rows (no
/// sync point).
pub(crate) fn resume_catch_up(
    state: &AppState,
    session_id: SessionId,
    synced_at: Option<DateTime<Utc>>,
    current_prompt: &str,
    max_tokens: usize,
) -> Option<CatchUp> {
    let synced_at = synced_at?;
    let messages = state.db.list_messages(&session_id).ok()?;
    let missed: Vec<MessageRecord> = messages.into_iter().filter(|m| m.created_at > synced_at).collect();
    let senders = crate::automated_messages::senders(&state.db, session_id);
    let block = catch_up_block(&missed, &senders, current_prompt, max_tokens)?;
    let checkpoint = missed
        .iter()
        .rposition(|m| m.role == Role::System && m.content.starts_with("<conversation-checkpoint>"));
    let Some(at) = checkpoint.filter(|_| block.omitted > 0) else {
        return Some(block);
    };
    let summary = crate::engine_checkpoint::summary_block(&missed[at].content, max_tokens);
    let room = max_tokens.saturating_sub(estimate_tokens(&summary));
    let Some(mut tail) = catch_up_block(&missed[at + 1..], &senders, current_prompt, room) else {
        return Some(block);
    };
    tail.text = tail.text.replacen(HEADER, &format!("{HEADER}\n\n{summary}"), 1);
    Some(tail)
}

#[cfg(test)]
#[path = "engine_catch_up_tests.rs"]
mod engine_catch_up_tests;
