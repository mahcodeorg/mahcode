//! Catch-up for RESUMED external engine conversations: the mahcode messages
//! exchanged while another model was active in the session (native turns
//! never reach the engine's own stored conversation), replayed once into the
//! engine's stdin. Mahcode's persisted history is never changed.

use chrono::{DateTime, Utc};
use mahcode_core::{Role, SessionId};

use crate::AppState;
use crate::db::MessageRecord;

/// Upper bound on replayed message text; the newest messages are kept.
pub(crate) const CATCH_UP_MAX_CHARS: usize = 40_000;

const HEADER: &str = "[mahcode: messages exchanged while another model was active in this session]";
const OMITTED: &str = "[earlier messages omitted]";
const FOOTER: &str = "[end of catch-up]";

/// Format the catch-up block for `messages` (already limited to those after
/// the engine's last sync point, oldest first). Keeps User/Assistant messages
/// with non-empty content, drops exactly one occurrence (the newest) of the
/// current user prompt, and caps the replayed text at `max_chars`, keeping
/// the newest messages. `None` when nothing remains.
pub(crate) fn catch_up_block(messages: &[MessageRecord], current_prompt: &str, max_chars: usize) -> Option<String> {
    let current = messages
        .iter()
        .rposition(|m| m.role == Role::User && m.content == current_prompt);
    let kept: Vec<String> = messages
        .iter()
        .enumerate()
        .filter(|(i, m)| Some(*i) != current && !m.content.trim().is_empty())
        .filter_map(|(_, m)| {
            let role = match m.role {
                Role::User => "User",
                Role::Assistant => "Assistant",
                Role::System | Role::Tool => return None,
            };
            Some(format!("{role}: {}\n\n", m.content.trim()))
        })
        .collect();
    if kept.is_empty() {
        return None;
    }
    let mut used = 0;
    let mut start = kept.len();
    while start > 0 && used + kept[start - 1].chars().count() <= max_chars {
        used += kept[start - 1].chars().count();
        start -= 1;
    }
    let mut block = format!("{HEADER}\n\n");
    if start > 0 {
        block.push_str(&format!("{OMITTED}\n\n"));
    }
    for entry in &kept[start..] {
        block.push_str(entry);
    }
    block.push_str(&format!("{FOOTER}\n\n"));
    Some(block)
}

/// The catch-up block for a resumed engine turn in `session_id`, from the
/// messages created after `synced_at`. `None` for legacy rows (no sync point).
pub(crate) fn resume_catch_up(
    state: &AppState,
    session_id: SessionId,
    synced_at: Option<DateTime<Utc>>,
    current_prompt: &str,
) -> Option<String> {
    let synced_at = synced_at?;
    let messages = state.db.list_messages(&session_id).ok()?;
    let missed: Vec<MessageRecord> = messages.into_iter().filter(|m| m.created_at > synced_at).collect();
    catch_up_block(&missed, current_prompt, CATCH_UP_MAX_CHARS)
}

#[cfg(test)]
#[path = "engine_catch_up_tests.rs"]
mod engine_catch_up_tests;
