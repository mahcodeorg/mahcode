//! Multi-channel stream accumulator and event bus normalizer.
//!
//! [`StreamAccumulator`] folds a sequence of [`StreamChunk`](crate::types::StreamChunk)
//! events produced by an [`LlmProvider`](crate::traits::LlmProvider) into the
//! incremental buffers that make up a single assistant [`Message`](mahcode_core::Message),
//! optionally normalizing every delta into [`SystemEvent`](mahcode_core::SystemEvent)
//! notifications on an [`EventBus`](mahcode_core::EventBus).
//!
//! It is the bridge between the provider's vendor-specific streaming protocol
//! and the harness's canonical message model:
//! - thinking fragments go to `thinking_buffer` and emit `ThinkingDelta`,
//! - text fragments go to `content_buffer` and emit `TokenDelta`,
//! - partial tool calls are keyed by stream index and merged into complete
//!   [`ToolCall`](mahcode_core::ToolCall) values,
//! - the final usage snapshot is captured in [`TokenUsage`](mahcode_core::TokenUsage).
//!
//! The completed message is materialized with [`StreamAccumulator::into_message`]
//! or [`StreamAccumulator::consume_stream`].

use std::collections::BTreeMap;

use futures_util::StreamExt;
use mahcode_core::{EventBus, Message, MessageId, SessionId, SystemEvent, TokenUsage, ToolCall};
use serde_json::json;

use crate::{BoxStreamChunk, ProviderError, StreamChunk, ToolCallDelta};

// ---------------------------------------------------------------------------
// StreamAccumulator
// ---------------------------------------------------------------------------

/// Accumulates a streamed assistant turn into buffers that become one [`Message`].
///
/// Thinking and content fragments are appended to dedicated string buffers.
/// Partial tool calls are keyed by their stream index so multi-chunk calls
/// (id first, then name, then argument deltas) merge into complete
/// [`ToolCall`](mahcode_core::ToolCall) values. Final usage is captured in
/// [`TokenUsage`](mahcode_core::TokenUsage).
///
/// When an [`EventBus`] is attached, every chunk is normalized into the
/// matching [`SystemEvent`] and broadcast to subscribers (the daemon WebSocket
/// bridge, the TUI, the hook registry). Publishing is best-effort: a bus
/// without subscribers never fails accumulation.
#[derive(Clone, Debug)]
pub struct StreamAccumulator {
    /// Session this accumulated message belongs to.
    pub session_id: SessionId,
    /// Optional event bus deltas are published to.
    pub event_bus: Option<EventBus>,
    /// Accumulated reasoning trace fragments.
    pub thinking_buffer: String,
    /// Accumulated text content fragments.
    pub content_buffer: String,
    /// In-flight tool calls keyed by stream index:
    /// `(id, name, arguments_buffer)`.
    pub tool_calls_in_progress: BTreeMap<usize, (Option<String>, Option<String>, String)>,
    /// Final token accounting for the turn, when reported.
    pub token_usage: Option<TokenUsage>,
}

impl StreamAccumulator {
    /// Start accumulating a fresh assistant turn for `session_id`.
    pub fn new(session_id: SessionId) -> Self {
        Self {
            session_id,
            event_bus: None,
            thinking_buffer: String::new(),
            content_buffer: String::new(),
            tool_calls_in_progress: BTreeMap::new(),
            token_usage: None,
        }
    }

    /// Attach `event_bus` so streamed deltas are broadcast as system events.
    pub fn with_event_bus(mut self, event_bus: EventBus) -> Self {
        self.event_bus = Some(event_bus);
        self
    }

    /// Fold one incremental stream chunk into the accumulator's buffers.
    pub fn process_chunk(&mut self, chunk: StreamChunk) -> Result<(), ProviderError> {
        match chunk {
            StreamChunk::Thinking(delta) => {
                self.thinking_buffer.push_str(&delta);
                if let Some(bus) = &self.event_bus {
                    let _ = bus.publish(SystemEvent::ThinkingDelta {
                        session_id: self.session_id,
                        message_id: MessageId::new(),
                        delta,
                    });
                }
            }
            StreamChunk::Content(delta) => {
                self.content_buffer.push_str(&delta);
                if let Some(bus) = &self.event_bus {
                    let _ = bus.publish(SystemEvent::TokenDelta {
                        session_id: self.session_id,
                        message_id: MessageId::new(),
                        delta,
                    });
                }
            }
            StreamChunk::ToolCall(delta) => {
                let index = self.slot_of(&delta);
                let entry = self.tool_calls_in_progress.entry(index).or_insert((
                    None,
                    None,
                    String::new(),
                ));
                if delta.id.is_some() {
                    entry.0 = delta.id;
                }
                if delta.name.is_some() {
                    entry.1 = delta.name;
                }
                entry.2.push_str(&delta.arguments_delta);
            }
            StreamChunk::Usage(usage) => {
                self.token_usage = Some(match self.token_usage {
                    Some(previous) => merge_usage(previous, usage),
                    None => usage,
                });
            }
            StreamChunk::Done(_) => {}
        }
        Ok(())
    }

