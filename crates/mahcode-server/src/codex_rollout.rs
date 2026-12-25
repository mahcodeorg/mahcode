//! Reader for Codex CLI rollout files.
//!
//! Codex writes one JSONL rollout per thread at
//! `$CODEX_HOME/sessions/YYYY/MM/DD/rollout-<timestamp>-<thread_id>.jsonl`.
//! `event_msg` lines with `payload.type == "token_count"` carry the real
//! per-call context size (`info.last_token_usage.input_tokens`), the model's
//! context window and the account's `rate_limits`. `codex exec --json`'s
//! `turn.completed.usage` only reports the sum over every model call in the
//! turn, which is useless as a context gauge.
//!
//! Everything here is defensive: unknown shapes and malformed lines are
//! skipped, and only the tail of large files is read.

use std::collections::HashMap;
use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

use serde_json::Value;

/// Bytes read from the end of a rollout file.
pub const TAIL_BYTES: u64 = 256 * 1024;

/// Real context of the last model call of a thread.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RolloutContext {
    /// `last_token_usage.input_tokens`: the prompt size of the latest call.
    pub context_tokens: u64,
    /// `model_context_window`, when reported.
    pub context_window: Option<u64>,
}

/// `$CODEX_HOME/sessions`.
pub fn sessions_dir() -> Option<PathBuf> {
    crate::codex_discovery::codex_home().map(|home| home.join("sessions"))
}

/// Child directories of `dir`, newest name first (date dirs sort lexically).
fn subdirs_desc(dir: &Path) -> Vec<PathBuf> {
    let mut dirs: Vec<PathBuf> = fs::read_dir(dir)
        .map(|rd| rd.flatten().map(|e| e.path()).filter(|p| p.is_dir()).collect())
        .unwrap_or_default();
    dirs.sort();
    dirs.reverse();
    dirs
}

/// `sessions/YYYY/MM/DD` day directories, newest first.
fn day_dirs_desc(sessions: &Path) -> Vec<PathBuf> {
    subdirs_desc(sessions)
        .iter()
        .flat_map(|year| subdirs_desc(year))
        .flat_map(|month| subdirs_desc(&month))
        .collect()
}

fn jsonl_files(dir: &Path) -> Vec<PathBuf> {
    fs::read_dir(dir)
        .map(|rd| {
            rd.flatten()
                .map(|e| e.path())
                .filter(|p| p.is_file() && p.extension().is_some_and(|x| x == "jsonl"))
                .collect()
        })
        .unwrap_or_default()
}

/// Rollout file of `thread_id` under `sessions`, searching newest days first.
pub fn find_rollout_in(sessions: &Path, thread_id: &str) -> Option<PathBuf> {
    if thread_id.is_empty() {
        return None;
    }
    let suffix = format!("-{thread_id}.jsonl");
    day_dirs_desc(sessions).into_iter().find_map(|day| {
        jsonl_files(&day)
            .into_iter()
            .find(|p| p.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.ends_with(&suffix)))
    })
}

fn path_cache() -> &'static Mutex<HashMap<String, PathBuf>> {
    static CACHE: OnceLock<Mutex<HashMap<String, PathBuf>>> = OnceLock::new();
    CACHE.get_or_init(Mutex::default)
}

/// Cached [`find_rollout_in`] for the default `$CODEX_HOME`.
pub fn find_rollout(thread_id: &str) -> Option<PathBuf> {
    if let Ok(cache) = path_cache().lock()
        && let Some(path) = cache.get(thread_id).filter(|p| p.is_file())
    {
        return Some(path.clone());
    }
    let path = sessions_dir()
        .and_then(|sessions| find_rollout_in(&sessions, thread_id))
        // A locked bot's threads are kept in its session's directory.
        .or_else(|| {
            crate::personal::engine_home::rollout(&crate::daemon::default_data_dir(), thread_id)
        })?;
    if let Ok(mut cache) = path_cache().lock() {
        cache.insert(thread_id.to_string(), path.clone());
    }
    Some(path)
}

/// The last `max` bytes of `path` as text, dropping a leading partial line.
pub fn read_tail(path: &Path, max: u64) -> Option<String> {
    let mut file = File::open(path).ok()?;
    let len = file.metadata().ok()?.len();
    let start = len.saturating_sub(max);
    file.seek(SeekFrom::Start(start)).ok()?;
    let mut buf = Vec::new();
    file.read_to_end(&mut buf).ok()?;
    let text = String::from_utf8_lossy(&buf).into_owned();
    if start == 0 {
        return Some(text);
    }
    Some(text.split_once('\n').map(|(_, rest)| rest.to_string()).unwrap_or_default())
}

/// `token_count` payloads of `text`, newest first, with their line timestamps.
fn token_counts_rev(text: &str) -> impl Iterator<Item = (Value, Option<String>)> + '_ {
    text.lines().rev().filter_map(|line| {
        let value: Value = serde_json::from_str(line.trim()).ok()?;
        let payload = value.get("payload")?;
        if payload.get("type").and_then(Value::as_str) != Some("token_count") {
            return None;
        }
        let ts = value.get("timestamp").and_then(Value::as_str).map(str::to_string);
        Some((payload.clone(), ts))
    })
}

/// Context of the last `token_count` with non-null `info` in `text`.
pub fn last_context(text: &str) -> Option<RolloutContext> {
    token_counts_rev(text).find_map(|(payload, _)| {
        let info = payload.get("info").filter(|i| i.is_object())?;
        let context_tokens = info.pointer("/last_token_usage/input_tokens").and_then(Value::as_u64)?;
        let context_window = info.get("model_context_window").and_then(Value::as_u64);
        Some(RolloutContext { context_tokens, context_window })
    })
}

/// Latest non-null `rate_limits` object in `text`, with its line timestamp.
pub fn last_rate_limits(text: &str) -> Option<(Value, Option<String>)> {
    token_counts_rev(text).find_map(|(payload, ts)| {
        let limits = payload.get("rate_limits").filter(|r| r.is_object())?;
        let has_window = ["primary", "secondary"].iter().any(|k| limits.get(*k).is_some_and(Value::is_object));
        has_window.then(|| (limits.clone(), ts))
    })
}

/// Real context of `thread_id` from its rollout on disk.
pub fn thread_context(thread_id: &str) -> Option<RolloutContext> {
    last_context(&read_tail(&find_rollout(thread_id)?, TAIL_BYTES)?)
}

/// Up to `limit` rollout files under `sessions`, most recently modified first
/// (only the newest few day directories are scanned).
pub fn recent_rollouts(sessions: &Path, limit: usize) -> Vec<PathBuf> {
    let mut files: Vec<(std::time::SystemTime, PathBuf)> = day_dirs_desc(sessions)
        .into_iter()
        .take(3)
        .flat_map(|day| jsonl_files(&day))
        .filter_map(|p| Some((fs::metadata(&p).ok()?.modified().ok()?, p)))
        .collect();
    files.sort_by_key(|f| std::cmp::Reverse(f.0));
    files.into_iter().take(limit).map(|(_, p)| p).collect()
}

#[cfg(test)]
#[path = "codex_rollout_tests.rs"]
mod codex_rollout_tests;
