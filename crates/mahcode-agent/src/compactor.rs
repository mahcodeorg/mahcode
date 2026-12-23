//! Context compaction engine for `mahcode-agent`.
//!
//! [`ContextCompactor`] implements buffer-based
//! auto-compaction: when a session's message history exceeds a token
//! threshold, older turns are synthesized into a structured
//! `<conversation-checkpoint>` message while the most recent turns are
//! preserved verbatim. Compaction can also be triggered manually (e.g. a
//! `/compact` command) by calling [`ContextCompactor::compact`] directly.
//!
//! The compactor is provider-agnostic: it drives an [`LlmProvider`] to
//! synthesize the summary and never depends on a vendor SDK.

use std::sync::Arc;

use tracing::{debug, info};

use crate::attribution::Senders;
use crate::error::AgentError;
use crate::retry::RetryPolicy;
use crate::runner::CancellationToken;
use crate::summary_guard::{
    Baseline, CHECKPOINT_BUDGET_CHARS, baseline_from_messages, guarded_summary, with_carry_over,
    with_checkpoint_rules,
};
use crate::summary_request::{
    TRUNCATED_SUMMARY, publish_summary_progress, publish_summary_queued,
    publish_summary_retry,
};
pub use crate::system_prompts::DEFAULT_COMPACTION_PROMPT;
use mahcode_core::tool_deferral::strip_tool_schemas;
use mahcode_core::{EventBus, Message, Session, SessionId, SystemEvent};
use crate::utility::{UtilityCall, UtilityError, UtilityEvent};
use crate::utility_queue::Urgency;
use mahcode_provider::{CompletionRequest, LlmProvider};

// ---------------------------------------------------------------------------
// Configuration
// ---------------------------------------------------------------------------

/// Configuration for context compaction.
#[derive(Clone, Debug)]
pub struct CompactorConfig {
    /// Estimated token count at which [`ContextCompactor::should_compact`]
    /// returns `true` (e.g. `100_000`).
    pub token_threshold: usize,
    /// Number of most recent messages preserved verbatim during compaction
    /// (e.g. `10`).
    pub keep_recent_messages: usize,
    /// Overrides [`DEFAULT_COMPACTION_PROMPT`] when set.
    pub custom_prompt: Option<String>,
}

impl Default for CompactorConfig {
    fn default() -> Self {
        Self {
            token_threshold: 100_000,
            keep_recent_messages: 10,
            custom_prompt: None,
        }
    }
}

// ---------------------------------------------------------------------------
// Compaction result
// ---------------------------------------------------------------------------

/// Outcome of a single [`ContextCompactor::compact`] pass.
#[derive(Clone, Debug)]
pub struct CompactionResult {
    /// The synthesized checkpoint content (including the
    /// `<conversation-checkpoint>` wrappers) that replaced the compacted
    /// prefix of the session history. Empty when nothing was compacted.
    pub checkpoint: String,
    /// Number of messages in `session.messages` before compaction.
    pub original_message_count: usize,
    /// Number of messages in `session.messages` after compaction.
    pub compacted_message_count: usize,
    /// Estimated token count of the history before compaction.
    pub tokens_before: usize,
    /// Estimated token count of the history after compaction.
    pub tokens_after: usize,
}

/// Why the checkpoint is being synthesized.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CompactionTrigger {
    Manual,
    Automatic,
}

impl std::fmt::Display for CompactionTrigger {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(match self {
            Self::Manual => "manual",
            Self::Automatic => "automatic",
        })
    }
}

