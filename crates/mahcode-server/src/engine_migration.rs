//! Portable conversation context builder for external engine migrations.
//!
//! When a turn is dispatched to an external engine that has no conversation
//! for the session yet, [`portable_context`] renders a bounded, checkpoint-aware
//! summary of the prior conversation (with compact per-message tool activity)
//! so the new engine can continue seamlessly without blowing its context window.

use std::collections::HashMap;

use mahcode_agent::attribution::Senders;
use mahcode_core::{MessageId, Role, SessionId};

use crate::AppState;
use crate::db::{MessageRecord, ToolCallRecord};
use crate::dispatch::is_compaction_continuation;
use crate::engine_switch::{SwitchPlan, estimate_tokens};

const HEADER: &str = "[mahcode: this conversation started with another model. The prior conversation from this session follows so you can continue it.]";
pub(crate) const OMITTED: &str = "[earlier messages omitted]";
const FOOTER: &str = "[end of prior conversation. Respond to the user's latest message below.]";
const CHECKPOINT_PREFIX: &str = "<conversation-checkpoint>";
const CHECKPOINT_SUFFIX: &str = "</conversation-checkpoint>";
const MAX_NAMED_TOOLS: usize = 4;
const MAX_SUBJECT_CHARS: usize = 60;

/// A session transcript rendered for an engine that has never seen it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct PortableContext {
    /// The formatted block, ready to prefix the user's prompt.
    pub text: String,
    /// Messages actually included.
    pub included: usize,
    /// Messages dropped because the cap was reached.
    pub omitted: usize,
    /// True when `omitted > 0`.
    pub truncated: bool,
}

/// Render the session's prior conversation for an engine that has no
/// conversation of its own yet. `None` when there is nothing to carry.
pub(crate) fn portable_context(
    state: &AppState,
    session_id: SessionId,
    current_prompt: &str,
    max_tokens: usize,
) -> Option<PortableContext> {
    let messages = state.db.list_messages(&session_id).ok()?;
    let tool_calls = state.db.list_tool_calls(&session_id).unwrap_or_default();
    let messages = crate::engine_checkpoint::with_bot_checkpoint(state, session_id, messages);
    let senders = crate::automated_messages::senders(&state.db, session_id);
    portable_context_from_records(&messages, &tool_calls, &senders, current_prompt, max_tokens)
}

/// Pure implementation of [`portable_context`] operating on pre-loaded records.
pub(crate) fn portable_context_from_records(
    messages: &[MessageRecord],
    tool_calls: &[ToolCallRecord],
    senders: &Senders,
    current_prompt: &str,
    max_tokens: usize,
) -> Option<PortableContext> {
    let checkpoint_idx = messages
        .iter()
        .rposition(|r| r.role == Role::System && r.content.starts_with(CHECKPOINT_PREFIX));

    let (summary_block, tail) = match checkpoint_idx {
        Some(idx) => {
            let body = strip_checkpoint_markers(&messages[idx].content);
            let block = if body.is_empty() {
                None
            } else {
                Some(body.to_string())
            };
            (block, &messages[idx + 1..])
        }
        None => (None, messages),
    };

    let mut calls_by_message: HashMap<MessageId, Vec<ToolCallRecord>> = HashMap::new();
    for call in tool_calls {
        if let Some(message_id) = call.message_id {
            calls_by_message
                .entry(message_id)
                .or_default()
                .push(call.clone());
        }
    }

    let current = tail
        .iter()
        .rposition(|m| m.role == Role::User && m.content == current_prompt);

    let kept: Vec<String> = tail
        .iter()
        .enumerate()
        .filter(|(i, m)| Some(*i) != current && !is_compaction_continuation(&m.content))
        .filter_map(|(_, m)| {
            let tools = if m.role == Role::Assistant {
                calls_by_message
                    .get(&m.id)
                    .map(Vec::as_slice)
                    .unwrap_or(&[])
            } else {
                &[]
            };
            format_entry(m.role, &senders.mark(m.role, m.id, &m.content), tools)
        })
        .collect();

    if summary_block.is_none() && kept.is_empty() {
        return None;
    }

    // Everything goes as it is when it fits; only then is anything condensed.
    let whole: usize = summary_block.iter().chain(&kept).map(|part| estimate_tokens(part)).sum();
    let summary_cap = if whole <= max_tokens { usize::MAX } else { max_tokens.saturating_mul(2) };
    let render = |body: &str| crate::engine_checkpoint::summary_block(body, summary_cap);
    let mut summary_block = summary_block.map(|body| render(&body));
    let fit = |block: &Option<String>| {
        let used = block.as_deref().map_or(0, estimate_tokens);
        fit_newest(&kept, max_tokens.saturating_sub(used))
    };
    let (mut start, mut omitted) = fit(&summary_block);
    // A handoff or combine briefing is already a summary: when it would fall
    // off the replayed turns, carry it like a checkpoint.
    if summary_block.is_none()
        && let Some(briefing) = crate::engine_checkpoint::omitted_briefing(tail, &kept[start..])
    {
        summary_block = Some(render(&briefing));
        (start, omitted) = fit(&summary_block);
    }
    let included = kept.len() - start;
    let truncated = omitted > 0;

    let mut text = format!("{HEADER}\n\n");
    if let Some(summary) = summary_block {
        text.push_str(&summary);
    }
    if truncated {
        text.push_str(&format!("{OMITTED}\n\n"));
    }
    for entry in &kept[start..] {
        text.push_str(entry);
    }
    text.push_str(FOOTER);

    Some(PortableContext {
        text,
        included,
        omitted,
        truncated,
    })
}

