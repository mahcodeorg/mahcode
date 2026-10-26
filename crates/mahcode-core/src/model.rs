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

use chrono::{DateTime, Utc};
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
            }],
            created_at: Utc::now(),
        }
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
            created_at: now,
            updated_at: now,
        }
    }
}

#[cfg(test)]
#[path = "model_tests.rs"]
mod model_tests;
