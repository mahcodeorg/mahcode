//! Output room for summarizer requests. Chat turns are not affected.

use mahcode_core::{EventBus, SessionId, SystemEvent};
use crate::utility::RetryNotice;
use mahcode_provider::{
    BoxStreamChunk, CompletionRequest, LlmProvider, ProviderError, lookup_model_metadata,
};

/// Output tokens a summarizer asks for: a 20k-token combined briefing, the
/// largest summary, plus room for reasoning tokens that count against the cap.
pub const SUMMARY_MAX_OUTPUT_TOKENS: u32 = 32_000;
/// Tried when a model without known limits rejects the full request.
const FALLBACK_MAX_OUTPUT_TOKENS: u32 = 8_192;
/// Smallest answer room kept above a thinking budget.
const MIN_ANSWER_TOKENS: u32 = 1_024;

/// Error text for output that stopped at the length limit.
pub const TRUNCATED_SUMMARY: &str =
    "the summary was cut off at the model's output limit and was discarded";

/// Publish one chunk of a summary being written as a live progress event.
///
/// The event is transient (never persisted): it only drives the on-screen
/// preview. Empty deltas are skipped.
pub fn publish_summary_progress(bus: &EventBus, session_id: SessionId, delta: &str, thinking: bool) {
    if delta.is_empty() {
        return;
    }
    let _ = bus.publish(SystemEvent::SessionSummaryProgress {
        session_id,
        delta: delta.to_string(),
        thinking,
        words: 0,
    });
}

/// `max_tokens` for a summary: the wanted room on top of any thinking budget,
/// within the model's limit when known, always above the budget.
pub fn summary_max_tokens(model_limit: Option<u64>, thinking_budget: Option<u32>) -> u32 {
    let budget = thinking_budget.unwrap_or(0);
    let wanted = SUMMARY_MAX_OUTPUT_TOKENS.saturating_add(budget);
    let capped = model_limit.map_or(wanted, |limit| {
        wanted.min(u32::try_from(limit).unwrap_or(u32::MAX))
    });
    match thinking_budget {
        Some(budget) => capped.max(budget.saturating_add(MIN_ANSWER_TOKENS)),
        None => capped,
    }
}

/// Set an explicit output cap, reading the limit of `model_id`.
pub fn set_summary_output_limit_for(request: &mut CompletionRequest, model_id: &str) {
    let limit = lookup_model_metadata(model_id).and_then(|m| m.max_output_tokens);
    let budget = request.thinking.as_ref().and_then(|t| t.budget_tokens);
    request.max_tokens = Some(summary_max_tokens(limit, budget));
}

/// [`set_summary_output_limit_for`] the request's own model.
pub fn set_summary_output_limit(request: &mut CompletionRequest) {
    let model = request.model.clone();
    set_summary_output_limit_for(request, &model);
}

fn rejects_output_cap(error: &ProviderError) -> bool {
    let message = error.to_string().to_ascii_lowercase();
    [
        "max_tokens",
        "max_completion_tokens",
        "max_output_tokens",
        "maxoutputtokens",
        "maximum context length",
    ]
    .iter()
    .any(|marker| message.contains(marker))
}

/// Publish that a summary request failed and will be repeated, so progress
/// cards can say so. `preview` is whether the card shows this request's text.
pub fn publish_summary_retry(
    bus: &EventBus,
    session_id: SessionId,
    notice: &RetryNotice,
    preview: bool,
) {
    let _ = bus.publish(SystemEvent::UtilityRetry {
        session_id,
        attempt: notice.attempt,
        max_retries: notice.max_retries,
        retry_in_seconds: notice.retry_in_seconds,
        error: notice.error.clone(),
        discard_preview: preview && notice.discard,
    });
}

/// Publish that a summary request is, or no longer is, waiting for a free slot.
pub fn publish_summary_queued(bus: &EventBus, session_id: SessionId, waiting: bool) {
    let _ = bus.publish(SystemEvent::UtilityQueued {
        session_id,
        waiting,
    });
}

fn is_prompt_too_long_error(error: &ProviderError) -> bool {
    let message = error.to_string().to_ascii_lowercase();
    [
        "your messages resulted in",
        "prompt is too long",
        "input is too long",
    ]
    .iter()
    .any(|marker| message.contains(marker))
}

/// When the endpoint rejected the output cap (an unknown lower limit, or a
/// model that wants another parameter name), lower it and then drop it.
/// Returns whether the request changed and is worth sending again.
pub(crate) fn lower_output_cap(request: &mut CompletionRequest, error: &ProviderError) -> bool {
    if request.max_tokens.is_none() || !rejects_output_cap(error) {
        return false;
    }
    if is_prompt_too_long_error(error)
        && request
            .max_tokens
            .is_some_and(|cap| cap <= FALLBACK_MAX_OUTPUT_TOKENS)
    {
        return false;
    }
    request.max_tokens = request
        .max_tokens
        .filter(|&cap| cap > FALLBACK_MAX_OUTPUT_TOKENS)
        .map(|_| FALLBACK_MAX_OUTPUT_TOKENS);
    let session_id = request.messages.first().map(|m| m.session_id);
    tracing::warn!(?session_id, %error, cap = ?request.max_tokens, "summary output cap rejected");
    true
}

/// Open a stream, applying [`lower_output_cap`] until it is accepted.
pub(crate) async fn open_summary_stream(
    provider: &dyn LlmProvider,
    request: &mut CompletionRequest,
) -> Result<BoxStreamChunk, ProviderError> {
    loop {
        match provider.stream(request).await {
            Err(error) if lower_output_cap(request, &error) => {}
            result => return result,
        }
    }
}