/// Format a single `User` or `Assistant` message entry for replay, returning
/// `None` for `System`/`Tool` roles or empty trimmed content.
pub(crate) fn format_entry(
    role: Role,
    content: &str,
    tools: &[ToolCallRecord],
) -> Option<String> {
    let trimmed = content.trim();
    if trimmed.is_empty() {
        return None;
    }
    let label = match role {
        Role::User => "User",
        Role::Assistant => "Assistant",
        Role::System | Role::Tool => return None,
    };
    let mut out = format!("{label}: {trimmed}\n\n");
    if role == Role::Assistant
        && let Some(summary) = summarize_tools(tools)
    {
        out.push_str(&summary);
        out.push_str("\n\n");
    }
    Some(out)
}

/// Walk backwards from the newest entry, accumulating whole entries while their
/// estimated token count fits within `max_tokens`. Returns `(start_index, omitted_count)`.
pub(crate) fn fit_newest(entries: &[String], max_tokens: usize) -> (usize, usize) {
    let mut used = 0;
    let mut start = entries.len();
    while start > 0 && used + estimate_tokens(&entries[start - 1]) <= max_tokens {
        used += estimate_tokens(&entries[start - 1]);
        start -= 1;
    }
    (start, start)
}

fn strip_checkpoint_markers(raw: &str) -> &str {
    let stripped = raw.strip_prefix(CHECKPOINT_PREFIX).unwrap_or(raw).trim();
    stripped
        .strip_suffix(CHECKPOINT_SUFFIX)
        .unwrap_or(stripped)
        .trim()
}

fn summarize_tools(tools: &[ToolCallRecord]) -> Option<String> {
    if tools.is_empty() {
        return None;
    }
    let mut parts: Vec<String> = tools
        .iter()
        .take(MAX_NAMED_TOOLS)
        .map(format_tool_call)
        .collect();
    if tools.len() > MAX_NAMED_TOOLS {
        parts.push(format!("+{} more", tools.len() - MAX_NAMED_TOOLS));
    }
    Some(format!("[tools: {}]", parts.join(" · ")))
}

fn format_tool_call(call: &ToolCallRecord) -> String {
    let subject = extract_tool_subject(&call.arguments);
    match subject {
        Some((is_command, raw)) => {
            let clean = collapse_whitespace(&raw);
            let short = truncate_end(&clean, MAX_SUBJECT_CHARS);
            if is_command {
                format!("{} \"{short}\"", call.tool_name)
            } else {
                format!("{} {short}", call.tool_name)
            }
        }
        None => call.tool_name.clone(),
    }
}

fn extract_tool_subject(args: &serde_json::Value) -> Option<(bool, String)> {
    let obj = args.as_object()?;
    for key in ["path", "file_path", "filePath", "command", "pattern"] {
        if let Some(val) = obj.get(key).and_then(|v| v.as_str()) {
            let trimmed = val.trim();
            if !trimmed.is_empty() {
                return Some((key == "command", trimmed.to_string()));
            }
        }
    }
    None
}

fn collapse_whitespace(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn truncate_end(text: &str, max_chars: usize) -> String {
    let count = text.chars().count();
    if count <= max_chars {
        return text.to_string();
    }
    if max_chars <= 3 {
        return "...".chars().take(max_chars).collect();
    }
    let head: String = text.chars().take(max_chars - 3).collect();
    format!("{head}...")
}

/// What the switch card says.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct MigrationNotice {
    /// Engine key the session last ran on (`antigravity`, `claude_code`, `codex`, `native`).
    pub from: String,
    /// Engine key now taking over.
    pub to: String,
    /// Display label for the model now taking over, e.g. `Opus (claude-code/opus)`.
    pub to_model: Option<String>,
    /// Messages carried into the new engine.
    pub carried: usize,
    /// Older messages the new engine did not receive.
    pub omitted: usize,
    pub plan: SwitchPlan,
}

/// Display name for an engine key (`antigravity` -> `Antigravity`,
/// `claude_code` -> `Claude Code`, `codex` -> `Codex`, `native` -> `mahcode`).
pub(crate) fn engine_display(key: &str) -> &str {
    match key {
        "antigravity" => "Antigravity",
        "claude_code" => "Claude Code",
        "codex" => "Codex",
        "native" => "mahcode",
        other => other,
    }
}

