//! Pure split-tail, token-estimation, and formatting helpers for the generic
//! bot rolling compactor.

use mahcode_core::tool_deferral::strip_tool_schemas;
use mahcode_core::{Message, MessageId, Role, SessionId};

/// Prefix marking visual compaction divider rows persisted to `messages`.
///
/// Future compactions and history builders skip messages starting with this
/// prefix while keeping them in SQLite for UI rendering.
pub const BOT_CHECKPOINT_DIVIDER_PREFIX: &str = "[mahcode:bot-checkpoint]";

/// Maximum estimated tokens retained verbatim in the protected recent tail.
///
/// The very last complete user turn is always preserved verbatim even if it
/// exceeds this ceiling.
pub const MAX_TAIL_ESTIMATED_TOKENS: usize = 30_000;

/// Minimum and maximum allowed values for `keep_recent_turns`.
const MIN_KEEP_RECENT_TURNS: usize = 1;
const MAX_KEEP_RECENT_TURNS: usize = 20;

/// Default high-signal compaction prompt used when a bot does not define its
/// own `compactor_prompt`.
pub const DEFAULT_BOT_COMPACTION_PROMPT: &str = "\
You are compacting older conversation history for a persistent manager bot.
Produce a tight, high-signal Markdown checkpoint so the bot can resume immediately without losing concrete facts.

Include these sections (keep each concise; omit empty sections):
### Active Goals & Current State
Current objective, phase, and exact status (done / running / blocked / waiting).
### Recent Actions Timeline
Concise bullet timeline of exact recent actions (commands run, commits, merges, deploys, failures, workers started/stopped/finished) with observed outcomes — include these even though the last `keep_recent_turns` messages remain verbatim.
### Identifiers & Managed Workers
Exact concrete identifiers: worker/session IDs & titles, file paths, commit SHAs, branch/workspace names, ports/URLs, config keys, and versions.
### Decisions, Preferences & Constraints
Explicit user decisions, standing preferences, scope boundaries, and hard constraints.
### Open Questions, Blockers & Follow-ups
Unresolved issues, pending reviews/approvals, and concrete next actions.

Rules:
- Do NOT drop concrete facts into vague prose — preserve exact names, IDs, SHAs, paths, and numbers.
- Omit boilerplate, greetings, redundant tool chatter, and verbose raw logs.
- Do NOT duplicate the recent conversation tail verbatim.
- Do NOT invent facts or call tools; return only the compacted summary text.";

/// Output of [`split_messages_preserving_tail`].
#[derive(Debug, Clone)]
pub struct SplitResult {
    /// Older messages eligible to be summarized into the next checkpoint.
    pub older: Vec<Message>,
    /// Recent complete turns preserved verbatim after the checkpoint.
    pub tail: Vec<Message>,
    /// Identifier of the first message in `tail`, if non-empty.
    pub tail_start_message_id: Option<MessageId>,
    /// Number of complete user turns preserved in `tail`.
    pub kept_turns: usize,
}

/// Returns `true` when `content` is a persisted bot compaction divider row.
pub fn is_bot_checkpoint_divider(content: &str) -> bool {
    content.starts_with(BOT_CHECKPOINT_DIVIDER_PREFIX)
}

/// Rough token estimate (`chars / 4`) for a single message including tool metadata.
pub fn estimate_message_tokens(msg: &Message) -> usize {
    let mut chars = msg.content.chars().count();
    if let Some(thinking) = &msg.thinking {
        chars += thinking.chars().count();
    }
    for call in &msg.tool_calls {
        chars += call.name.chars().count();
        chars += call.arguments.to_string().chars().count();
    }
    for result in &msg.tool_results {
        chars += result.output.chars().count();
    }
    chars / 4
}

