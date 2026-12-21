//! Domain models for `mahcode-core`.
//!
//! Strongly typed identifiers, message and session aggregates, and the
//! `Role` and `SessionStatus` enumerations that flow through the agent
//! harness.
//!
//! All model types are `Serialize`/`Deserialize` so sessions and messages
//! can be persisted to SQLite or transported over WebSocket without any
//! ad-hoc string munging.

use std::str::FromStr;
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

use chrono::{DateTime, Utc};
use getrandom::getrandom;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

// ---------------------------------------------------------------------------
// Identifiers
// ---------------------------------------------------------------------------

/// Opaque identifier for a [`Session`].
///
/// Wraps a UUID v4 and derives `Copy` so session ids can be passed by value
/// freely across session, event, and persistence boundaries.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct SessionId(pub Uuid);

impl SessionId {
    /// Generate a fresh random `SessionId` (UUID v4).
    ///
    /// Note: no `Default` impl is provided on purpose — a default session id
    /// would have to be a random UUID, which is misleading for an identifier.
    #[allow(clippy::new_without_default)]
    pub fn new() -> Self {
        Self(Uuid::new_v4())
    }
}

impl std::fmt::Display for SessionId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.0)
    }
}

/// Mint a mahcode inference session ID (`ses_` + 26 base62 characters).
///
/// The 12-character prefix is a descending timestamp/counter layout; the
/// 14-character suffix is random base62. Callers persist the result with the
/// mahcode conversation so resumed turns reuse the same ID, which keeps
/// inference session affinity stable for providers that accept a session
/// header. Legacy conversations receive a fresh ID when their database row is
/// migrated. The exact layout is load-bearing for those providers, so it must
/// not change.
pub fn inference_session_id() -> String {
    const BASE62: &[u8; 62] = b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz";
    static CLOCK: Mutex<(u64, u64)> = Mutex::new((0, 0));

    let timestamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("system clock must be after Unix epoch")
        .as_millis() as u64;
    let counter = {
        let mut clock = CLOCK.lock().expect("inference id clock mutex poisoned");
        if clock.0 == timestamp {
            clock.1 += 1;
        } else {
            *clock = (timestamp, 1);
        }
        clock.1
    };
    let descending = !(timestamp * 0x1000 + counter);
    let bytes = descending.to_be_bytes();
    let mut id = String::with_capacity(30);
    id.push_str("ses_");
    for byte in &bytes[2..] {
        use std::fmt::Write as _;
        write!(&mut id, "{byte:02x}").expect("writing to a String cannot fail");
    }
    let mut suffix = [0u8; 14];
    getrandom(&mut suffix).expect("system randomness must be available");
    id.extend(
        suffix
            .into_iter()
            .map(|byte| BASE62[(byte % 62) as usize] as char),
    );
    id
}

impl FromStr for SessionId {
    type Err = uuid::Error;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Ok(Self(Uuid::from_str(s)?))
    }
}

/// Opaque identifier for a [`Message`].
///
/// Wraps a UUID v4 and derives `Copy` so message ids can be passed by value.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct MessageId(pub Uuid);

impl MessageId {
    /// Generate a fresh random `MessageId` (UUID v4).
    ///
    /// Note: no `Default` impl is provided on purpose — a default message id
    /// would have to be a random UUID, which is misleading for an identifier.
    #[allow(clippy::new_without_default)]
    pub fn new() -> Self {
        Self(Uuid::new_v4())
    }
}

impl std::fmt::Display for MessageId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.0)
    }
}

impl FromStr for MessageId {
    type Err = uuid::Error;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Ok(Self(Uuid::from_str(s)?))
    }
}

// ---------------------------------------------------------------------------
// Role
// ---------------------------------------------------------------------------

/// Role of the author of a [`Message`].
///
/// Serializes to lowercase JSON strings: `"system"`, `"user"`,
/// `"assistant"`, `"tool"`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    System,
    User,
    Assistant,
    Tool,
}

// ---------------------------------------------------------------------------
// ToolCall / ToolResult
// ---------------------------------------------------------------------------

/// A single tool invocation requested by an assistant [`Message`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ToolCall {
    /// Client-generated invocation identifier, echoed in [`ToolResult`].
    pub id: String,
    /// Tool name, e.g. `"read"`, `"write"`, `"grep"`.
    pub name: String,
    /// Tool-specific argument payload.
    pub arguments: serde_json::Value,
}

/// The result of executing a [`ToolCall`], delivered as a tool [`Message`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ToolResult {
    /// Identifier of the [`ToolCall`] this result answers.
    pub call_id: String,
    /// Tool output (stdout-equivalent payload).
    pub output: String,
    /// `true` when the tool invocation failed.
    pub is_error: bool,
    /// Images returned alongside the text output (e.g. browser screenshots).
    ///
    /// Providers that support multimodal tool results forward these to the
    /// model; older transcripts deserialize with an empty list.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub images: Vec<ImageAttachment>,
}