/// Decide whether a turn is migrating between engines and build its notice.
pub(crate) fn migration_notice(
    last_engine: Option<&str>,
    to_engine: &str,
    to_model: Option<String>,
    carried: usize,
    omitted: usize,
    has_prior_context: bool,
    plan: SwitchPlan,
) -> Option<MigrationNotice> {
    let from = last_engine?;
    if from == to_engine || !has_prior_context {
        return None;
    }
    Some(MigrationNotice {
        from: from.to_string(),
        to: to_engine.to_string(),
        to_model,
        carried,
        omitted,
        plan,
    })
}

/// One short line, and a detail only when something was not carried as it was.
fn migration_card_text(notice: &MigrationNotice) -> (String, Vec<String>) {
    let to = engine_display(&notice.to);
    let left_out = match notice.omitted {
        1 => "1 older message left out".to_string(),
        n => format!("{n} older messages left out"),
    };
    let mut notes = Vec::new();
    let detail = if notice.plan.fresh {
        Some("started fresh".to_string())
    } else if let Some(model) = &notice.plan.summarized_by {
        notes.push(format!("Summary written by {model}."));
        Some("earlier messages summarized".to_string())
    } else if notice.plan.summary_failed {
        Some(match notice.omitted {
            0 => "summary failed".to_string(),
            _ => format!("summary failed, {left_out}"),
        })
    } else {
        (notice.omitted > 0).then_some(left_out)
    };
    if notice.omitted > 0 {
        notes.push("Older messages stay in this chat; the new model did not receive them.".to_string());
    }
    let headline = match detail {
        Some(detail) => format!("Switched to {to} · {detail}"),
        None => format!("Switched to {to}"),
    };
    (headline, notes)
}

/// Format `(args, output)` JSON payloads for a `session_migration` tool card.
pub(crate) fn migration_card_payloads(notice: &MigrationNotice) -> (serde_json::Value, String) {
    let from_name = engine_display(&notice.from);
    let to_name = engine_display(&notice.to);
    let strategy = if notice.plan.fresh {
        mahcode_core::MigrationStrategy::Fresh
    } else if notice.plan.summarized_by.is_some() {
        mahcode_core::MigrationStrategy::Summarize
    } else {
        mahcode_core::MigrationStrategy::AsIs
    };
    let (headline, notes) = migration_card_text(notice);
    // The card's one line in a client: the move, and what was not as it was.
    let note = headline.split_once(" · ").map(|(_, detail)| detail);
    let args = serde_json::json!({
        "from": from_name,
        "to": to_name,
        "model": notice.to_model,
        "note": note,
    });
    let output = serde_json::json!({
        "status": "migrated",
        "headline": headline,
        "method": if notice.plan.summarized_by.is_some() { "bridged" } else { "direct" },
        "strategy": strategy.as_str(),
        "summary_model": notice.plan.summarized_by,
        "from": from_name,
        "to": to_name,
        "model": notice.to_model,
        "carried": notice.carried,
        "omitted": notice.omitted,
        "notes": notes,
    })
    .to_string();
    (args, output)
}

/// Emit and persist a `session_migration` tool card in the session transcript.
pub(crate) fn emit_migration_card(
    state: &AppState,
    session_id: SessionId,
    notice: &MigrationNotice,
) {
    let (args, output) = migration_card_payloads(notice);
    let call_id = format!("migration-{session_id}-{}", chrono::Utc::now().timestamp_micros());
    let mut card = crate::external_turn::TurnAccum::default();
    card.tool_started(state, session_id, call_id.clone(), "session_migration".to_string(), args);
    card.tool_finished(state, session_id, call_id, "session_migration".to_string(), output, false, None);
    card.flush(state, session_id);
}

/// Register a [`mahcode_agent::CancellationToken`] for the session and, when a
/// native turn takes over from an external engine, note it in the transcript.
/// The history itself is already whole (or compacted by the switch).
pub(crate) fn start_native_turn(
    state: &AppState,
    session_record: &crate::db::SessionRecord,
    carried: usize,
    model_id: &str,
    plan: SwitchPlan,
) -> mahcode_agent::CancellationToken {
    let cancel_token = mahcode_agent::CancellationToken::new();
    let session_id = session_record.id;
    state
        .active_cancellations
        .write()
        .expect("cancellation map lock poisoned")
        .insert(session_id, cancel_token.clone());
    let to_model = Some(crate::engine_prompt::model_display_label(state, model_id));
    if let Some(notice) = migration_notice(
        session_record.last_engine.as_deref(),
        "native",
        to_model,
        carried,
        plan.left_out,
        carried > 0,
        plan,
    ) {
        emit_migration_card(state, session_id, &notice);
    }
    record_last_engine(state, session_id, "native");
    cancel_token
}

/// Best-effort recording of the engine key that most recently ran a turn. A
/// choice made for switching to it is used up.
pub(crate) fn record_last_engine(state: &AppState, session_id: SessionId, engine: &str) {
    if crate::engine_switch::pending_choice(state, session_id, engine).is_some() {
        crate::engine_switch::forget_choice(state, session_id);
    }
    if let Err(error) = state.db.set_last_engine(&session_id, engine) {
        tracing::warn!(%session_id, %engine, error = %error, "failed to record last_engine");
    }
}

#[cfg(test)]
#[path = "engine_migration_tests.rs"]
mod engine_migration_tests;
