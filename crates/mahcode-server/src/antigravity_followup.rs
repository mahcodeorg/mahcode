//! Follow-up watcher for Antigravity sessions.
//!
//! When Antigravity wakes itself after a background task finishes, its reply
//! arrives as a new transcript step *outside* mahcode's turn. Nothing sees it
//! until the session is reopened. This watcher tails the AG transcript after
//! a turn ends and, when growth is detected, applies task signals to the
//! process registry and syncs new assistant messages into the session
//! history, publishing [`SessionHistoryChanged`](mahcode_core::SystemEvent::SessionHistoryChanged)
//! so the live frontend reflects them.

use std::collections::HashSet;
use std::io::{Read, Seek};
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use mahcode_core::{ProcessEngine, ProcessHost, SessionId, SystemEvent};
use serde_json::Value;

use crate::antigravity_history::{sync_antigravity_history_from_path, transcript_path};
use crate::antigravity_tasks::apply_task_messages;
use crate::AppState;

/// One watcher per session at a time: a second `spawn_followup_watcher` call
/// while one is active is a no-op.
static FOLLOWUP_SESSIONS: OnceLock<Mutex<HashSet<SessionId>>> = OnceLock::new();

fn followup_sessions() -> &'static Mutex<HashSet<SessionId>> {
    FOLLOWUP_SESSIONS.get_or_init(Default::default)
}

/// Timing and path knobs for the watcher. The transcript path and poll
/// interval are injectable so tests can use a temp dir and a short interval.
pub struct FollowupConfig {
    /// Antigravity conversation id (used to derive stable tool-call ids when
    /// syncing history; must match the live path's ids).
    pub conv_id: String,
    /// Antigravity transcript file to tail.
    pub transcript: PathBuf,
    /// Poll interval between checks.
    pub poll: Duration,
    /// Maximum lifetime of the watcher before it exits unconditionally.
    pub max_lifetime: Duration,
}

impl FollowupConfig {
    /// Production constructor: the transcript for `conv_id`, a 2 s poll and a
    /// 2 h maximum lifetime.
    pub fn for_conversation(conv_id: &str) -> Option<Self> {
        let transcript = transcript_path(conv_id)?;
        Some(Self {
            conv_id: conv_id.to_string(),
            transcript,
            poll: Duration::from_secs(2),
            max_lifetime: Duration::from_secs(2 * 60 * 60),
        })
    }
}

/// Spawn a follow-up watcher for `session_id` whose Antigravity conversation
/// is `conv_id`. Returns `true` when a watcher was actually started, `false`
/// when one is already active for the session.
pub fn spawn_followup_watcher(state: AppState, session_id: SessionId, conv_id: String) -> bool {
    let Some(config) = FollowupConfig::for_conversation(&conv_id) else {
        tracing::warn!(%session_id, %conv_id, "no antigravity transcript path; not watching");
        return false;
    };
    spawn_watcher(state, session_id, config)
}

/// Spawn a follow-up watcher with an explicit config (tests use this to inject
/// a temp transcript path and a short poll interval). Returns `true` when a
/// watcher was actually started, `false` when one is already active.
pub(crate) fn spawn_watcher(
    state: AppState,
    session_id: SessionId,
    config: FollowupConfig,
) -> bool {
    // One watcher per session: register and bail if already present.
    let mut sessions = followup_sessions().lock().expect("followup set lock poisoned");
    if !sessions.insert(session_id) {
        return false;
    }
    drop(sessions);

    let conv_id = config.conv_id.clone();
    let config = std::sync::Arc::new(config);
    tokio::spawn(watch_loop(config, state, session_id, conv_id));
    true
}

