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

/// Upper bound on a migrated transcript; the newest messages are kept.
pub(crate) const MIGRATION_MAX_CHARS: usize = 60_000;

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
    /// Formatted entries that were dropped because the cap was reached (oldest first).
    pub dropped: Vec<String>,
    /// Display label of the native model that summarized `dropped`, when bridged.
    pub bridge_model: Option<String>,
}

/// Render the session's prior conversation for an engine that has no
/// conversation of its own yet. `None` when there is nothing to carry.
pub(crate) fn portable_context(
    state: &AppState,
    session_id: SessionId,
    current_prompt: &str,
    max_chars: usize,
) -> Option<PortableContext> {
    let messages = state.db.list_messages(&session_id).ok()?;
    let tool_calls = state.db.list_tool_calls(&session_id).unwrap_or_default();
    let messages = crate::engine_checkpoint::with_bot_checkpoint(state, session_id, messages);
    let senders = crate::automated_messages::senders(&state.db, session_id);
    portable_context_from_records(&messages, &tool_calls, &senders, current_prompt, max_chars)
}

/// Pure implementation of [`portable_context`] operating on pre-loaded records.
pub(crate) fn portable_context_from_records(
    messages: &[MessageRecord],
    tool_calls: &[ToolCallRecord],
    senders: &Senders,
    current_prompt: &str,
    max_chars: usize,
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
                Some(crate::engine_checkpoint::summary_block(body, max_chars))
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

    let mut summary_block = summary_block;
    let fit = |block: &Option<String>| {
        let used = block.as_ref().map_or(0, |s| s.chars().count());
        fit_newest(&kept, max_chars.saturating_sub(used))
    };
    let (mut start, mut omitted) = fit(&summary_block);
    // A handoff or combine briefing is already a summary: when it would fall
    // off the replayed turns, carry it like a checkpoint.
    if summary_block.is_none()
        && let Some(briefing) = crate::engine_checkpoint::omitted_briefing(tail, &kept[start..])
    {
        summary_block = Some(crate::engine_checkpoint::summary_block(&briefing, max_chars));
        (start, omitted) = fit(&summary_block);
    }
    let included = kept.len() - start;
    let truncated = omitted > 0;
    let dropped = kept[..start].to_vec();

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
        dropped,
        bridge_model: None,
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
/// total character count fits within `max_chars`. Returns `(start_index, omitted_count)`.
pub(crate) fn fit_newest(entries: &[String], max_chars: usize) -> (usize, usize) {
    let mut used = 0;
    let mut start = entries.len();
    while start > 0 && used + entries[start - 1].chars().count() <= max_chars {
        used += entries[start - 1].chars().count();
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

/// Human-facing description of a session moving between engines.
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
    /// Messages dropped because the transcript did not fit.
    pub omitted: usize,
    /// Whether the dropped turns were left out (`Direct`) or summarized (`Bridged`).
    pub method: crate::engine_bridge_summary::MigrationMethod,
    /// Display label of the native model that generated the bridge summary, if any.
    pub bridge_model: Option<String>,
    /// Strategy chosen for this migration (`as_is`, `summarize`, `fresh`).
    pub strategy: mahcode_core::MigrationStrategy,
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
#[allow(clippy::too_many_arguments)]
pub(crate) fn migration_notice(
    last_engine: Option<&str>,
    to_engine: &str,
    to_model: Option<String>,
    carried: usize,
    omitted: usize,
    has_prior_context: bool,
    method: crate::engine_bridge_summary::MigrationMethod,
    bridge_model: Option<String>,
    strategy: mahcode_core::MigrationStrategy,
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
        method,
        bridge_model,
        strategy,
    })
}

/// Format `(args, output)` JSON payloads for a `session_migration` tool card.
pub(crate) fn migration_card_payloads(notice: &MigrationNotice) -> (serde_json::Value, String) {
    let from_name = engine_display(&notice.from);
    let to_name = engine_display(&notice.to);
    let method_str = match notice.method {
        crate::engine_bridge_summary::MigrationMethod::Direct => "direct",
        crate::engine_bridge_summary::MigrationMethod::Bridged => "bridged",
    };
    let args = serde_json::json!({
        "from": from_name,
        "to": to_name,
        "model": notice.to_model,
    });
    let mut notes = vec![
        "The previous engine's own conversation state (its todo list, running subagents and open tool calls) stays behind.".to_string(),
    ];
    if notice.strategy == mahcode_core::MigrationStrategy::Fresh {
        notes.push(
            "The prior conversation was intentionally not carried over (fresh start).".to_string(),
        );
    } else if notice.strategy == mahcode_core::MigrationStrategy::Summarize {
        let by = notice
            .bridge_model
            .as_deref()
            .map(|m| format!(" by {m}"))
            .unwrap_or_default();
        notes.push(format!(
            "The prior conversation was summarized{by} before migrating."
        ));
    } else if notice.method == crate::engine_bridge_summary::MigrationMethod::Bridged {
        let by = notice
            .bridge_model
            .as_deref()
            .map(|m| format!(" by {m}"))
            .unwrap_or_default();
        notes.push(format!(
            "The earlier part of the conversation ({} older messages) was summarized{by} instead of being dropped.",
            notice.omitted
        ));
    } else if notice.omitted > 0 {
        notes.push(format!(
            "{} older messages did not fit and were left out; a summary of the earlier conversation is included when one exists.",
            notice.omitted
        ));
    }
    let headline = crate::migration_state::migration_headline(
        notice.strategy,
        notice.bridge_model.as_deref(),
        from_name,
        to_name,
    );
    let output = serde_json::json!({
        "status": "migrated",
        "headline": headline,
        "method": method_str,
        "strategy": notice.strategy.as_str(),
        "summary_model": notice.bridge_model,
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

/// Emit a migration card when a native turn takes over from an external engine,
/// summarizing the session in-place via `handoff_session(..., override_current: true)`
/// when the session's strategy is `Summarize`. Returns `false` if cancelled
/// mid-migration.
pub(crate) async fn prepare_native_migration(
    state: &AppState,
    session_record: &crate::db::SessionRecord,
    history: &mut Vec<mahcode_core::Message>,
    user_content: &str,
    model_id: &str,
    cancel_token: &mahcode_agent::CancellationToken,
) -> bool {
    let Some(from_key) = session_record
        .last_engine
        .as_deref()
        .filter(|from| *from != "native")
    else {
        return true;
    };
    if history.is_empty() {
        return true;
    }
    let requested = session_record
        .migration_strategy
        .as_deref()
        .and_then(|s| s.parse::<mahcode_core::MigrationStrategy>().ok())
        .unwrap_or_default();
    let summary_model_id = if requested == mahcode_core::MigrationStrategy::Summarize {
        crate::engine_bridge_summary::resolve_bridge_model(state, Some(session_record))
    } else {
        None
    };
    let preview_summary_label = summary_model_id
        .as_deref()
        .map(|id| crate::engine_prompt::model_display_label(state, id));
    let from_name = engine_display(from_key);
    let to_name = engine_display("native");
    let to_model = Some(crate::engine_prompt::model_display_label(state, model_id));
    let headline = crate::migration_state::migration_headline(
        requested,
        preview_summary_label.as_deref(),
        from_name,
        to_name,
    );
    let guard = crate::migration_state::MigrationGuard::start(
        state.clone(),
        session_record.id,
        crate::migration_state::ActiveMigration {
            from: from_name.to_string(),
            from_key: from_key.to_string(),
            to: to_name.to_string(),
            to_key: "native".to_string(),
            model: to_model,
            strategy: requested.as_str().to_string(),
            summary_model: preview_summary_label,
            headline,
        },
    );
    let (effective, summary_model) = match requested {
        mahcode_core::MigrationStrategy::AsIs => (mahcode_core::MigrationStrategy::AsIs, None),
        mahcode_core::MigrationStrategy::Summarize => {
            if let Some(summary_model_id) = summary_model_id {
                let handoff = tokio::select! {
                    _ = cancel_token.cancelled() => {
                        drop(guard);
                        return false;
                    }
                    res = crate::dispatch_handoff::handoff_session(
                        state,
                        session_record.id,
                        Some(summary_model_id),
                        true,
                        true,
                    ) => res,
                };
                match handoff {
                    Ok(resp) => {
                        *history = crate::dispatch::load_session_history(&state.db, &session_record.id)
                            .unwrap_or_default();
                        let _ = state.db.insert_message(&mahcode_core::Message::user(
                            session_record.id,
                            user_content,
                        ));
                        let label = crate::engine_prompt::model_display_label(state, &resp.model);
                        (mahcode_core::MigrationStrategy::Summarize, Some(label))
                    }
                    Err(error) => {
                        tracing::warn!(
                            session_id = %session_record.id,
                            error = %error,
                            "native migration handoff failed; falling back to as_is"
                        );
                        (mahcode_core::MigrationStrategy::AsIs, None)
                    }
                }
            } else {
                tracing::warn!(
                    session_id = %session_record.id,
                    "native migration summarize skipped: no native summarizing model available; falling back to as_is"
                );
                (mahcode_core::MigrationStrategy::AsIs, None)
            }
        }
        mahcode_core::MigrationStrategy::Fresh => {
            // Native Fresh falls back to AsIs: handoff/compaction has no empty-checkpoint
            // primitive and we do not invent a new transcript-hiding mechanism.
            tracing::warn!(
                session_id = %session_record.id,
                "fresh migration strategy is not supported for native targets; falling back to as_is"
            );
            (mahcode_core::MigrationStrategy::AsIs, None)
        }
    };
    maybe_emit_native_migration(
        state,
        session_record,
        history.len(),
        model_id,
        effective,
        summary_model,
    );
    // Record native before finishing the migration guard so mid-turn follow-ups
    // never re-trigger migration preview for the previous engine.
    record_last_engine(state, session_record.id, "native");
    guard.finish(history.len(), 0, "direct");
    true
}

/// Register a [`mahcode_agent::CancellationToken`] for `session_id`, run
/// [`prepare_native_migration`], and settle the session as `Idle`/`cancelled`
/// if cancelled mid-migration (returning `None`).
pub(crate) async fn prepare_native_migration_or_cancel(
    state: &AppState,
    session_record: &crate::db::SessionRecord,
    history: &mut Vec<mahcode_core::Message>,
    user_content: &str,
    model_id: &str,
) -> Option<mahcode_agent::CancellationToken> {
    let cancel_token = mahcode_agent::CancellationToken::new();
    let session_id = session_record.id;
    state
        .active_cancellations
        .write()
        .expect("cancellation map lock poisoned")
        .insert(session_id, cancel_token.clone());
    if prepare_native_migration(state, session_record, history, user_content, model_id, &cancel_token).await {
        record_last_engine(state, session_id, "native");
        return Some(cancel_token);
    }
    let _ = state.db.finish_session_run(&session_id, mahcode_core::SessionStatus::Idle, "cancelled");
    let _ = state.event_bus.publish(mahcode_core::SystemEvent::SessionStatusChanged {
        session_id,
        status: mahcode_core::SessionStatus::Idle,
    });
    state
        .active_cancellations
        .write()
        .expect("cancellation map lock poisoned")
        .remove(&session_id);
    None
}

/// Emit a migration card when a native turn takes over from an external engine.
pub(crate) fn maybe_emit_native_migration(
    state: &AppState,
    session_record: &crate::db::SessionRecord,
    carried: usize,
    model_id: &str,
    strategy: mahcode_core::MigrationStrategy,
    summary_model: Option<String>,
) {
    let has_messages = carried > 0 && state.db.session_has_messages(&session_record.id).unwrap_or(false);
    let to_model = Some(crate::engine_prompt::model_display_label(state, model_id));
    if let Some(notice) = migration_notice(
        session_record.last_engine.as_deref(),
        "native",
        to_model,
        carried,
        0,
        has_messages,
        crate::engine_bridge_summary::MigrationMethod::Direct,
        summary_model,
        strategy,
    ) {
        emit_migration_card(state, session_record.id, &notice);
    }
}

/// Best-effort recording of the engine key that most recently ran a turn.
pub(crate) fn record_last_engine(state: &AppState, session_id: SessionId, engine: &str) {
    if let Err(error) = state.db.set_last_engine(&session_id, engine) {
        tracing::warn!(%session_id, %engine, error = %error, "failed to record last_engine");
    }
}

#[cfg(test)]
#[path = "engine_migration_tests.rs"]
mod engine_migration_tests;
