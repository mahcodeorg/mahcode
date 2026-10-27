//! Context compaction engine for `mahcode-agent`.
//!
//! [`ContextCompactor`] implements OpenCode-style buffer-based
//! auto-compaction: when a session's message history exceeds a token
//! threshold, older turns are synthesized into a structured
//! `<conversation-checkpoint>` message while the most recent turns are
//! preserved verbatim. Compaction can also be triggered manually (e.g. a
//! `/compact` command) by calling [`ContextCompactor::compact`] directly.
//!
//! The compactor is provider-agnostic: it drives an [`LlmProvider`] to
//! synthesize the summary and never depends on a vendor SDK.

use std::sync::Arc;

use futures_util::stream::StreamExt;
use tracing::{debug, info};

use crate::error::AgentError;
use crate::runner::CancellationToken;
use mahcode_core::{EventBus, Message, Session, SystemEvent};
use mahcode_provider::{CompletionRequest, LlmProvider, StreamChunk};

// ---------------------------------------------------------------------------
// Default compaction system prompt
// ---------------------------------------------------------------------------

/// System prompt used to synthesize a conversation checkpoint when no
/// [`custom_prompt`](CompactorConfig::custom_prompt) is configured.
///
/// The model is instructed to emit a `<conversation-checkpoint>` block with
/// the sections below. The compactor additionally wraps the model's output
/// in those tags so the synthesized checkpoint is always well-formed,
/// regardless of provider compliance with the prompt.
pub const DEFAULT_COMPACTION_PROMPT: &str = "You are a context compaction engine. Summarize the preceding conversation into a structured checkpoint:\n<conversation-checkpoint>\n### Objective & Current Goal\nBrief summary of the primary task.\n### Constraints & Technical Decisions\nKey architectural decisions, rules, and constraints established.\n### Completed Work & Verified Gates\nUnits completed and verified test gates.\n### Active State & Blockers\nCurrent in-flight unit, remaining tasks, or unresolved questions.\n</conversation-checkpoint>\nBe concise, highly accurate, and preserve critical paths and file references.";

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
}

impl ContextCompactor {
    /// Create a compactor with no event bus attached.
    #[allow(clippy::new_without_default)]
    pub fn new() -> Self {
        Self::default()
    }

    /// Attach `event_bus` so [`SystemEvent::CompactionCompleted`] is
    /// broadcast after every successful compaction.
    pub fn with_event_bus(mut self, event_bus: EventBus) -> Self {
        self.event_bus = Some(event_bus);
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
    /// - When an event bus is attached, a [`SystemEvent::CompactionCompleted`]
    ///   is published (best effort).
    pub async fn compact(
        &self,
        session: &mut Session,
        provider: Arc<dyn LlmProvider>,
        config: &CompactorConfig,
        cancel_token: CancellationToken,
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

        let mut request_messages = vec![Message::system(session.id, prompt)];
        request_messages.extend(prefix);

        let request = CompletionRequest::new("mahcode-compactor", request_messages);

        // Stream the synthesis, polling cancellation between chunks. The
        // session is not mutated until the full summary has been received, so
        // a cancelled compaction leaves the history untouched.
        let mut stream = provider.stream(&request).await.map_err(AgentError::from)?;
        let mut summary = String::new();
        while let Some(chunk) = stream.next().await {
            let chunk = chunk.map_err(AgentError::from)?;
            if cancel_token.is_cancelled() {
                debug!(session_id = %session.id, "compaction cancelled mid-stream");
                return Err(AgentError::Cancelled);
            }
            if let StreamChunk::Content(delta) = chunk {
                summary.push_str(&delta);
            }
        }

        let checkpoint = format!(
            "<conversation-checkpoint>\n{summary}\n</conversation-checkpoint>"
        );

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
            });
        }

        Ok(result)
    }
}