/// Stream one synthesis and return the checkpoint body without its wrappers.
///
/// Content and thinking deltas are published to `bus` when `preview` is set;
/// retries are published either way. The session is not touched here, so a
/// cancelled compaction leaves the history unchanged.
async fn synthesize(
    provider: &Arc<dyn LlmProvider>,
    request: CompletionRequest,
    session_id: SessionId,
    cancel_token: &CancellationToken,
    retry: RetryPolicy,
    bus: Option<&EventBus>,
    preview: bool,
) -> Result<String, AgentError> {
    let model = request.model.clone();
    let reply = UtilityCall::from_request(Arc::clone(provider), request)
        .output_limit(model)
        // The turn cannot go on without the checkpoint.
        .urgency(Urgency::waiting())
        .retry(retry)
        .cancel(cancel_token.clone())
        .run(|event| {
            let Some(bus) = bus else { return };
            match event {
                UtilityEvent::Content(delta) if preview => {
                    publish_summary_progress(bus, session_id, delta, false);
                }
                UtilityEvent::Thinking(delta) if preview => {
                    publish_summary_progress(bus, session_id, delta, true);
                }
                UtilityEvent::Retrying(notice) => {
                    publish_summary_retry(bus, session_id, notice, preview);
                }
                UtilityEvent::Queued => publish_summary_queued(bus, session_id, true),
                UtilityEvent::Dequeued => publish_summary_queued(bus, session_id, false),
                UtilityEvent::Content(_) | UtilityEvent::Thinking(_) => {}
            }
        })
        .await
        .map_err(|error| match error {
            UtilityError::Cancelled => AgentError::Cancelled,
            UtilityError::Empty => {
                AgentError::CompactionFailed("provider returned an empty checkpoint".into())
            }
            UtilityError::Provider(error) => AgentError::from(error),
        })?;
    if reply.truncated {
        return Err(AgentError::CompactionFailed(TRUNCATED_SUMMARY.into()));
    }
    let summary = reply.message.content;

    Ok(summary
        .trim()
        .strip_prefix("<conversation-checkpoint>")
        .unwrap_or(summary.trim())
        .strip_suffix("</conversation-checkpoint>")
        .unwrap_or(summary.trim())
        .trim()
        .to_string())
}

// ---------------------------------------------------------------------------
// ContextCompactor
// ---------------------------------------------------------------------------

/// Buffer-based context compactor.
///
/// Older conversation turns are summarized by an [`LlmProvider`] into a
/// single synthetic checkpoint message; the `keep_recent_messages` tail is
/// preserved verbatim. The session's message history is rewritten in place.
#[derive(Clone, Debug, Default)]
pub struct ContextCompactor {
    /// Optional event bus compaction completion is published to.
    event_bus: Option<EventBus>,
    /// Optional event bus that receives only live summary progress.
    progress_bus: Option<EventBus>,
    retry: RetryPolicy,
    /// Who sent the session's messages, to label the summarized ones.
    senders: Senders,
}

impl ContextCompactor {
    /// Create a compactor with no event bus attached.
    #[allow(clippy::new_without_default)]
    pub fn new() -> Self {
        Self::default()
    }

    /// Attach `event_bus` so compaction start and completion events are
    /// broadcast around a successful synthesis.
    pub fn with_event_bus(mut self, event_bus: EventBus) -> Self {
        self.event_bus = Some(event_bus);
        self
    }

    /// Publish live summary progress to `event_bus` without the start and
    /// completion events, for callers that announce those themselves.
    pub fn with_progress_bus(mut self, event_bus: EventBus) -> Self {
        self.progress_bus = Some(event_bus);
        self
    }

    /// Tell the summarizer which messages other sessions sent.
    pub fn with_senders(mut self, senders: Senders) -> Self {
        self.senders = senders;
        self
    }

    /// Retry failed summary requests as often as the caller's sessions do.
    pub fn with_retry_policy(mut self, retry: RetryPolicy) -> Self {
        self.retry = retry;
        self
    }

    /// Estimate the token count of `messages` using a conservative heuristic
    /// (one token per four characters, rounded up), covering message
    /// content, tool calls, tool results, and reasoning traces.
    pub fn estimate_tokens(messages: &[Message]) -> usize {
        messages.iter().map(Self::estimate_message_tokens).sum()
    }