/// Split session messages into an older slice to summarize and a lossless tail.
///
/// - Starts from `prev_tail_start_id` when provided and found in `messages`.
/// - Skips any visual divider row starting with [`BOT_CHECKPOINT_DIVIDER_PREFIX`].
/// - Walks backward to keep up to `keep_recent_turns` (clamped to `1..=20`)
///   complete turns starting strictly on [`Role::User`] boundaries, so tool
///   calls and their results are never split across the checkpoint cut.
/// - Enforces [`MAX_TAIL_ESTIMATED_TOKENS`] while always preserving at least
///   the very last complete user turn verbatim.
/// - If there are no older messages before the protected tail, `older` is empty.
pub fn split_messages_preserving_tail(
    messages: &[Message],
    prev_tail_start_id: Option<&str>,
    keep_recent_turns: usize,
) -> SplitResult {
    let keep_turns = keep_recent_turns.clamp(MIN_KEEP_RECENT_TURNS, MAX_KEEP_RECENT_TURNS);

    let start_idx = prev_tail_start_id
        .and_then(|id| messages.iter().position(|m| m.id.to_string() == id))
        .unwrap_or(0);

    let eligible: Vec<&Message> = messages[start_idx..]
        .iter()
        .filter(|m| !is_bot_checkpoint_divider(&m.content))
        .collect();

    if eligible.is_empty() {
        return SplitResult {
            older: Vec::new(),
            tail: Vec::new(),
            tail_start_message_id: None,
            kept_turns: 0,
        };
    }

    let user_boundaries: Vec<usize> = eligible
        .iter()
        .enumerate()
        .filter_map(|(idx, m)| (m.role == Role::User).then_some(idx))
        .collect();

    if user_boundaries.is_empty() {
        let tail: Vec<Message> = eligible.into_iter().cloned().collect();
        let tail_start_message_id = tail.first().map(|m| m.id);
        return SplitResult {
            older: Vec::new(),
            tail,
            tail_start_message_id,
            kept_turns: 0,
        };
    }

    let mut tail_start = *user_boundaries.last().expect("non-empty boundaries");
    let mut kept_turns = 1usize;
    let mut tail_tokens: usize = eligible[tail_start..]
        .iter()
        .map(|m| estimate_message_tokens(m))
        .sum();

    let mut turn_end = tail_start;
    for &boundary in user_boundaries[..user_boundaries.len() - 1].iter().rev() {
        if kept_turns >= keep_turns {
            break;
        }
        let turn_tokens: usize = eligible[boundary..turn_end]
            .iter()
            .map(|m| estimate_message_tokens(m))
            .sum();
        if tail_tokens.saturating_add(turn_tokens) > MAX_TAIL_ESTIMATED_TOKENS {
            break;
        }
        tail_tokens = tail_tokens.saturating_add(turn_tokens);
        tail_start = boundary;
        turn_end = boundary;
        kept_turns += 1;
    }

    let older: Vec<Message> = eligible[..tail_start].iter().copied().cloned().collect();
    let tail: Vec<Message> = eligible[tail_start..].iter().copied().cloned().collect();
    let tail_start_message_id = tail.first().map(|m| m.id);

    SplitResult {
        older,
        tail,
        tail_start_message_id,
        kept_turns,
    }
}

/// Format a slice of messages as a readable verbatim transcript block, skipping
/// compaction divider rows.
pub fn format_transcript_for_prompt(messages: &[Message]) -> String {
    let mut blocks = Vec::with_capacity(messages.len());
    for msg in messages {
        if is_bot_checkpoint_divider(&msg.content) {
            continue;
        }
        let role = match msg.role {
            Role::User => "User",
            Role::Assistant => "Assistant",
            Role::System => "System",
            Role::Tool => "Tool",
        };
        let mut parts = Vec::new();
        let content = strip_tool_schemas(&msg.content);
        let trimmed = content.trim();
        let has_tool_results = msg.role == Role::Tool && !msg.tool_results.is_empty();
        if !trimmed.is_empty() && !has_tool_results {
            parts.push(format!("{role}: {trimmed}"));
        } else if msg.role == Role::Assistant && !msg.tool_calls.is_empty() {
            parts.push(format!("{role}:"));
        }
        for call in &msg.tool_calls {
            parts.push(format!("[tool call: {}({})]", call.name, call.arguments));
        }
        for res in &msg.tool_results {
            let status = if res.is_error { "error" } else { "ok" };
            parts.push(format!("[tool result ({status}): {}]", strip_tool_schemas(&res.output).trim()));
        }
        if !parts.is_empty() {
            blocks.push(parts.join("\n"));
        }
    }
    blocks.join("\n\n")
}

/// Replace the compacted prefix of a native session history with a single
/// `<compacted-history>` system anchor while preserving the verbatim tail from
/// `tail_start_message_id` onward and skipping visual divider rows.
pub fn build_native_checkpoint_history(
    session_id: SessionId,
    summary: &str,
    tail_start_message_id: Option<&str>,
    history: Vec<Message>,
) -> Vec<Message> {
    let start_idx = tail_start_message_id
        .and_then(|id| history.iter().position(|m| m.id.to_string() == id))
        .unwrap_or(0);

    let mut out = Vec::with_capacity(history.len().saturating_sub(start_idx) + 1);
    out.push(Message::system(
        session_id,
        format!("<compacted-history>\n{}\n</compacted-history>", summary.trim()),
    ));
    for msg in history.into_iter().skip(start_idx) {
        if !is_bot_checkpoint_divider(&msg.content) {
            out.push(msg);
        }
    }
    out
}

/// Estimate prompt tokens after compaction: the `<compacted-history>` anchor
/// plus all kept verbatim tail messages.
pub fn estimate_post_compaction_tokens(summary: &str, tail: &[Message]) -> usize {
    let anchor_tokens = format!(
        "<compacted-history>\n{}\n</compacted-history>",
        summary.trim()
    )
    .chars()
    .count()
        / 4;
    let tail_tokens: usize = tail.iter().map(estimate_message_tokens).sum();
    anchor_tokens.saturating_add(tail_tokens)
}

/// Format the one-time external CLI seed block carrying the compacted summary
/// and the verbatim recent transcript.
pub fn format_external_seed_block(summary: &str, tail_messages: &[Message]) -> String {
    let tail_text = format_transcript_for_prompt(tail_messages);
    if tail_text.is_empty() {
        format!("<compacted-history>\n{}\n</compacted-history>", summary.trim())
    } else {
        format!(
            "<compacted-history>\n{}\n</compacted-history>\n\n<recent-transcript>\n{tail_text}\n</recent-transcript>",
            summary.trim()
        )
    }
}
