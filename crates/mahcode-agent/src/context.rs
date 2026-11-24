//! Context assembler for the `mahcode-agent` crate.
//!
//! [`ContextAssembler`] prepares the LLM prompt payload: it combines the
//! base system prompt with workspace instruction files (e.g. `AGENTS.md`),
//! translates session messages into provider messages, and attaches tool
//! definitions — producing a provider-agnostic [`CompletionRequest`].

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use tracing::trace;

use crate::error::AgentError;
use mahcode_core::{Message, Session, ToolDefinition};
use mahcode_provider::CompletionRequest;

/// Provider history keeps only a bounded amount of prior tool output. The
/// source messages remain untouched so the transcript can still show the
/// complete result when the user inspects it.
pub(super) const MAX_TOOL_HISTORY_BYTES: usize = 256 * 1024;
pub(super) const MAX_TOOL_RESULT_BYTES: usize = 32 * 1024;
pub(super) const TOOL_OUTPUT_TRUNCATION_MARKER: &str =
    "\n[Tool output truncated; rerun with a narrower query.]";
pub(super) const TOOL_OUTPUT_OMISSION_MARKER: &str =
    "[Earlier tool output omitted to fit context; rerun the relevant tool.]";

// ---------------------------------------------------------------------------
// ContextConfig
// ---------------------------------------------------------------------------

/// Configuration for the [`ContextAssembler`].
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ContextConfig {
    /// Base system prompt prepended to the assembled system instruction.
    pub system_prompt: Option<String>,
    /// Workspace instruction files to load if present (e.g. `AGENTS.md`),
    /// resolved relative to [`workspace_root`](Self::workspace_root).
    pub instruction_files: Vec<PathBuf>,
    /// Root of the workspace, used to resolve instruction files.
    pub workspace_root: PathBuf,
    /// Hard cap on estimated context tokens.
    pub max_context_tokens: usize,
    /// Model identifier used for the completion request, decoupled from the
    /// session's agent name. A missing model is an error.
    pub model: Option<String>,
    /// Optional reasoning effort and thinking budget forwarded to the provider.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thinking: Option<mahcode_provider::ThinkingConfig>,
    /// Optional mahcode inference session ID (`ses_` plus 26 characters)
    /// forwarded to providers that accept a session-affinity header.
    pub inference_session_id: Option<String>,
}

// ---------------------------------------------------------------------------
// ContextAssembler
// ---------------------------------------------------------------------------

/// Assembles a [`CompletionRequest`] from a session, its message history,
/// workspace instruction files, and tool definitions.
///
/// Messages are supplied separately from the [`Session`] (which carries
/// metadata but no history) via [`with_messages`](Self::with_messages) /
/// [`push_message`](Self::push_message) so the assembler can be rebuilt
/// as the conversation grows.
#[derive(Clone)]
pub struct ContextAssembler {
    config: ContextConfig,
    messages: Vec<Message>,
    /// Whether the selected model accepts image input (default `true`).
    supports_images: bool,
}

impl ContextAssembler {
    /// Create a new assembler with `config` and no messages.
    pub fn new(config: ContextConfig) -> Self {
        Self {
            config,
            messages: Vec::new(),
            supports_images: true,
        }
    }

    /// Declare whether the selected model accepts image input. When `false`,
    /// providers replace tool-result images with a text note.
    pub fn with_supports_images(mut self, supports_images: bool) -> Self {
        self.supports_images = supports_images;
        self
    }

    /// Replace the message history with `messages`.
    pub fn with_messages(mut self, messages: Vec<Message>) -> Self {
        self.messages = messages;
        self
    }

    /// Return the currently assembled conversation history in order.
    pub fn messages(&self) -> &[Message] {
        &self.messages
    }

    /// Append a single message to the history.
    pub fn push_message(&mut self, message: Message) {
        self.messages.push(message);
    }

    /// Insert a runtime-only message at its position in the conversation.
    pub(crate) fn insert_message(&mut self, index: usize, message: Message) {
        self.messages.insert(index, message);
    }

    /// Append runtime-resolved instructions to the base system prompt.
    pub fn append_system_context(&mut self, context: &str) {
        if context.trim().is_empty() {
            return;
        }
        match &mut self.config.system_prompt {
            Some(prompt) => {
                prompt.push_str("\n\n");
                prompt.push_str(context);
            }
            None => self.config.system_prompt = Some(context.to_string()),
        }
    }

    /// Returns the configured workspace root.
    pub fn workspace_root(&self) -> &Path {
        &self.config.workspace_root
    }

    /// Return the active provider-facing model name, when configured.
    pub(crate) fn model(&self) -> Option<&str> {
        self.config.model.as_deref()
    }

    /// Returns the configured max context token budget.
    pub fn max_context_tokens(&self) -> usize {
        self.config.max_context_tokens
    }

