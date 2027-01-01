//! The daemon's WebSocket messages, reduced to what the app acts on. Kinds and event types it
//! does not know parse as `Other`, so a newer daemon is still understood.

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Background process record carried by `process_started` / `process_finished` and `GET /processes`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct BackgroundProcessWire {
    pub id: String,
    pub session_id: String,
    pub engine: String,
    pub command: String,
    pub cwd: Option<String>,
    pub status: String,
    pub exit_code: Option<i64>,
    pub pid: Option<u32>,
    pub started_at: String,
    pub ended_at: Option<String>,
    pub log_path: String,
    pub killable: bool,
    pub detached: bool,
    pub tool_call_id: Option<String>,
}

/// How the user answers a permission prompt.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PermissionDecision {
    AllowOnce,
    AllowDirectory,
    Deny,
}

/// What capability a permission prompt is asking for.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum PermissionCapability {
    #[default]
    Read,
    Write,
    Automation,
    Shell,
    Other(String),
}

impl<'de> Deserialize<'de> for PermissionCapability {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let s = String::deserialize(deserializer)?;
        Ok(match s.as_str() {
            "read" => Self::Read,
            "write" => Self::Write,
            "automation" => Self::Automation,
            "shell" => Self::Shell,
            _ => Self::Other(s),
        })
    }
}

impl PermissionCapability {
    pub fn label(&self) -> &str {
        match self {
            PermissionCapability::Read => "read",
            PermissionCapability::Write => "write",
            PermissionCapability::Automation => "automation",
            PermissionCapability::Shell => "shell",
            PermissionCapability::Other(raw) => {
                if raw.is_empty() {
                    "access"
                } else {
                    raw.as_str()
                }
            }
        }
    }
}

/// What the app sends on `/api/ws`.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(tag = "command", rename_all = "snake_case")]
pub enum Command {
    Ping,
    Watch {
        session_ids: Vec<String>,
    },
    Cancel {
        session_id: String,
    },
    SendMessage {
        session_id: String,
        content: String,
        message_id: String,
    },
    AnswerQuestion {
        session_id: String,
        message_id: String,
        call_id: String,
        answer: String,
    },
    AnswerPermission {
        session_id: String,
        request_id: String,
        decision: PermissionDecision,
    },
    Steer {
        session_id: String,
        steer_id: String,
        content: String,
    },
    ForceSteer {
        session_id: String,
        steer_id: String,
    },
    RemoveWaiting {
        session_id: String,
        message_id: String,
    },
    Compact {
        session_id: String,
        model: Option<String>,
    },
    SetWatchdogEnabled {
        session_id: String,
        enabled: bool,
    },
}

