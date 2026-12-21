//! One-time backfill of `context_tokens` for Claude Code sessions whose newest
//! assistant message predates the field.
//!
//! Claude Code keeps its own transcript per conversation at
//! `<config dir>/projects/<escaped cwd>/<conversation id>.jsonl`; every
//! `assistant` entry carries the prompt usage of one API call. The last
//! top-level (non-sidechain) entry is the session's current context size.
//! The work is bounded: a capped number of sessions per run, only the tail of
//! each transcript is read, and each DB write is a single small statement.

use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use rusqlite::params;
use serde_json::Value;

use uuid::Uuid;

use crate::db::Database;

/// Most sessions examined per run.
const MAX_SESSIONS: usize = 200;
/// Bytes read from the end of each transcript.
const TAIL_BYTES: u64 = 4 * 1024 * 1024;

/// Outcome counters of one backfill run.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct BackfillReport {
    pub candidates: usize,
    pub updated: usize,
    pub skipped: usize,
}

/// Claude Code's `projects` directory (`$CLAUDE_CONFIG_DIR` or `~/.claude`).
fn projects_dir() -> Option<PathBuf> {
    let base = match std::env::var_os("CLAUDE_CONFIG_DIR") {
        Some(dir) => PathBuf::from(dir),
        None => PathBuf::from(std::env::var_os("HOME")?).join(".claude"),
    };
    Some(base.join("projects"))
}

/// Run the backfill on a blocking thread; never delays daemon start.
pub(crate) fn spawn_backfill(db: Arc<Database>) {
    let Some(dir) = projects_dir() else { return };
    tokio::task::spawn_blocking(move || {
        let report = run_backfill(&db, &dir, MAX_SESSIONS);
        tracing::info!(
            candidates = report.candidates,
            updated = report.updated,
            skipped = report.skipped,
            "claude context backfill finished"
        );
    });
}

/// Backfill up to `max_sessions` sessions, reading transcripts under `projects`.
pub(crate) fn run_backfill(db: &Database, projects: &Path, max_sessions: usize) -> BackfillReport {
    let mut report = BackfillReport::default();
    let Ok(candidates) = candidates(db, max_sessions) else { return report };
    report.candidates = candidates.len();
    for (message_id, conversation_id) in candidates {
        let Some(tokens) = find_transcript(projects, &conversation_id).and_then(|p| last_context(&p)) else {
            report.skipped += 1;
            continue;
        };
        match stamp(db, message_id, tokens) {
            Ok(true) => report.updated += 1,
            _ => report.skipped += 1,
        }
    }
    report
}

/// `(message id, conversation id)` of each Claude Code session's newest
/// assistant message that lacks `context_tokens`, newest first.
fn candidates(db: &Database, limit: usize) -> rusqlite::Result<Vec<(Uuid, String)>> {
    let conn = db.lock();
    let mut stmt = conn.prepare(
        "SELECT m.id, b.conversation_id
         FROM session_engine_bindings b
         JOIN messages m ON m.id = (
           SELECT m2.id FROM messages m2
            WHERE m2.session_id = b.session_id AND m2.role = 'assistant' AND m2.token_usage IS NOT NULL
            ORDER BY m2.created_at DESC, m2.rowid DESC LIMIT 1)
         WHERE b.engine = 'claude_code'
           AND json_extract(m.token_usage, '$.context_tokens') IS NULL
         ORDER BY m.created_at DESC LIMIT ?1",
    )?;
    stmt.query_map(params![limit as i64], |row| Ok((row.get(0)?, row.get(1)?)))?.collect()
}

fn stamp(db: &Database, message_id: Uuid, tokens: u64) -> rusqlite::Result<bool> {
    let conn = db.lock();
    let changed = conn.execute(
        "UPDATE messages SET token_usage = json_set(token_usage, '$.context_tokens', ?1)
         WHERE id = ?2 AND json_extract(token_usage, '$.context_tokens') IS NULL",
        params![tokens as i64, message_id],
    )?;
    Ok(changed > 0)
}

/// `<projects>/<any project dir>/<conversation id>.jsonl`, when it exists.
fn find_transcript(projects: &Path, conversation_id: &str) -> Option<PathBuf> {
    if conversation_id.is_empty() || conversation_id.contains(['/', '\\']) || conversation_id.contains("..") {
        return None;
    }
    let file = format!("{conversation_id}.jsonl");
    std::fs::read_dir(projects)
        .ok()?
        .flatten()
        .map(|entry| entry.path().join(&file))
        .find(|path| path.is_file())
}

/// Prompt size (input + cache read + cache write) of the last non-sidechain
/// assistant entry within the transcript's tail.
fn last_context(path: &Path) -> Option<u64> {
    let mut file = File::open(path).ok()?;
    let len = file.metadata().ok()?.len();
    let start = len.saturating_sub(TAIL_BYTES);
    file.seek(SeekFrom::Start(start)).ok()?;
    let mut bytes = Vec::new();
    file.take(TAIL_BYTES).read_to_end(&mut bytes).ok()?;
    let text = String::from_utf8_lossy(&bytes);
    let mut lines = text.lines();
    if start > 0 {
        lines.next(); // first line is probably cut mid-way
    }
    lines
        .rev()
        .filter_map(|line| serde_json::from_str::<Value>(line).ok())
        .find_map(|entry| entry_context(&entry))
}

fn entry_context(entry: &Value) -> Option<u64> {
    if entry.get("type").and_then(Value::as_str) != Some("assistant")
        || entry.get("isSidechain").and_then(Value::as_bool).unwrap_or(false)
    {
        return None;
    }
    let usage = entry.pointer("/message/usage")?;
    let n = |key: &str| usage.get(key).and_then(Value::as_u64).unwrap_or(0);
    let total = n("input_tokens") + n("cache_read_input_tokens") + n("cache_creation_input_tokens");
    (total > 0).then_some(total)
}

#[cfg(test)]
#[path = "claude_context_backfill_tests.rs"]
mod claude_context_backfill_tests;
