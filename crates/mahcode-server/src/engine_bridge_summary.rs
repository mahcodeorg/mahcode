//! Native-model bridge summary for truncated engine migrations.
//!
//! When [`crate::engine_migration::portable_context`] has to drop older turns
//! because the transcript exceeds [`crate::engine_migration::MIGRATION_MAX_CHARS`],
//! [`bridge_if_truncated`] summarizes those dropped turns using a native LLM
//! provider (never an external CLI engine) and splices the summary in place of
//! the `[earlier messages omitted]` marker. Callers must only invoke it for the
//! `Summarize` strategy: `AsIs` carries what fits and drops the rest without
//! any provider call. Any failure falls back cleanly to
//! the original context so a migration never fails a user turn.

use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use std::time::Duration;

use futures_util::StreamExt;
use mahcode_agent::summary_guard::with_summary_rules;
use mahcode_agent::system_prompts::BRIDGE_SUMMARY_PROMPT;
use mahcode_agent::summary_request::{
    TRUNCATED_SUMMARY, open_summary_stream, set_summary_output_limit_for,
};
use mahcode_core::{Message, SessionId};
use mahcode_provider::{CompletionRequest, LlmProvider, StreamChunk};
use tracing::warn;

use crate::AppState;
use crate::db::SessionRecord;
use crate::dispatch::{resolve_configured_model, resolve_provider_for_model};
use crate::dispatch_external::detect_external_engine;
use crate::dispatch_handoff::{HANDOFF_MODEL_PREF_KEY, MIGRATION_SUMMARY_MODEL_PREF_KEY};
use crate::engine_migration::{OMITTED, PortableContext, fit_newest};
use crate::engine_prompt::model_display_label;

/// Maximum characters of dropped transcript sent to the bridge summarizer.
pub(crate) const BRIDGE_DROPPED_MAX_CHARS: usize = 120_000;

/// Hard timeout for the bridge summary provider call.
pub(crate) const BRIDGE_SUMMARY_TIMEOUT: Duration = Duration::from_secs(90);

/// How a migrated transcript was carried across.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum MigrationMethod {
    /// The transcript fitted; turns were replayed verbatim.
    Direct,
    /// The transcript did not fit; the dropped turns were replaced by a
    /// natively generated summary.
    Bridged,
}

type SummarizeFuture = Pin<Box<dyn Future<Output = Result<String, String>> + Send>>;

/// Replace the turns `portable_context` had to drop with a native-model summary
/// of them, returning the rewritten context. Falls back to `ctx` unchanged on
/// any failure — a migration must never fail a turn.
pub(crate) async fn bridge_if_truncated(
    state: &AppState,
    session_id: SessionId,
    ctx: PortableContext,
) -> (PortableContext, MigrationMethod) {
    bridge_if_truncated_with(state, session_id, ctx, |state, model_id, req| {
        let provider = resolve_provider_for_model(state, &model_id);
        Box::pin(collect_summary_with_timeout(
            provider,
            req,
            BRIDGE_SUMMARY_TIMEOUT,
        ))
    })
    .await
}

/// Testable core of [`bridge_if_truncated`] with an injectable summarizer call.
pub(crate) async fn bridge_if_truncated_with<F>(
    state: &AppState,
    session_id: SessionId,
    mut ctx: PortableContext,
    summarize: F,
) -> (PortableContext, MigrationMethod)
where
    F: FnOnce(&AppState, String, CompletionRequest) -> SummarizeFuture,
{
    if !ctx.truncated || ctx.dropped.is_empty() {
        return (ctx, MigrationMethod::Direct);
    }

    let Some(dropped_text) = render_dropped_for_summary(&ctx.dropped, BRIDGE_DROPPED_MAX_CHARS)
    else {
        warn!(%session_id, "bridge summary skipped: dropped turns exceeded summarizer cap");
        return (ctx, MigrationMethod::Direct);
    };

    let session = state.db.get_session(&session_id).ok().flatten();
    let Some(selected_model_id) = resolve_bridge_model(state, session.as_ref()) else {
        warn!(%session_id, "bridge summary skipped: no native model available");
        return (ctx, MigrationMethod::Direct);
    };

    let normalized_model = selected_model_id
        .split_once('/')
        .map(|(_, slug)| slug.to_string())
        .unwrap_or_else(|| selected_model_id.clone());

    let mut request = CompletionRequest::new(
        normalized_model,
        vec![
            Message::system(session_id, with_summary_rules(BRIDGE_SUMMARY_PROMPT)),
            Message::user(
                session_id,
                format!(
                    "Summarize the following earlier portion of the coding session:\n\n{dropped_text}"
                ),
            ),
        ],
    );

    set_summary_output_limit_for(&mut request, &selected_model_id);

    let summary = match summarize(state, selected_model_id.clone(), request).await {
        Ok(text) => text,
        Err(reason) => {
            warn!(%session_id, model = %selected_model_id, error = %reason, "bridge summary failed; falling back to direct");
            return (ctx, MigrationMethod::Direct);
        }
    };

    let model_label = model_display_label(state, &selected_model_id);
    let Some(rewritten) = rewrite_with_summary(&ctx.text, &model_label, &summary) else {
        warn!(%session_id, "bridge summary failed: omission marker missing from portable context");
        return (ctx, MigrationMethod::Direct);
    };

    ctx.text = rewritten;
    ctx.bridge_model = Some(model_label);
    (ctx, MigrationMethod::Bridged)
}