    /// Estimate the token count of a single message.
    fn estimate_message_tokens(message: &Message) -> usize {
        let mut total = Self::estimate_text_tokens(&message.content);
        for call in &message.tool_calls {
            total += Self::estimate_text_tokens(&call.name);
            total += Self::estimate_text_tokens(&call.arguments.to_string());
        }
        for result in &message.tool_results {
            total += Self::estimate_text_tokens(&result.output);
        }
        if let Some(thinking) = &message.thinking {
            total += Self::estimate_text_tokens(thinking);
        }
        total
    }

    /// Estimate the token count of `text`.
    fn estimate_text_tokens(text: &str) -> usize {
        text.chars().count().div_ceil(4)
    }

    /// Returns `true` when `messages` exceeds `config.token_threshold`.
    pub fn should_compact(messages: &[Message], config: &CompactorConfig) -> bool {
        Self::estimate_tokens(messages) > config.token_threshold
    }

    /// Compact `session`'s message history in place.
    ///
    /// # Behavior
    ///
    /// - If `cancel_token` is already cancelled, returns
    ///   [`AgentError::Cancelled`] without touching the session.
    /// - If the message count is `<= config.keep_recent_messages`, nothing is
    ///   compacted and a no-op [`CompactionResult`] is returned.
    /// - Otherwise the history is split into a prefix
    ///   (`0 .. len - keep_recent_messages`) and a verbatim tail. The prefix
    ///   is summarized by `provider` using `config.custom_prompt` (or the
    ///   default compaction prompt), wrapped in a `<conversation-checkpoint>`
    ///   block, and stored as a single system message followed by the
    ///   preserved tail.
    /// - Cancellation is polled between streamed chunks; an abort leaves the
    ///   session history unchanged.
    /// - When an event bus is attached, [`SystemEvent::CompactionStarted`] is
    ///   published before synthesis and [`SystemEvent::CompactionCompleted`]
    ///   after success (best effort).
    pub async fn compact(
        &self,
        session: &mut Session,
        provider: Arc<dyn LlmProvider>,
        config: &CompactorConfig,
        cancel_token: CancellationToken,
    ) -> Result<CompactionResult, AgentError> {
        self.compact_with_trigger(
            session,
            provider,
            config,
            cancel_token,
            CompactionTrigger::Manual,
        )
        .await
    }

    /// Compact history while telling the auxiliary compaction model how it
    /// was triggered. This request is intentionally tool-free.
    pub async fn compact_with_trigger(
        &self,
        session: &mut Session,
        provider: Arc<dyn LlmProvider>,
        config: &CompactorConfig,
        cancel_token: CancellationToken,
        trigger: CompactionTrigger,
    ) -> Result<CompactionResult, AgentError> {
        self.compact_with_trigger_and_model(session, provider, config, cancel_token, trigger, None)
            .await
    }

