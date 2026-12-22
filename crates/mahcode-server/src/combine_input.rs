//! What one source session contributes to a combine job.
//!
//! Unlike the memory-reflection digest, nothing here is cut: knowledge that was
//! already summarized (a combine or handoff briefing, a compaction checkpoint)
//! is kept whole, and the rest of the transcript is split into chunks that are
//! each summarized. All text is secret-redacted.

use mahcode_agent::summary_guard::{COMBINE_SEED_PREFIX, HANDOFF_SEED_PREFIX};
use mahcode_core::{Role, SessionId};

use crate::bot_compactor_split::is_bot_checkpoint_divider;
use crate::db::{Database, MessageRecord};
use crate::dispatch::is_compaction_continuation;
use crate::error::ServerError;
use crate::reflection::digest::{format_tool_call, redact_secrets};

/// Largest transcript piece sent to one per-session summarizer call (~25k tokens).
pub(crate) const COMBINE_CHUNK_MAX_CHARS: usize = 100_000;

pub(crate) const BRIEFING_OPEN: &str = "<existing-briefing>";
pub(crate) const BRIEFING_CLOSE: &str = "</existing-briefing>";
const CONVERSATION_CHECKPOINT_OPEN: &str = "<conversation-checkpoint>";
const CONVERSATION_CHECKPOINT_CLOSE: &str = "</conversation-checkpoint>";

/// One source session, split into existing knowledge and unsummarized turns.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct CombineSource {
    /// Labelled briefing / checkpoint blocks, each in `<existing-briefing>`.
    pub briefing: Vec<String>,
    /// Transcript chunks after the briefing (the whole session without one).
    pub chunks: Vec<String>,
}

/// Remove stray briefing tags so blocks can never nest.
pub(crate) fn strip_briefing_tags(text: &str) -> String {
    text.replace(BRIEFING_OPEN, "")
        .replace(BRIEFING_CLOSE, "")
        .trim()
        .to_string()
}

pub(crate) fn briefing_block(label: &str, body: &str) -> String {
    format!(
        "{BRIEFING_OPEN}\n[{label}]\n{}\n{BRIEFING_CLOSE}",
        strip_briefing_tags(&redact_secrets(body))
    )
}

/// The `<existing-briefing>` bodies inside `text`.
pub(crate) fn briefing_bodies(text: &str) -> Vec<&str> {
    text.split(BRIEFING_OPEN)
        .skip(1)
        .filter_map(|rest| rest.split_once(BRIEFING_CLOSE))
        .map(|(body, _)| body.trim())
        .collect()
}

/// Index of the briefing message seeded by an earlier combine or a handoff.
fn seed_briefing_index(messages: &[MessageRecord], is_combine_target: bool) -> Option<usize> {
    let seed = messages.iter().position(|m| m.role == Role::User)?;
    let content = &messages[seed].content;
    let seeded = is_combine_target
        || content.starts_with(COMBINE_SEED_PREFIX)
        || content.starts_with(HANDOFF_SEED_PREFIX);
    if !seeded {
        return None;
    }
    messages[seed + 1..]
        .iter()
        .position(|m| m.role == Role::Assistant && !m.content.trim().is_empty())
        .map(|offset| seed + 1 + offset)
}

struct Checkpoint {
    body: String,
    /// First message not covered by the checkpoint.
    resume_at: usize,
}