impl ToolResult {
    /// A text-only failed result.
    pub fn error(call_id: impl Into<String>, output: impl Into<String>) -> Self {
        Self { call_id: call_id.into(), output: output.into(), is_error: true, images: Vec::new() }
    }
}

/// A base64-encoded image attached to a [`ToolResult`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ImageAttachment {
    /// MIME type, e.g. `"image/png"` or `"image/jpeg"`.
    pub media_type: String,
    /// Standard (padded) base64 payload without a `data:` prefix.
    pub data: String,
}

impl ImageAttachment {
    /// The image as a `data:` URL, as OpenAI-style APIs expect.
    pub fn data_url(&self) -> String {
        format!("data:{};base64,{}", self.media_type, self.data)
    }
}

// ---------------------------------------------------------------------------
// TokenUsage
// ---------------------------------------------------------------------------

/// Token accounting for a single model turn.
///
/// Input/output tokens are the
/// billable prompt and completion volume, while reasoning and cache
/// counters expose provider-specific detail.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TokenUsage {
    /// Tokens consumed by the prompt (including cached prefix tokens).
    pub input_tokens: u64,
    /// Tokens produced by the model in its response.
    pub output_tokens: u64,
    /// Tokens spent on the model's internal reasoning, when reported.
    pub reasoning_tokens: u64,
    /// Prompt tokens served from the provider's cache.
    pub cache_read_tokens: u64,
    /// Prompt tokens written into the provider's cache.
    pub cache_write_tokens: u64,
    /// Provider-reported spend in nano-dollars (`allowance * 1e9`), when the
    /// provider bills a dollar pool. Zero when unreported.
    #[serde(default)]
    pub cost_nanos: u64,
    /// Provider-reported list price in nano-dollars, when reported. Zero when
    /// unreported.
    #[serde(default)]
    pub list_cost_nanos: u64,
    /// Prompt size (`input + cache_read + cache_write`) of the latest model
    /// API call this record represents. Distinct from the summed counters,
    /// which cover every call of a turn. `None` when unknown.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub context_tokens: Option<u64>,
    /// Context window (tokens) the engine reported for this turn's model, when
    /// it says so itself; wins over the model catalog. `None` when unknown.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub context_window: Option<u64>,
}

impl TokenUsage {
    /// Total billable tokens for the turn: input plus output.
    ///
    /// Reasoning and cache counters are excluded because they are already
    /// accounted for inside the provider's input/output figures.
    pub fn total(&self) -> u64 {
        self.input_tokens + self.output_tokens
    }

    /// Prompt size of a single API call: input plus cache read and write.
    pub fn prompt_tokens(&self) -> u64 {
        self.input_tokens + self.cache_read_tokens + self.cache_write_tokens
    }

    /// This usage with `context_tokens` set from its own counters; only
    /// valid when the usage describes exactly one API call.
    pub fn with_single_call_context(mut self) -> Self {
        let prompt = self.prompt_tokens();
        self.context_tokens = (prompt > 0).then_some(prompt);
        self
    }

    /// Adds `other`'s counters; the later record's `context_tokens` wins
    /// (falling back to ours when `other` has none).
    pub fn accumulate(&mut self, other: &TokenUsage) {
        self.input_tokens += other.input_tokens;
        self.output_tokens += other.output_tokens;
        self.reasoning_tokens += other.reasoning_tokens;
        self.cache_read_tokens += other.cache_read_tokens;
        self.cache_write_tokens += other.cache_write_tokens;
        self.cost_nanos += other.cost_nanos;
        self.list_cost_nanos += other.list_cost_nanos;
        self.context_tokens = other.context_tokens.or(self.context_tokens);
        self.context_window = other.context_window.or(self.context_window);
    }
}

// ---------------------------------------------------------------------------
// Message
// ---------------------------------------------------------------------------

/// A single message within a [`Session`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Message {
    pub id: MessageId,
    pub session_id: SessionId,
    pub role: Role,
    pub content: String,
    pub tool_calls: Vec<ToolCall>,
    pub tool_results: Vec<ToolResult>,
    /// Reasoning trace emitted by the model, when the provider exposes one.
    #[serde(default)]
    pub thinking: Option<String>,
    /// Token accounting for the turn that produced this message.
    #[serde(default)]
    pub token_usage: Option<TokenUsage>,
    pub created_at: DateTime<Utc>,
}

impl Message {
    /// A user-authored message.
    pub fn user(session_id: SessionId, content: impl Into<String>) -> Self {
        Self {
            id: MessageId::new(),
            session_id,
            role: Role::User,
            content: content.into(),
            tool_calls: Vec::new(),
            tool_results: Vec::new(),
            thinking: None,
            token_usage: None,
            created_at: Utc::now(),
        }
    }