    /// Returns the number of messages currently staged for assembly.
    pub fn message_count(&self) -> usize {
        self.messages.len()
    }

    /// Load instruction files from disk relative to `workspace_root`.
    ///
    /// Files that do not exist are skipped (logged at `trace`), so callers
    /// can list optional files like `AGENTS.md` without failing when absent.
    /// Other I/O errors are propagated as [`AgentError::Io`].
    fn load_instructions(&self) -> Result<String, AgentError> {
        let mut parts = Vec::new();
        for relative in &self.config.instruction_files {
            let path = self.config.workspace_root.join(relative);
            match std::fs::read_to_string(&path) {
                Ok(content) => {
                    trace!(path = %path.display(), "loaded instruction file");
                    parts.push(format!("\n\n--- {} ---\n{content}", relative.display()));
                }
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                    trace!(path = %path.display(), "instruction file not found, skipping");
                }
                Err(e) => return Err(AgentError::Io(e)),
            }
        }
        Ok(parts.join(""))
    }

    /// Build the full system instruction from the base prompt and loaded files.
    fn build_system_instruction(&self) -> Result<Option<String>, AgentError> {
        let mut parts: Vec<String> = Vec::new();
        if let Some(prompt) = &self.config.system_prompt {
            parts.push(prompt.clone());
        }
        let file_contents = self.load_instructions()?;
        if !file_contents.is_empty() {
            parts.push(file_contents);
        }
        Ok(if parts.is_empty() {
            None
        } else {
            Some(parts.join("\n\n"))
        })
    }

    /// Estimate the token count of a piece of text.
    ///
    /// Rough heuristic only: one token per 4 characters, rounded up. This is
    /// not a provider tokenizer and does not account for provider framing.
    pub(super) fn estimate_tokens(text: &str) -> usize {
        text.chars().count().div_ceil(4)
    }

    /// Estimate the token count of an entire [`CompletionRequest`].
    pub(crate) fn estimate_request_tokens(request: &CompletionRequest) -> usize {
        let mut total = 0;
        total += Self::estimate_tokens(&request.model);
        for message in &request.messages {
            if let Some(thinking) = &message.thinking {
                total += Self::estimate_tokens(thinking);
            }
            for call in &message.tool_calls {
                total += Self::estimate_tokens(&call.name);
                total += Self::estimate_tokens(&call.arguments.to_string());
            }
            if message.role == mahcode_core::Role::Tool {
                // Some provider serializers emit both fields in the tool
                // payload (Anthropic), so count both conservatively even
                // though other providers choose one representation.
                total += Self::estimate_tokens(&message.content);
                for result in &message.tool_results {
                    total += Self::estimate_tokens(&result.output);
                }
            } else {
                total += Self::estimate_tokens(&message.content);
                for result in &message.tool_results {
                    total += Self::estimate_tokens(&result.output);
                }
            }
        }
        for tool in &request.tools {
            total += Self::estimate_tokens(&tool.name);
            total += Self::estimate_tokens(&tool.description);
            total += Self::estimate_tokens(&tool.parameters.to_string());
        }
        total
    }

    /// Bound old tool output in a copied request history, retaining the
    /// newest output first. A single result is capped as well as the total
    /// history so minified files and broad searches cannot dominate every
    /// later request. This intentionally does not edit `self.messages`.
    pub fn bound_tool_history(messages: &mut [Message]) {
        // Reserve enough room for one explicit marker when the total budget
        // is exhausted by older results.
        let mut remaining = MAX_TOOL_HISTORY_BYTES - TOOL_OUTPUT_OMISSION_MARKER.len();
        let mut omission_marker_added = false;
        for message in messages.iter_mut().rev() {
            if message.role != mahcode_core::Role::Tool {
                continue;
            }

            let original_content = message.content.clone();
            let mut sanitized_results: Vec<(String, String)> = Vec::new();
            for result in message.tool_results.iter_mut().rev() {
                let original = result.output.clone();
                let max_bytes = remaining.min(MAX_TOOL_RESULT_BYTES);
                if max_bytes == 0 {
                    if !original.is_empty() && !omission_marker_added {
                        result.output = TOOL_OUTPUT_OMISSION_MARKER.to_string();
                        omission_marker_added = true;
                    } else {
                        result.output.clear();
                    }
                } else {
                    result.output = truncate_tool_output(&original, max_bytes);
                    remaining -= result.output.len();
                }
                sanitized_results.push((original, result.output.clone()));
            }
            sanitized_results.reverse();

            if let Some((_, sanitized)) = sanitized_results
                .iter()
                .find(|(original, _)| *original == original_content)
            {
                // Keep the duplicate representation in sync for providers
                // that read `content` rather than `tool_results`.
                message.content.clone_from(sanitized);
            } else if !original_content.is_empty() {
                let max_bytes = remaining.min(MAX_TOOL_RESULT_BYTES);
                if max_bytes == 0 {
                    if !omission_marker_added {
                        message.content = TOOL_OUTPUT_OMISSION_MARKER.to_string();
                        omission_marker_added = true;
                    } else {
                        message.content.clear();
                    }
                } else {
                    message.content = truncate_tool_output(&original_content, max_bytes);
                    remaining -= message.content.len();
                }
            }
        }
    }

    /// Remove the persisted compaction handoff after it has been copied into
    /// the first provider request. The transcript keeps the marker so a
    /// restarted session can replay it if no assistant response was persisted.
    pub(crate) fn consume_compaction_continuation(&mut self) {
        if let Some(index) = self.messages.iter().position(|message| {
            message
                .content
                .starts_with("Automatic context compaction occurred.")
                || message
                    .content
                    .starts_with("Manual context compaction just completed.")
        }) {
            self.messages.remove(index);
        }
    }

    /// Translate one session [`Message`] into a provider message.
    ///
    /// The provider reuses [`mahcode_core::Message`] directly, so this is a
    /// field-preserving copy — reasoning traces (`thinking`) and token
    /// accounting (`token_usage`) are carried across unchanged.
    fn to_provider_message(message: &Message) -> Message {
        Message {
            id: message.id,
            session_id: message.session_id,
            role: message.role,
            content: message.content.clone(),
            tool_calls: message.tool_calls.clone(),
            tool_results: message.tool_results.clone(),
            thinking: message.thinking.clone(),
            token_usage: message.token_usage,
            created_at: message.created_at,
        }
    }

    /// Assemble the [`CompletionRequest`] for `session` carrying `tools`.
    ///
    /// The system instruction (base prompt plus discovered instruction
    /// files) is emitted as the first system message, followed by the
    /// staged session messages in order. Tool definitions are passed
    /// through unchanged. Returns [`AgentError::ContextTooLarge`] when
    /// the estimated token count exceeds `max_context_tokens`.
    pub fn assemble(
        &self,
        session: &Session,
        tools: &[ToolDefinition],
    ) -> Result<CompletionRequest, AgentError> {
        let request = self.assemble_unchecked(session, tools)?;
        self.validate_request(&request)?;
        Ok(request)
    }

    /// Assemble the complete request without enforcing its configured budget.
    /// The shared runner uses this to try compaction before rejecting a request.
    pub(crate) fn assemble_unchecked(
        &self,
        session: &Session,
        tools: &[ToolDefinition],
    ) -> Result<CompletionRequest, AgentError> {
        let system_instruction = self.build_system_instruction()?;

        let mut messages: Vec<Message> = Vec::new();
        if let Some(instruction) = system_instruction {
            messages.push(Message::system(session.id, instruction));
        }
        for message in &self.messages {
            messages.push(Self::to_provider_message(message));
        }
        Self::bound_tool_history(&mut messages);

        let model = self.config.model.clone().ok_or(AgentError::MissingModel)?;
        let mut request = CompletionRequest::new(model, messages).with_tools(tools.to_vec());
        request.thinking = self.config.thinking.clone();
        request.inference_session_id = self.config.inference_session_id.clone();
        request.supports_images = self.supports_images;

        Ok(request)
    }

    /// Enforce this assembler's configured context budget on an assembled request.
    pub(crate) fn validate_request(&self, request: &CompletionRequest) -> Result<(), AgentError> {
        let estimated = Self::estimate_request_tokens(request);
        if estimated > self.config.max_context_tokens {
            return Err(AgentError::ContextTooLarge {
                current_tokens: estimated,
                max_tokens: self.config.max_context_tokens,
            });
        }

        Ok(())
    }
}

/// Truncate at a UTF-8 boundary to no more than `max_bytes` bytes.
fn truncate_utf8(value: &str, max_bytes: usize) -> String {
    if value.len() <= max_bytes {
        return value.to_string();
    }
    let end = value
        .char_indices()
        .map(|(index, _)| index)
        .take_while(|index| *index <= max_bytes)
        .last()
        .unwrap_or(0);
    value[..end].to_string()
}

/// Truncate an output while keeping the explanatory marker within the byte
/// budget. Tiny budgets receive a UTF-8-safe prefix of the marker itself.
fn truncate_tool_output(value: &str, max_bytes: usize) -> String {
    if value.len() <= max_bytes {
        return value.to_string();
    }
    let marker = truncate_utf8(TOOL_OUTPUT_TRUNCATION_MARKER, max_bytes);
    let prefix = truncate_utf8(value, max_bytes.saturating_sub(marker.len()));
    format!("{prefix}{marker}")
}
