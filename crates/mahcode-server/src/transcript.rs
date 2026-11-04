//! Structured JSONL transcript engine.
//!
//! [`TranscriptManager`] records full step trajectories (prompts, thinking
//! traces, tool executions, token metrics) and overseer evaluation histories
//! as append-only JSON Lines files: `<session_id>.jsonl` for steps and
//! `<session_id>.overseer.jsonl` for overseer runs. Every record is a single
//! serialized JSON object terminated by `\n`, so the files are resilient to
//! concurrent appends and can be read back incrementally. The base directory
//! is created lazily on the first append.

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use tracing::warn;

use crate::error::ServerError;
use mahcode_core::{Role, SessionId, TokenUsage, ToolCall};

// ---------------------------------------------------------------------------
// Transcript entry
// ---------------------------------------------------------------------------

/// A single step in a session's append-only JSONL transcript.
///
/// Records one step of the agent trajectory: the model turn (role, content,
/// optional thinking trace), any tool invocations requested, token
/// accounting, and step timing.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TranscriptEntry {
    /// Zero-based index of the step within the session.
    pub step_index: usize,
    /// Wall-clock time the step was recorded.
    pub timestamp: DateTime<Utc>,
    /// Author of the step (`system`, `user`, `assistant`, or `tool`).
    pub role: Role,
    /// Text content of the step.
    pub content: String,
    /// Model reasoning trace, when the provider exposes one.
    pub thinking: Option<String>,
    /// Tool invocations requested by this step, if any.
    pub tool_calls: Vec<ToolCall>,
    /// Token accounting for the turn that produced this step, if reported.
    pub token_usage: Option<TokenUsage>,
    /// Wall-clock duration of the step in milliseconds, if timed.
    pub duration_ms: Option<u64>,
}

// ---------------------------------------------------------------------------
// Transcript manager
// ---------------------------------------------------------------------------

/// Append-only JSONL transcript store for a single session namespace.
///
/// All step records for a session live in `<base_dir>/<session_id>.jsonl`;
/// overseer evaluation runs live alongside in
/// `<base_dir>/<session_id>.overseer.jsonl`. The base directory is created
/// lazily on the first append.
#[derive(Clone, Debug)]
pub struct TranscriptManager {
    base_dir: PathBuf,
}

impl TranscriptManager {
    /// Create a [`TranscriptManager`] whose files live under `base_dir`.
    pub fn new(base_dir: impl Into<PathBuf>) -> Self {
        Self {
            base_dir: base_dir.into(),
        }
    }

    /// Path of the step transcript for `session_id`.
    pub fn session_path(&self, session_id: &SessionId) -> PathBuf {
        self.base_dir.join(format!("{session_id}.jsonl"))
    }

    /// Path of the overseer run log for `session_id`.
    pub fn overseer_path(&self, session_id: &SessionId) -> PathBuf {
        self.base_dir.join(format!("{session_id}.overseer.jsonl"))
    }

    /// Ensure the base directory exists, creating it (and any missing
    /// parents) if necessary.
    fn ensure_dir(&self) -> Result<(), ServerError> {
        fs::create_dir_all(&self.base_dir)?;
        Ok(())
    }

    /// Append a single step entry to `<session_id>.jsonl`.
    ///
    /// Creates the base directory on first use. The entry is serialized to
    /// one JSON line terminated by `\n`.
    pub fn append_step(
        &self,
        session_id: &SessionId,
        entry: &TranscriptEntry,
    ) -> Result<(), ServerError> {
        self.ensure_dir()?;
        append_json_line(&self.session_path(session_id), entry)
    }

    /// Read every step entry of `<session_id>.jsonl` in append order
    /// (oldest first).
    ///
    /// Returns an empty vector when the transcript file does not yet exist.
    /// When `limit` is `Some(n)`, only the last `n` entries are returned.
    /// Corrupted lines are skipped with a warning so a single bad write
    /// cannot hide the rest of the transcript.
    pub fn read_steps(
        &self,
        session_id: &SessionId,
        limit: Option<usize>,
    ) -> Result<Vec<TranscriptEntry>, ServerError> {
        let mut entries = read_jsonl(&self.session_path(session_id))?;
        if let Some(limit) = limit {
            let skip = entries.len().saturating_sub(limit);
            entries.drain(..skip);
        }
        Ok(entries)
    }

    /// Append a single overseer run record to
    /// `<session_id>.overseer.jsonl`.
    ///
    /// Creates the base directory on first use. The record is serialized to
    /// one JSON line terminated by `\n`.
    pub fn append_overseer_run(
        &self,
        session_id: &SessionId,
        record: &crate::OverseerRunRecord,
    ) -> Result<(), ServerError> {
        self.ensure_dir()?;
        append_json_line(&self.overseer_path(session_id), record)
    }

    /// Read every overseer run record of
    /// `<session_id>.overseer.jsonl` in append order (oldest first).
    ///
    /// Returns an empty vector when the log file does not yet exist. When
    /// `limit` is `Some(n)`, only the last `n` records are returned.
    pub fn read_overseer_runs(
        &self,
        session_id: &SessionId,
        limit: Option<usize>,
    ) -> Result<Vec<crate::OverseerRunRecord>, ServerError> {
        let mut records = read_jsonl(&self.overseer_path(session_id))?;
        if let Some(limit) = limit {
            let skip = records.len().saturating_sub(limit);
            records.drain(..skip);
        }
        Ok(records)
    }

    /// Remove persisted transcript files for a session tree before deleting its rows.
    pub fn delete_sessions(&self, session_ids: &[SessionId]) -> Result<(), ServerError> {
        for session_id in session_ids {
            for path in [
                self.session_path(session_id),
                self.overseer_path(session_id),
            ] {
                match fs::remove_file(&path) {
                    Ok(()) => {}
                    Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                    Err(error) => return Err(error.into()),
                }
            }
        }
        Ok(())
    }
}

// ---------------------------------------------------------------------------
// JSONL helpers
// ---------------------------------------------------------------------------

/// Append one JSON-serialized record as a single line to `path`, creating
/// the file if it does not exist.
fn append_json_line<T: Serialize>(path: &Path, value: &T) -> Result<(), ServerError> {
    let mut file = fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)?;
    let line = serde_json::to_string(value)?;
    writeln!(file, "{line}")?;
    Ok(())
}

/// Deserialize every non-empty line of `path` as `T`, in file order.
///
/// A missing file yields an empty vector; a corrupted line is skipped with
/// a warning so a single bad write cannot hide the rest of the file.
fn read_jsonl<T>(path: &Path) -> Result<Vec<T>, ServerError>
where
    T: for<'de> Deserialize<'de>,
{
    let contents = match fs::read_to_string(path) {
        Ok(contents) => contents,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(error.into()),
    };
    let mut records = Vec::new();
    for (line_no, line) in contents.lines().enumerate() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        match serde_json::from_str(line) {
            Ok(record) => records.push(record),
            Err(error) => {
                warn!(
                    "skipping corrupted JSONL line {} in {:?}: {error}",
                    line_no + 1,
                    path
                );
            }
        }
    }
    Ok(records)
}