    /// Variant allowing the caller to route compaction through an override model.
    pub async fn compact_with_trigger_and_model(
        &self,
        session: &mut Session,
        provider: Arc<dyn LlmProvider>,
        config: &CompactorConfig,
        cancel_token: CancellationToken,
        trigger: CompactionTrigger,
        model: Option<&str>,
    ) -> Result<CompactionResult, AgentError> {
        if cancel_token.is_cancelled() {
            return Err(AgentError::Cancelled);
        }

        let original_count = session.messages.len();
        let tokens_before = Self::estimate_tokens(&session.messages);

        // Nothing to summarize: the tail already covers the whole history.
        if original_count <= config.keep_recent_messages {
            debug!(
                session_id = %session.id,
                message_count = original_count,
                "skipping compaction: history fits within the keep window"
            );
            return Ok(CompactionResult {
                checkpoint: String::new(),
                original_message_count: original_count,
                compacted_message_count: original_count,
                tokens_before,
                tokens_after: tokens_before,
            });
        }

        let split = original_count - config.keep_recent_messages;
        let prefix: Vec<Message> = session.messages[..split].to_vec();
        let tail: Vec<Message> = session.messages[split..].to_vec();

        let prompt = config
            .custom_prompt
            .as_deref()
            .unwrap_or(DEFAULT_COMPACTION_PROMPT);

        let instructions = with_checkpoint_rules(prompt);
        let trigger_instruction = format!(
            "{instructions}\n\nThis compaction was triggered {trigger}. Return only the checkpoint content. Do not call tools."
        );
        let baseline = baseline_from_messages(&prefix);
        // A small threshold leaves no room for a full-size checkpoint.
        let budget_chars = CHECKPOINT_BUDGET_CHARS.min(config.token_threshold);
        let mut request_messages = vec![Message::system(session.id, trigger_instruction)];
        request_messages.extend(prefix);
        for result in request_messages.iter_mut().flat_map(|m| m.tool_results.iter_mut()) {
            if let std::borrow::Cow::Owned(stripped) = strip_tool_schemas(&result.output) {
                result.output = stripped;
            }
        }
        for message in request_messages.iter_mut().filter(|m| m.role == mahcode_core::Role::Tool) {
            if let std::borrow::Cow::Owned(stripped) = strip_tool_schemas(&message.content) {
                message.content = stripped;
            }
        }
        self.senders.mark_messages(&mut request_messages);

        if let Some(bus) = &self.event_bus {
            let _ = bus.publish(SystemEvent::CompactionStarted {
                session_id: session.id,
            });
        }

        let baselines: Vec<Baseline> = baseline.as_deref().map(Baseline::whole).into_iter().collect();
        let session_id = session.id;
        let progress = self.progress_bus.as_ref().or(self.event_bus.as_ref());
        let guarded = guarded_summary(&baselines, budget_chars, |feedback| {
            // A retry must not append a second document to the live preview.
            let preview = feedback.is_none();
            let mut messages = request_messages.clone();
            if let Some(feedback) = feedback {
                messages.push(Message::user(session_id, feedback));
            }
            let request =
                CompletionRequest::new(model.unwrap_or("mahcode-compactor"), messages);
            synthesize(
                &provider,
                request,
                session_id,
                &cancel_token,
                self.retry,
                progress,
                preview,
            )
        })
        .await?;
        // A stop during the quality retry must not commit the first attempt.
        if cancel_token.is_cancelled() {
            return Err(AgentError::Cancelled);
        }
        let clean_summary = match (&baseline, &guarded.loss) {
            (Some(baseline), Some(_)) => with_carry_over(&guarded.text, baseline, budget_chars),
            _ => guarded.text,
        };

        let checkpoint =
            format!("<conversation-checkpoint>\n{clean_summary}\n</conversation-checkpoint>");

        let mut compacted = Vec::with_capacity(1 + tail.len());
        compacted.push(Message::system(session.id, checkpoint.clone()));
        compacted.extend(tail);
        session.messages = compacted;

        let tokens_after = Self::estimate_tokens(&session.messages);
        let result = CompactionResult {
            checkpoint,
            original_message_count: original_count,
            compacted_message_count: session.messages.len(),
            tokens_before,
            tokens_after,
        };

        info!(
            session_id = %session.id,
            original_messages = result.original_message_count,
            compacted_messages = result.compacted_message_count,
            tokens_before = result.tokens_before,
            tokens_after = result.tokens_after,
            "context compacted"
        );

        if let Some(bus) = &self.event_bus {
            let _ = bus.publish(SystemEvent::CompactionCompleted {
                session_id: session.id,
                original_message_count: result.original_message_count,
                compacted_message_count: result.compacted_message_count,
                tokens_before: result.tokens_before,
                tokens_after: result.tokens_after,
                summary: Some(clean_summary),
            });
        }

        Ok(result)
    }
}
