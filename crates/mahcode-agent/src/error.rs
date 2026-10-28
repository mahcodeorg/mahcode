//! Agent-layer errors.
//!
//! Every failure raised by the agent layer (session runner, context
//! assembler, compaction, subagents, overseer) funnels through this enum
//! so callers can match on structured variants instead of string-matching
//! error messages.

use thiserror::Error;

use mahcode_provider::error::ProviderError;

/// All errors raised by the agent layer.
#[derive(Error, Debug)]
pub enum AgentError {
    /// An underlying provider failure (transport, auth, rate limit, API).
    #[error("provider error: {0}")]
    Provider(#[from] ProviderError),

    /// A tool execution failed with the given message.
    #[error("tool execution failed: {0}")]
    ToolExecution(String),

    /// No tool is registered under the given name.
    #[error("tool not found: {0}")]
    ToolNotFound(String),

    /// The operation was cancelled.
    #[error("cancelled")]
    Cancelled,

    /// No explicitly configured model is available for a provider request.
    #[error("no model configured for provider request")]
    MissingModel,

    /// The agent exceeded its step budget (`0` steps taken).
    #[error("max steps exceeded ({0})")]
    MaxStepsExceeded(usize),

    /// The assembled context exceeds the configured token budget.
    #[error("context too large: {current_tokens} tokens > {max_tokens} max")]
    ContextTooLarge {
        /// Estimated token count of the assembled context.
        current_tokens: usize,
        /// Configured maximum token budget.
        max_tokens: usize,
    },

    /// Context compaction (summarization/truncation) failed.
    #[error("compaction failed: {0}")]
    CompactionFailed(String),

    /// A child subagent failed.
    #[error("subagent error: {0}")]
    SubagentError(String),

    /// The overseer (plan/step reviewer) failed.
    #[error("overseer error: {0}")]
    OverseerError(String),

    /// An I/O failure (reading instruction files, writing session state).
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),

    /// A serialization failure (JSON or YAML).
    #[error("serialization error: {0}")]
    Serialization(String),
}

impl From<serde_json::Error> for AgentError {
    fn from(e: serde_json::Error) -> Self {
        AgentError::Serialization(e.to_string())
    }
}