    /// The call a fragment belongs to. Unnumbered fragments are matched by
    /// id; a new id or name starts a call, bare arguments continue the last.
    fn slot_of(&self, delta: &ToolCallDelta) -> usize {
        if delta.index != ToolCallDelta::UNNUMBERED {
            return delta.index;
        }
        let calls = &self.tool_calls_in_progress;
        let known = calls
            .iter()
            .find(|(_, call)| delta.id.is_some() && call.0 == delta.id)
            .map(|(index, _)| *index);
        let last = calls.keys().next_back().copied();
        let starts = delta.id.is_some() || delta.name.is_some();
        match (known, last) {
            (Some(index), _) => index,
            (None, Some(last)) if !starts => last,
            (None, last) => last.map_or(0, |index| index + 1),
        }
    }

    /// Materialize the accumulated buffers into one assistant [`Message`].
    ///
    /// Tool calls are emitted in stream-index order. Each call's argument
    /// buffer is parsed as JSON; when it is not valid JSON the raw buffer is
    /// wrapped as a JSON string. Missing ids and names fall back to
    /// index-derived placeholders.
    pub fn into_message(self) -> Message {
        let mut tool_calls = Vec::with_capacity(self.tool_calls_in_progress.len());
        for (index, (id, name, args_buffer)) in self.tool_calls_in_progress {
            let id = id.unwrap_or_else(|| format!("call_{index}"));
            let name = name.unwrap_or_else(|| format!("tool_{index}"));
            let arguments =
                serde_json::from_str(&args_buffer).unwrap_or_else(|_| json!(args_buffer));
            tool_calls.push(ToolCall {
                id,
                name,
                arguments,
            });
        }

        let mut message = Message::assistant(self.session_id, self.content_buffer);
        if !self.thinking_buffer.is_empty() {
            message.thinking = Some(self.thinking_buffer);
        }
        message.tool_calls = tool_calls;
        // One accumulator is one model call, and providers report
        // `input_tokens` as the full prompt (cached prefix included), so it
        // is that call's context size.
        message.token_usage = self.token_usage.map(|mut usage| {
            usage.context_tokens = (usage.input_tokens > 0).then_some(usage.input_tokens);
            usage
        });
        message
    }

    /// Consume an entire chunk stream, folding every item into this
    /// accumulator, then return the completed assistant [`Message`].
    ///
    /// A stream error propagates as [`ProviderError`] immediately; stream
    /// items after the failing one are not processed.
    pub async fn consume_stream(
        &mut self,
        mut stream: BoxStreamChunk,
    ) -> Result<Message, ProviderError> {
        while let Some(chunk) = stream.next().await {
            self.process_chunk(chunk?)?;
        }
        Ok(self.clone().into_message())
    }
}

/// Merge cumulative or partial provider usage snapshots without double-counting.
///
/// Providers such as Anthropic report input and output in separate chunks;
/// other providers may repeat cumulative snapshots. Taking the per-field
/// maximum preserves both cases without summing a value that was reported
/// more than once.
fn merge_usage(previous: TokenUsage, incoming: TokenUsage) -> TokenUsage {
    TokenUsage {
        input_tokens: previous.input_tokens.max(incoming.input_tokens),
        output_tokens: previous.output_tokens.max(incoming.output_tokens),
        reasoning_tokens: previous.reasoning_tokens.max(incoming.reasoning_tokens),
        cache_read_tokens: previous.cache_read_tokens.max(incoming.cache_read_tokens),
        cache_write_tokens: previous.cache_write_tokens.max(incoming.cache_write_tokens),
        cost_nanos: previous.cost_nanos.max(incoming.cost_nanos),
        list_cost_nanos: previous.list_cost_nanos.max(incoming.list_cost_nanos),
        ..Default::default()
    }
}