/// Render the newest entries from `dropped` that fit within `max_chars`.
pub(crate) fn render_dropped_for_summary(dropped: &[String], max_chars: usize) -> Option<String> {
    if dropped.is_empty() {
        return None;
    }
    let (start, _) = fit_newest(dropped, max_chars);
    if start >= dropped.len() {
        return None;
    }
    let mut out = String::new();
    if start > 0 {
        warn!(omitted = start, "oldest dropped turns exceed the bridge summarizer cap");
        out.push_str("[earlier dropped messages omitted]\n\n");
    }
    for entry in &dropped[start..] {
        out.push_str(entry);
    }
    Some(out)
}

fn validate_native_summary_model(state: &AppState, candidate: &str) -> Option<String> {
    let trimmed = candidate.trim();
    if trimmed.is_empty() || is_external_model(trimmed) {
        return None;
    }
    let resolved = resolve_configured_model(state, Some(trimmed)).ok()?;
    if is_external_model(&resolved) {
        return None;
    }
    Some(resolved)
}

/// Steps 1–3 of the summarizing model resolution order:
/// 1. the session's `migration_summary_model`, if set, available, and native;
/// 2. the `MIGRATION_SUMMARY_MODEL_PREF_KEY` preference, same checks;
/// 3. the `HANDOFF_MODEL_PREF_KEY` preference, same checks.
pub(crate) fn resolve_remembered_summary_model(
    state: &AppState,
    session: Option<&SessionRecord>,
) -> Option<String> {
    if let Some(model) = session.and_then(|s| s.migration_summary_model.as_deref())
        && let Some(resolved) = validate_native_summary_model(state, model)
    {
        return Some(resolved);
    }

    for key in [MIGRATION_SUMMARY_MODEL_PREF_KEY, HANDOFF_MODEL_PREF_KEY] {
        if let Some(pref) = state.db.get_preference(key).ok().flatten()
            && let Some(resolved) = validate_native_summary_model(state, &pref)
        {
            return Some(resolved);
        }
    }

    None
}

/// Resolve a native model for bridge summarization or `Summarize` migration:
/// steps 1–3 from [`resolve_remembered_summary_model`], then step 4 (the
/// configured default model, if native), otherwise `None`.
pub(crate) fn resolve_bridge_model(
    state: &AppState,
    session: Option<&SessionRecord>,
) -> Option<String> {
    if let Some(remembered) = resolve_remembered_summary_model(state, session) {
        return Some(remembered);
    }

    let default_id = resolve_configured_model(state, None).ok()?;
    if is_external_model(&default_id) {
        return None;
    }
    Some(default_id)
}

/// Replace the first `[earlier messages omitted]` marker in `text` with the
/// labelled summary block.
pub(crate) fn rewrite_with_summary(
    text: &str,
    model_label: &str,
    summary: &str,
) -> Option<String> {
    let trimmed = summary.trim();
    if trimmed.is_empty() || !text.contains(OMITTED) {
        return None;
    }
    let block = format!(
        "[summary of the earlier part of this conversation, written by {model_label}]\n{trimmed}\n[end of summary]"
    );
    Some(text.replacen(OMITTED, &block, 1))
}

/// Invoke `provider.stream` and collect the full text response under `timeout`.
pub(crate) async fn collect_summary_with_timeout(
    provider: Arc<dyn LlmProvider>,
    mut request: CompletionRequest,
    timeout: Duration,
) -> Result<String, String> {
    tokio::time::timeout(timeout, async move {
        let mut stream = open_summary_stream(provider.as_ref(), &mut request)
            .await
            .map_err(|err| format!("bridge summary provider error: {err}"))?;
        let mut buf = String::new();
        while let Some(chunk) = stream.next().await {
            match chunk {
                Ok(chunk) if chunk.is_truncation() => return Err(TRUNCATED_SUMMARY.to_string()),
                Ok(StreamChunk::Content(delta)) => buf.push_str(&delta),
                Ok(StreamChunk::Done(_)) => break,
                Ok(_) => {}
                Err(err) => return Err(format!("bridge summary stream failed: {err}")),
            }
        }
        let trimmed = buf.trim().to_string();
        if trimmed.is_empty() {
            return Err("bridge summary provider returned an empty response".to_string());
        }
        Ok(trimmed)
    })
    .await
    .map_err(|_| format!("bridge summary provider timed out after {}s", timeout.as_secs()))?
}

fn is_external_model(model_id: &str) -> bool {
    detect_external_engine(Some(model_id), "coder", None).is_some()
}

#[cfg(test)]
#[path = "engine_bridge_summary_tests.rs"]
mod engine_bridge_summary_tests;