#[allow(clippy::large_enum_variant)]
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ServerMessage {
    Pong,
    Watching {
        session_ids: Vec<String>,
    },
    Event(Event),
    Error {
        message: String,
    },
    MessageAccepted {
        message_id: String,
    },
    SteerAccepted {
        steer_id: String,
    },
    SteerRejected {
        steer_id: String,
        #[serde(default)]
        reason: String,
    },
    PermissionRequested {
        #[serde(default)]
        request_id: String,
        session_id: String,
        prompt_session_id: String,
        #[serde(default)]
        message_id: String,
        call_id: String,
        tool_name: String,
        #[serde(default)]
        canonical_target: String,
        #[serde(default)]
        suggested_directory: String,
        #[serde(default)]
        capability: PermissionCapability,
        #[serde(default)]
        detail: Option<String>,
    },
    #[serde(other)]
    Other,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct WaitingMessage {
    pub id: String,
    pub content: String,
    pub can_force: bool,
    pub forcing: bool,
    pub after_compaction: bool,
    pub hold_reason: Option<String>,
    pub origin_session_id: Option<String>,
    pub origin_title: Option<String>,
    pub via: Option<String>,
}

impl WaitingMessage {
    /// Held by the daemon until a compaction ends or a quota resets.
    pub fn held(&self) -> bool {
        self.after_compaction || self.hold_reason.as_deref() == Some("quota_reset")
    }
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct QuestionOption {
    pub label: String,
    pub description: String,
    pub recommended: bool,
}

/// Which project a changed workspace belongs to; the rest is read again.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct WorkspaceRef {
    pub project_id: String,
}

#[allow(clippy::large_enum_variant)]
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Event {
    TokenDelta {
        session_id: String,
        message_id: String,
        delta: String,
    },
    ThinkingDelta {
        session_id: String,
        message_id: String,
        delta: String,
    },
    ProviderRetry {
        session_id: String,
        message_id: String,
        attempt: u32,
        max_retries: u32,
        #[serde(default)]
        error: String,
        #[serde(default)]
        retry_in_seconds: u64,
    },
    ToolStarted {
        session_id: String,
        message_id: String,
        call_id: String,
        tool_name: String,
        #[serde(default)]
        arguments: Option<Value>,
    },
    ToolCompleted {
        session_id: String,
        message_id: String,
        call_id: String,
        #[serde(default)]
        is_error: bool,
        #[serde(default)]
        output: Option<String>,
    },
    QuestionRequested {
        session_id: String,
        #[serde(default)]
        message_id: String,
        call_id: String,
        question: String,
        #[serde(default)]
        options: Vec<QuestionOption>,
        #[serde(default)]
        multi: bool,
    },
    SessionCreated {
        session_id: String,
    },
    SessionDeleted {
        session_id: String,
    },
    SessionRenamed {
        session_id: String,
    },
    SessionReadChanged {
        session_id: String,
        unread: bool,
    },
    SessionStatusChanged {
        session_id: String,
        status: String,
    },
    SessionModelChanged {
        session_id: String,
        #[serde(default)]
        selected_model: Option<String>,
    },
    SessionAttentionChanged {
        session_id: String,
    },
    SessionHistoryChanged {
        session_id: String,
    },
    SessionMigrationStarted {
        session_id: String,
        #[serde(default)]
        headline: Option<String>,
    },
    SessionMigrationFinished {
        session_id: String,
    },
    SessionHandoffStarted {
        session_id: String,
        #[serde(default)]
        model: String,
        #[serde(default)]
        override_current: bool,
    },
    SessionCombineUpdated {
        #[serde(flatten)]
        job: super::combine::Job,
    },
    SessionCombineRemoved {
        job_id: String,
    },
    SessionCombineRetry {
        job_id: String,
        #[serde(flatten)]
        retry: super::compaction::ModelRetry,
    },
    SessionCombineQueued {
        job_id: String,
        waiting: bool,
    },
    SessionHandoffFinished {
        session_id: String,
    },
    SessionSummaryProgress {
        session_id: String,
        #[serde(default)]
        delta: String,
        #[serde(default)]
        thinking: bool,
        #[serde(default)]
        words: Option<u64>,
    },
    UtilityRetry {
        session_id: String,
        #[serde(default)]
        discard_preview: bool,
        attempt: u32,
        max_retries: u32,
        #[serde(default)]
        retry_in_seconds: u64,
        #[serde(default)]
        error: String,
    },
    UtilityQueued {
        session_id: String,
        #[serde(default)]
        waiting: bool,
    },
    CompactionStarted {
        session_id: String,
    },
    CompactionCompleted {
        session_id: String,
        #[serde(default)]
        summary: Option<String>,
        #[serde(default)]
        tokens_after: Option<u64>,
        #[serde(default)]
        compacted_message_count: Option<u64>,
    },
    SubagentSpawned {
        parent_session_id: String,
        child_session_id: String,
        #[serde(default)]
        call_id: Option<String>,
        #[serde(default)]
        agent: String,
        #[serde(default)]
        model_id: Option<String>,
    },
    SubagentCompleted {
        parent_session_id: String,
        child_session_id: String,
        #[serde(default)]
        success: bool,
        #[serde(default)]
        summary: Option<String>,
    },
    ProcessStarted {
        session_id: String,
        process: BackgroundProcessWire,
    },
    ProcessFinished {
        session_id: String,
        process: BackgroundProcessWire,
    },
    ProcessOutput {
        session_id: String,
        process_id: String,
        #[serde(default)]
        tail: String,
    },
    BotContextUpdateStarted {
        session_id: String,
        bot_id: String,
        #[serde(default)]
        trigger: String,
    },
    BotContextProgress {
        session_id: String,
        bot_id: String,
        #[serde(default)]
        trigger: String,
        #[serde(default)]
        stage: String,
        #[serde(default)]
        chunk: u32,
        #[serde(default)]
        chunks: u32,
        #[serde(default)]
        retry: Option<crate::model::compaction::ModelRetry>,
        #[serde(default)]
        queued: bool,
    },
    BotContextUpdateFinished {
        session_id: String,
        bot_id: String,
        #[serde(default)]
        trigger: String,
        #[serde(default)]
        ok: bool,
        #[serde(default)]
        error: Option<String>,
    },
    BotContextChanged {
        session_id: String,
        bot_id: String,
        #[serde(default)]
        version: u64,
    },
    TurnCompleted {
        session_id: String,
    },
    ErrorOccurred {
        #[serde(default)]
        session_id: Option<String>,
        message: String,
    },
    MessageAdded {
        session_id: String,
        message_id: String,
        role: String,
        content: String,
    },
    UserMessageAdded {
        session_id: String,
        message_id: String,
        content: String,
        #[serde(default)]
        origin_session_id: Option<String>,
        #[serde(default)]
        origin_title: Option<String>,
        #[serde(default)]
        via: Option<String>,
    },
    WaitingMessagesChanged {
        session_id: String,
        messages: Vec<WaitingMessage>,
        #[serde(default)]
        taken: Vec<String>,
    },
    BotAccessChanged {
        session_id: String,
    },
    /// Pinned or moved to another workspace.
    SessionMetadataChanged {
        session_id: String,
    },
    WorkspaceCreated {
        workspace: WorkspaceRef,
    },
    WorkspaceUpdated {
        workspace: WorkspaceRef,
    },
    WorkspaceDeleted {
        #[serde(default)]
        workspace_id: String,
        #[serde(default)]
        project_id: String,
    },
    UiStateChanged {
        #[serde(default)]
        revision: Option<u64>,
        #[serde(default)]
        state: Option<crate::model::sidebar::types::UiState>,
    },
    /// A schedule was added, changed, removed or ran.
    AutomationUpdated {},
    /// An automation run started or changed status.
    AutomationRun {},
    /// A bot's agent mailbox changed: its settings or what a check found.
    MailboxChanged {},
    /// A long-term memory reflection run started.
    ReflectionStarted {},
    /// A long-term memory reflection run ended; its runs and memories are read again.
    ReflectionFinished {},
    /// The tokens of a finished step.
    StepProgress {
        session_id: String,
        #[serde(default)]
        token_usage: crate::model::types::TokenUsage,
    },
    WatchdogStatus {
        session_id: String,
        #[serde(default)]
        enabled: bool,
        #[serde(default)]
        available: bool,
        #[serde(default)]
        frequency_seconds: Option<u64>,
        #[serde(default)]
        running: bool,
    },
    ProjectCompactionSettings {
        session_id: String,
        #[serde(default)]
        model: Option<String>,
        #[serde(default)]
        context_limit: Option<u64>,
        #[serde(default)]
        session_model_context_window: Option<u64>,
        #[serde(default)]
        custom_prompt: bool,
        #[serde(default)]
        settings_valid: bool,
    },
    /// A provider's usage snapshot was refreshed.
    UsageUpdated {
        #[serde(default)]
        provider: String,
    },
    #[serde(other)]
    Other,
}

pub fn parse(text: &str) -> Option<ServerMessage> {
    serde_json::from_str(text).ok()
}
