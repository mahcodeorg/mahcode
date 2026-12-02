//! Data types and enums for long-term memory and reflection persistence.

use chrono::{DateTime, Utc};
use mahcode_core::SessionId;
use serde::{Deserialize, Serialize};

use crate::error::ServerError;

/// Visibility scope of a persisted memory.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MemoryScope {
    Global,
    Project,
}

impl MemoryScope {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Global => "global",
            Self::Project => "project",
        }
    }

    pub fn parse(raw: &str) -> Result<Self, ServerError> {
        match raw {
            "global" => Ok(Self::Global),
            "project" => Ok(Self::Project),
            _ => Err(ServerError::BadRequest(format!("invalid memory scope: {raw}"))),
        }
    }
}

/// Semantic category of a memory entry.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MemoryKind {
    UserPreference,
    CodingStyle,
    ProjectFact,
    Workflow,
    Tooling,
    Correction,
    Other,
}

impl MemoryKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::UserPreference => "user_preference",
            Self::CodingStyle => "coding_style",
            Self::ProjectFact => "project_fact",
            Self::Workflow => "workflow",
            Self::Tooling => "tooling",
            Self::Correction => "correction",
            Self::Other => "other",
        }
    }

    pub fn parse(raw: &str) -> Result<Self, ServerError> {
        match raw {
            "user_preference" => Ok(Self::UserPreference),
            "coding_style" => Ok(Self::CodingStyle),
            "project_fact" => Ok(Self::ProjectFact),
            "workflow" => Ok(Self::Workflow),
            "tooling" => Ok(Self::Tooling),
            "correction" => Ok(Self::Correction),
            "other" => Ok(Self::Other),
            _ => Err(ServerError::BadRequest(format!("invalid memory kind: {raw}"))),
        }
    }
}

/// Lifecycle state of a memory entry.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MemoryStatus {
    Active,
    Superseded,
    Rejected,
    Pinned,
}

impl MemoryStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Active => "active",
            Self::Superseded => "superseded",
            Self::Rejected => "rejected",
            Self::Pinned => "pinned",
        }
    }

    pub fn parse(raw: &str) -> Result<Self, ServerError> {
        match raw {
            "active" => Ok(Self::Active),
            "superseded" => Ok(Self::Superseded),
            "rejected" => Ok(Self::Rejected),
            "pinned" => Ok(Self::Pinned),
            _ => Err(ServerError::BadRequest(format!("invalid memory status: {raw}"))),
        }
    }
}

/// Origin of a memory entry.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MemorySource {
    Reflection,
    Agent,
    User,
}

impl MemorySource {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Reflection => "reflection",
            Self::Agent => "agent",
            Self::User => "user",
        }
    }

    pub fn parse(raw: &str) -> Result<Self, ServerError> {
        match raw {
            "reflection" => Ok(Self::Reflection),
            "agent" => Ok(Self::Agent),
            "user" => Ok(Self::User),
            _ => Err(ServerError::BadRequest(format!("invalid memory source: {raw}"))),
        }
    }
}

/// What initiated a reflection run.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReflectionTrigger {
    Schedule,
    Manual,
}

impl ReflectionTrigger {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Schedule => "schedule",
            Self::Manual => "manual",
        }
    }

    pub fn parse(raw: &str) -> Result<Self, ServerError> {
        match raw {
            "schedule" => Ok(Self::Schedule),
            "manual" => Ok(Self::Manual),
            _ => Err(ServerError::BadRequest(format!("invalid reflection trigger: {raw}"))),
        }
    }
}

/// Execution status of a reflection run.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReflectionRunStatus {
    Running,
    Succeeded,
    Failed,
    Cancelled,
}

impl ReflectionRunStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Running => "running",
            Self::Succeeded => "succeeded",
            Self::Failed => "failed",
            Self::Cancelled => "cancelled",
        }
    }

    pub fn parse(raw: &str) -> Result<Self, ServerError> {
        match raw {
            "running" => Ok(Self::Running),
            "succeeded" => Ok(Self::Succeeded),
            "failed" => Ok(Self::Failed),
            "cancelled" => Ok(Self::Cancelled),
            _ => Err(ServerError::BadRequest(format!("invalid reflection run status: {raw}"))),
        }
    }
}

/// Supporting evidence linking a memory to a session.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MemoryEvidence {
    pub session_id: String,
    pub note: String,
}

/// A persisted long-term memory row.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MemoryRecord {
    pub id: String,
    pub scope: MemoryScope,
    pub project_id: Option<String>,
    pub kind: MemoryKind,
    pub content: String,
    pub evidence_json: String,
    pub confidence: f64,
    pub confirm_count: i64,
    pub status: MemoryStatus,
    pub source: MemorySource,
    pub superseded_by: Option<String>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    pub last_confirmed_at: DateTime<Utc>,
}

/// Input for creating a new memory.
#[derive(Clone, Debug, PartialEq)]
pub struct NewMemory {
    pub scope: MemoryScope,
    pub project_id: Option<String>,
    pub kind: MemoryKind,
    pub content: String,
    pub evidence_json: String,
    pub confidence: f64,
    pub status: MemoryStatus,
    pub source: MemorySource,
}

/// Partial update for an existing memory.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MemoryPatch {
    pub content: Option<String>,
    pub kind: Option<MemoryKind>,
    pub status: Option<MemoryStatus>,
    pub confidence: Option<f64>,
    pub evidence_json: Option<String>,
    pub superseded_by: Option<String>,
}

/// Filter parameters for [`crate::Database::list_memories`].
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MemoryFilter {
    pub scope: Option<MemoryScope>,
    pub project_id: Option<String>,
    pub include_global: bool,
    pub statuses: Vec<MemoryStatus>,
    pub kind: Option<MemoryKind>,
    pub limit: u32,
    pub offset: u32,
}

/// A session eligible for nightly reflection.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct PendingReflectionSession {
    pub session_id: SessionId,
    pub project_id: String,
    pub last_message_at: DateTime<Utc>,
}

/// Counters recorded at the end of a reflection run.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReflectionRunCounters {
    pub sessions_seen: i64,
    pub added: i64,
    pub updated: i64,
    pub superseded: i64,
}

/// A persisted reflection run history row.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReflectionRunRecord {
    pub id: String,
    pub trigger: ReflectionTrigger,
    pub model: String,
    pub started_at: DateTime<Utc>,
    pub finished_at: Option<DateTime<Utc>>,
    pub status: ReflectionRunStatus,
    pub sessions_seen: i64,
    pub added: i64,
    pub updated: i64,
    pub superseded: i64,
    pub input_tokens: Option<i64>,
    pub output_tokens: Option<i64>,
    pub error: Option<String>,
}
