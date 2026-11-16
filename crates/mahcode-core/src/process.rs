//! Background process records and the host contract tools use to track them.
//!
//! A [`BackgroundProcess`] is one long-running command started by an agent —
//! a native `shell` invocation that outlived its turn, or a background task
//! reported by an external engine (Antigravity, Claude Code). The daemon owns
//! the registry; tools reach it through the object-safe [`ProcessHost`] trait
//! carried on [`crate::ToolContext::process_host`], so `mahcode-tools` never
//! depends on the server crate.

use std::path::PathBuf;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::model::SessionId;

/// Which agent engine started a background process.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProcessEngine {
    /// Started by a native mahcode tool (the `shell` tool).
    Native,
    /// Background task reported by an Antigravity session.
    Antigravity,
    /// Background Bash command reported by a Claude Code session.
    ClaudeCode,
}

impl ProcessEngine {
    /// Stable wire / database spelling (`"native"`, `"antigravity"`, `"claude_code"`).
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Native => "native",
            Self::Antigravity => "antigravity",
            Self::ClaudeCode => "claude_code",
        }
    }

    /// Parse the spelling produced by [`ProcessEngine::as_str`].
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "native" => Some(Self::Native),
            "antigravity" => Some(Self::Antigravity),
            "claude_code" => Some(Self::ClaudeCode),
            _ => None,
        }
    }
}

/// Lifecycle state of a background process.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProcessStatus {
    /// Still executing.
    Running,
    /// Exited on its own (see `exit_code`).
    Exited,
    /// Terminated through an explicit kill request.
    Killed,
    /// No longer observable (e.g. the daemon restarted and the pid is gone).
    Lost,
}

impl ProcessStatus {
    /// Stable wire / database spelling (`"running"`, `"exited"`, …).
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Running => "running",
            Self::Exited => "exited",
            Self::Killed => "killed",
            Self::Lost => "lost",
        }
    }

    /// Parse the spelling produced by [`ProcessStatus::as_str`].
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "running" => Some(Self::Running),
            "exited" => Some(Self::Exited),
            "killed" => Some(Self::Killed),
            "lost" => Some(Self::Lost),
            _ => None,
        }
    }

    /// `true` for every state except [`ProcessStatus::Running`].
    pub fn is_terminal(self) -> bool {
        self != Self::Running
    }
}

/// One tracked long-running command.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BackgroundProcess {
    /// `"bp_<uuid>"` for native processes, the engine's own id otherwise.
    pub id: String,
    /// Session that started the process.
    pub session_id: SessionId,
    /// Engine that started the process.
    pub engine: ProcessEngine,
    /// Display command (untruncated).
    pub command: String,
    /// Working directory, when known.
    #[serde(default)]
    pub cwd: Option<String>,
    /// Current lifecycle state.
    pub status: ProcessStatus,
    /// Exit status once known.
    #[serde(default)]
    pub exit_code: Option<i32>,
    /// OS pid (also the process-group id for native processes).
    #[serde(default)]
    pub pid: Option<u32>,
    /// When the process started.
    pub started_at: DateTime<Utc>,
    /// When the process reached a terminal state.
    #[serde(default)]
    pub ended_at: Option<DateTime<Utc>>,
    /// Combined stdout/stderr log file.
    pub log_path: PathBuf,
    /// Whether `kill` is supported (native only for now).
    pub killable: bool,
    /// Native leftover that escaped the process group (best effort).
    #[serde(default)]
    pub detached: bool,
    /// Tool call that started the process, linking transcript card and panel.
    #[serde(default)]
    pub tool_call_id: Option<String>,
}

impl BackgroundProcess {
    /// A fresh running native record with a `bp_<uuid>` id. `log_path` is left
    /// empty; [`ProcessHost::register`] fills it with
    /// [`ProcessHost::log_path_for`].
    pub fn native(session_id: SessionId, command: impl Into<String>) -> Self {
        Self::new(
            format!("bp_{}", Uuid::new_v4().simple()),
            session_id,
            ProcessEngine::Native,
            command,
        )
    }

    /// A fresh running record with an explicit id and engine. Native records
    /// are killable by default; engine records are not.
    pub fn new(
        id: impl Into<String>,
        session_id: SessionId,
        engine: ProcessEngine,
        command: impl Into<String>,
    ) -> Self {
        Self {
            id: id.into(),
            session_id,
            engine,
            command: command.into(),
            cwd: None,
            status: ProcessStatus::Running,
            exit_code: None,
            pid: None,
            started_at: Utc::now(),
            ended_at: None,
            log_path: PathBuf::new(),
            killable: engine == ProcessEngine::Native,
            detached: false,
            tool_call_id: None,
        }
    }

    /// `true` while the process is [`ProcessStatus::Running`].
    pub fn is_running(&self) -> bool {
        self.status == ProcessStatus::Running
    }
}

/// Host-side registry of background processes, implemented by the daemon.
///
/// Object-safe and synchronous: every method returns promptly (kill
/// escalation runs in the background), so tools can call it from async code.
pub trait ProcessHost: Send + Sync {
    /// Track `process`, persist it and announce it. An empty `log_path` is
    /// replaced by [`ProcessHost::log_path_for`]. Returns the stored record.
    fn register(&self, process: BackgroundProcess) -> Result<BackgroundProcess, String>;

    /// Append output bytes to the process log (native processes whose output
    /// the host captures) and publish a throttled output event.
    fn append_output(&self, id: &str, bytes: &[u8]);

    /// Poll the record's `log_path` for growth (for logs written by someone
    /// else) and publish throttled output events until the process finishes.
    fn watch_log(&self, id: &str);

    /// Move a running process to a terminal `status`. Returns the final
    /// record, or `None` when the id is unknown. Finishing an already
    /// terminal record keeps its status and only fills a missing exit code.
    fn finish(
        &self,
        id: &str,
        status: ProcessStatus,
        exit_code: Option<i32>,
    ) -> Option<BackgroundProcess>;

    /// Look up one record.
    fn get(&self, id: &str) -> Option<BackgroundProcess>;

    /// Every process of `session_id`, newest first.
    fn list(&self, session_id: SessionId) -> Vec<BackgroundProcess>;

    /// The last `max_bytes` of the log (lossy UTF-8), or `None` when unknown.
    fn tail(&self, id: &str, max_bytes: usize) -> Option<String>;

    /// Terminate a killable running process (SIGTERM to its group, SIGKILL
    /// after a grace period) and mark it [`ProcessStatus::Killed`].
    fn kill(&self, id: &str) -> Result<BackgroundProcess, String>;

    /// Where the host expects the log of process `id` to live.
    fn log_path_for(&self, id: &str) -> PathBuf;

    /// Note that the tool which started `id` already reported its completion
    /// in its own result, so the host must not wake the session when it
    /// finishes. Call before [`ProcessHost::finish`]. Default: no-op.
    fn mark_reported(&self, id: &str) {
        let _ = id;
    }
}

#[cfg(test)]
#[path = "process_tests.rs"]
mod process_tests;