    /// An assistant-authored message.
    pub fn assistant(session_id: SessionId, content: impl Into<String>) -> Self {
        Self {
            id: MessageId::new(),
            session_id,
            role: Role::Assistant,
            content: content.into(),
            tool_calls: Vec::new(),
            tool_results: Vec::new(),
            thinking: None,
            token_usage: None,
            created_at: Utc::now(),
        }
    }

    /// A system-authored message.
    pub fn system(session_id: SessionId, content: impl Into<String>) -> Self {
        Self {
            id: MessageId::new(),
            session_id,
            role: Role::System,
            content: content.into(),
            tool_calls: Vec::new(),
            tool_results: Vec::new(),
            thinking: None,
            token_usage: None,
            created_at: Utc::now(),
        }
    }

    /// A tool-authored message carrying the result of one tool invocation.
    pub fn tool(
        session_id: SessionId,
        call_id: impl Into<String>,
        output: impl Into<String>,
        is_error: bool,
    ) -> Self {
        let content = output.into();
        let call_id = call_id.into();
        Self {
            id: MessageId::new(),
            session_id,
            role: Role::Tool,
            content: content.clone(),
            tool_calls: Vec::new(),
            tool_results: vec![ToolResult {
                call_id,
                output: content,
                is_error,
                images: Vec::new(),
            }],
            thinking: None,
            token_usage: None,
            created_at: Utc::now(),
        }
    }

    /// A tool message carrying a full [`ToolResult`], images included.
    pub fn from_tool_result(session_id: SessionId, result: ToolResult) -> Self {
        let mut message = Self::tool(session_id, result.call_id.clone(), result.output.clone(), result.is_error);
        message.tool_results[0].images = result.images;
        message
    }

    /// Attach a reasoning trace to this message.
    ///
    /// Replaces any previously attached trace.
    pub fn with_thinking(mut self, thinking: impl Into<String>) -> Self {
        self.thinking = Some(thinking.into());
        self
    }

    /// Attach token accounting to this message.
    ///
    /// Replaces any previously attached usage.
    pub fn with_token_usage(mut self, usage: TokenUsage) -> Self {
        self.token_usage = Some(usage);
        self
    }
}

// ---------------------------------------------------------------------------
// SessionStatus
// ---------------------------------------------------------------------------

/// Lifecycle status of a [`Session`].
///
/// Serializes to snake_case JSON strings: `"running"`, `"idle"`,
/// `"faulted"`, `"completed"`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SessionStatus {
    Running,
    Idle,
    Faulted,
    Completed,
}

// ---------------------------------------------------------------------------
// Session
// ---------------------------------------------------------------------------

/// A conversation session, optionally nested beneath a parent session.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Session {
    pub id: SessionId,
    pub project_id: String,
    pub parent_session_id: Option<SessionId>,
    pub agent: String,
    pub title: Option<String>,
    pub status: SessionStatus,
    /// Conversation history, oldest first. Owned as the session transcript:
    /// context compaction rewrites this in place, replacing older turns with
    /// a single synthesized `<conversation-checkpoint>` message while
    /// preserving the recent tail verbatim.
    pub messages: Vec<Message>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

impl Session {
    /// Create a new `Session` in the `Running` status.
    pub fn new(
        agent: impl Into<String>,
        project_id: impl Into<String>,
        parent_session_id: Option<SessionId>,
    ) -> Self {
        let now = Utc::now();
        Self {
            id: SessionId::new(),
            project_id: project_id.into(),
            parent_session_id,
            agent: agent.into(),
            title: None,
            status: SessionStatus::Running,
            messages: Vec::new(),
            created_at: now,
            updated_at: now,
        }
    }
}

// ---------------------------------------------------------------------------
// MigrationStrategy
// ---------------------------------------------------------------------------

/// How a session's conversation is carried when it migrates to another engine.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MigrationStrategy {
    /// Carry the transcript verbatim; turns too old to fit are dropped, never
    /// summarized by a model.
    #[default]
    AsIs,
    /// Compact the conversation first, then migrate from the summary.
    Summarize,
    /// Carry nothing; the new engine starts a clean conversation.
    Fresh,
}

impl MigrationStrategy {
    /// Stable snake_case string representation stored in SQLite and JSON.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::AsIs => "as_is",
            Self::Summarize => "summarize",
            Self::Fresh => "fresh",
        }
    }
}

impl std::fmt::Display for MigrationStrategy {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for MigrationStrategy {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s {
            "as_is" => Ok(Self::AsIs),
            "summarize" => Ok(Self::Summarize),
            "fresh" => Ok(Self::Fresh),
            other => Err(format!("unknown migration strategy: {other}")),
        }
    }
}

#[cfg(test)]
#[path = "model_tests.rs"]
mod model_tests;