/// The newest compaction checkpoint, whether stored in `bot_checkpoints` or as
/// a `<conversation-checkpoint>` message.
fn latest_checkpoint(
    db: &Database,
    session_id: SessionId,
    messages: &[MessageRecord],
) -> Result<Option<Checkpoint>, ServerError> {
    let inline = messages.iter().rposition(|m| {
        m.role == Role::System && m.content.starts_with(CONVERSATION_CHECKPOINT_OPEN)
    });
    let inline_checkpoint = |idx: usize| {
        let body = messages[idx]
            .content
            .trim_start_matches(CONVERSATION_CHECKPOINT_OPEN)
            .trim_end_matches(CONVERSATION_CHECKPOINT_CLOSE);
        Checkpoint {
            body: body.trim().to_string(),
            resume_at: idx + 1,
        }
    };
    let Some(cp) = db.latest_bot_checkpoint(&session_id)? else {
        return Ok(inline.map(inline_checkpoint));
    };
    let position = |id: &Option<String>| {
        id.as_deref()
            .and_then(|id| messages.iter().position(|m| m.id.to_string() == id))
    };
    let divider = position(&cp.divider_message_id);
    if let Some(idx) = inline
        && divider.is_none_or(|d| idx > d)
    {
        return Ok(Some(inline_checkpoint(idx)));
    }
    let resume_at = position(&cp.tail_start_message_id)
        .or_else(|| divider.map(|d| d + 1))
        .unwrap_or(0);
    Ok(Some(Checkpoint {
        body: cp.summary,
        resume_at,
    }))
}

fn transcript_entry(message: &MessageRecord) -> Option<String> {
    let content = message.content.trim();
    if is_bot_checkpoint_divider(content) || is_compaction_continuation(content) {
        return None;
    }
    let mut block = match message.role {
        Role::System | Role::Tool => return None,
        Role::User if content.is_empty() => return None,
        Role::User => format!("USER: {content}"),
        Role::Assistant if content.is_empty() => String::new(),
        Role::Assistant => format!("ASSISTANT: {content}"),
    };
    for call in &message.tool_calls {
        if !block.is_empty() {
            block.push('\n');
        }
        block.push_str(&format_tool_call(call));
    }
    (!block.is_empty()).then(|| redact_secrets(&block))
}

/// Pack whole entries into chunks of at most `max_chars`; an entry that is
/// longer on its own is split across chunks, never cut.
pub(crate) fn chunk_entries(entries: &[String], max_chars: usize) -> Vec<String> {
    let mut chunks = Vec::new();
    let mut current = String::new();
    let mut used = 0usize;
    for entry in entries {
        let mut rest = entry.as_str();
        while !rest.is_empty() {
            let count = rest.chars().count();
            let separator = if current.is_empty() { 0 } else { 2 };
            if used + separator + count <= max_chars {
                if separator > 0 {
                    current.push_str("\n\n");
                }
                current.push_str(rest);
                used += separator + count;
                break;
            }
            if !current.is_empty() {
                chunks.push(std::mem::take(&mut current));
                used = 0;
                continue;
            }
            let end = rest
                .char_indices()
                .nth(max_chars.max(1))
                .map_or(rest.len(), |(idx, _)| idx);
            chunks.push(rest[..end].to_string());
            rest = &rest[end..];
        }
    }
    if !current.is_empty() {
        chunks.push(current);
    }
    chunks
}

/// Load everything session `session_id` has to contribute.
pub(crate) fn load_combine_source(
    db: &Database,
    session_id: SessionId,
) -> Result<CombineSource, ServerError> {
    db.get_session(&session_id)?
        .ok_or_else(|| ServerError::NotFoundSession(session_id.to_string()))?;
    let messages = db.list_messages(&session_id)?;
    let seed = seed_briefing_index(&messages, db.is_combine_target(&session_id)?);
    let checkpoint = latest_checkpoint(db, session_id, &messages)?;

    let mut briefing = Vec::new();
    if let Some(idx) = seed {
        briefing.push(briefing_block(
            "Briefing this session started from",
            &messages[idx].content,
        ));
    }
    let mut start = seed.map_or(0, |idx| idx + 1);
    if let Some(checkpoint) = checkpoint {
        briefing.push(briefing_block(
            "Latest compaction checkpoint",
            &checkpoint.body,
        ));
        start = start.max(checkpoint.resume_at);
    }

    let entries: Vec<String> = messages[start.min(messages.len())..]
        .iter()
        .filter_map(transcript_entry)
        .collect();
    Ok(CombineSource {
        briefing,
        chunks: chunk_entries(&entries, COMBINE_CHUNK_MAX_CHARS),
    })
}

#[cfg(test)]
#[path = "combine_input_tests.rs"]
mod combine_input_tests;