async fn watch_loop(
    config: std::sync::Arc<FollowupConfig>,
    state: AppState,
    session_id: SessionId,
    conv_id: String,
) {
    let started = Instant::now();
    let mut offset = config
        .transcript
        .metadata()
        .map(|m| m.len())
        .unwrap_or(0);
    // Partial last line carried across ticks.
    let mut remainder = String::new();
    let mut idle_ticks = 0u32;

    loop {
        // Stop after the maximum lifetime.
        if started.elapsed() >= config.max_lifetime {
            tracing::info!(%session_id, "followup watcher reached max lifetime");
            break;
        }

        // While a mahcode turn is running for this session, the live path
        // persists output itself; skip this tick.
        if is_session_running(&state, session_id) {
            idle_ticks = 0;
            tokio::time::sleep(config.poll).await;
            continue;
        }

        let (grew, new_content) = match poll_transcript(&config.transcript, &mut offset, &mut remainder) {
            Ok(result) => result,
            Err(error) => {
                tracing::warn!(%session_id, %error, "failed to read transcript");
                (false, String::new())
            }
        };

        if grew {
            idle_ticks = 0;
            // Apply every task signal (completion / restart notice) carried by
            // the new transcript lines to the process registry.
            apply_task_messages(&state.processes, session_id, &new_content);
            // Sync any new assistant messages into history. Idempotent.
            match sync_antigravity_history_from_path(&state.db, &session_id, &conv_id, &config.transcript) {
                Ok(n) if n > 0 => {
                    let _ = state.event_bus.publish(SystemEvent::SessionHistoryChanged { session_id });
                }
                Ok(_) => {}
                Err(error) => {
                    tracing::warn!(%session_id, %error, "failed to sync antigravity history");
                }
            }
        } else {
            idle_ticks += 1;
        }

        // Exit when there are no running AG processes for the session and the
        // transcript has not grown for 3 consecutive ticks.
        let running_ag = state
            .processes
            .list(session_id)
            .into_iter()
            .any(|p| p.engine == ProcessEngine::Antigravity && p.is_running());
        if !running_ag && idle_ticks >= 3 {
            tracing::info!(%session_id, "followup watcher idle; exiting");
            break;
        }

        tokio::time::sleep(config.poll).await;
    }

    // Unregister this session so a future watcher can be started.
    let mut sessions = followup_sessions().lock().expect("followup set lock poisoned");
    sessions.remove(&session_id);
}

/// Whether the session currently has a mahcode turn running (DB status
/// `Running`). The live path handles history while a turn runs.
fn is_session_running(state: &AppState, session_id: SessionId) -> bool {
    match state.db.get_session(&session_id) {
        Ok(Some(session)) => session.status == mahcode_core::SessionStatus::Running,
        Ok(None) => false,
        Err(error) => {
            tracing::warn!(%session_id, %error, "failed to read session status");
            false
        }
    }
}

/// Read only the bytes appended to `path` since `offset`, returning whether the
/// file grew and the concatenated `content` of all complete new lines (for
/// task-signal application). A partial final line is kept in `remainder` for
/// the next call. `offset` is advanced past every consumed byte.
fn poll_transcript(
    path: &PathBuf,
    offset: &mut u64,
    remainder: &mut String,
) -> std::io::Result<(bool, String)> {
    let metadata = match std::fs::metadata(path) {
        Ok(m) => m,
        Err(ref e) if e.kind() == std::io::ErrorKind::NotFound => return Ok((false, String::new())),
        Err(e) => return Err(e),
    };
    let len = metadata.len();
    if len == *offset {
        return Ok((false, String::new()));
    }
    let mut file = std::fs::File::open(path)?;
    file.seek(std::io::SeekFrom::Start(*offset))?;
    let mut new_bytes = Vec::new();
    file.take(len - *offset).read_to_end(&mut new_bytes)?;
    *offset = len;

    // Prepend any unprocessed partial line from the previous tick.
    let mut buf = String::new();
    if !remainder.is_empty() {
        buf.push_str(remainder);
        remainder.clear();
    }
    buf.push_str(&String::from_utf8_lossy(&new_bytes));

    let mut grew = false;
    let mut content_parts = Vec::new();
    let mut complete_end = 0;
    for (i, byte) in buf.bytes().enumerate() {
        if byte == b'\n' {
            complete_end = i + 1;
            grew = true;
        }
    }
    if complete_end > 0 {
        let complete = &buf[..complete_end];
        *remainder = buf[complete_end..].to_string();
        for line in complete.lines() {
            if let Ok(value) = serde_json::from_str::<Value>(line) {
                if let Some(content) = value.get("content").and_then(|v| v.as_str()) {
                    content_parts.push(content.to_string());
                }
            }
        }
        return Ok((true, content_parts.join("\n")));
    }
    // No newline: these bytes are a partial line; keep them for next time.
    *remainder = buf;
    Ok((grew, String::new()))
}

#[cfg(test)]
#[path = "antigravity_followup_tests.rs"]
mod antigravity_followup_tests;
