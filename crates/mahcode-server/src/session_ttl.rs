//! Session inactivity TTL: MCP-side validation and tools, plus the background
//! sweeper that deletes expired session trees.
//!
//! A TTL is stored on a top-level session (`sessions.ttl_seconds`). The
//! session's last activity is the newest timestamp anywhere in its tree (see
//! [`crate::Database::tree_last_activity`]), so an active subagent keeps its
//! parent alive. Expired idle trees are deleted through the same code path as
//! `DELETE /api/v1/sessions/{id}`; busy trees are retried on the next sweep.

use std::str::FromStr;
use std::time::Duration;

use chrono::{DateTime, Utc};
use mahcode_core::SessionId;
use serde_json::Value;

use crate::mcp::{ERR_INTERNAL_ERROR, ERR_INVALID_PARAMS, MethodError, require_str};
use crate::{AppState, ServerError};

/// Smallest accepted TTL (5 minutes).
pub const MIN_TTL_SECONDS: i64 = 300;
/// Largest accepted TTL (90 days).
pub const MAX_TTL_SECONDS: i64 = 90 * 24 * 60 * 60;
/// Default inactivity TTL applied when creating an attached session (`parent_session_id` set) without specifying `ttl_seconds` (24 hours).
pub const DEFAULT_ATTACHED_TTL_SECONDS: i64 = 24 * 60 * 60;
/// Default delay between sweeps.
pub const DEFAULT_SWEEP_INTERVAL: Duration = Duration::from_secs(30 * 60);
/// Minimum sweep interval accepted from the environment.
pub const MIN_SWEEP_INTERVAL: Duration = Duration::from_secs(60);
/// Delay before the first sweep after daemon startup.
pub const FIRST_SWEEP_DELAY: Duration = Duration::from_secs(120);
/// Environment variable overriding the sweep interval (seconds).
pub const SWEEP_INTERVAL_ENV: &str = "MAHCODE_SESSION_SWEEP_INTERVAL_SECS";

const TTL_DESCRIPTION: &str = "Delete this session (and its subagents) after this many seconds of inactivity. Min 300 (5 min), max 7776000 (90 days).";

/// Parse a `ttl_seconds` argument. `Ok(None)` for a missing or JSON `null`
/// value; an error message for non-integers and out-of-range values.
pub fn parse_ttl(value: Option<&Value>) -> Result<Option<i64>, String> {
    let value = match value {
        None | Some(Value::Null) => return Ok(None),
        Some(value) => value,
    };
    let ttl = value
        .as_i64()
        .or_else(|| {
            value
                .as_f64()
                .filter(|f| f.fract() == 0.0 && f.abs() < 1e15)
                .map(|f| f as i64)
        })
        .ok_or_else(|| "ttl_seconds must be an integer number of seconds or null".to_string())?;
    if !(MIN_TTL_SECONDS..=MAX_TTL_SECONDS).contains(&ttl) {
        return Err(format!(
            "ttl_seconds must be between {MIN_TTL_SECONDS} (5 minutes) and {MAX_TTL_SECONDS} (90 days), got {ttl}"
        ));
    }
    Ok(Some(ttl))
}

/// JSON schema fragment for the `ttl_seconds` property of `create_session`.
pub fn create_session_ttl_schema() -> Value {
    serde_json::json!({
        "type": ["integer", "null"],
        "minimum": MIN_TTL_SECONDS,
        "maximum": MAX_TTL_SECONDS,
        "description": format!("{TTL_DESCRIPTION} Defaults to {DEFAULT_ATTACHED_TTL_SECONDS} (24 hours) when parent_session_id is provided and ttl_seconds is omitted; pass null to keep the session forever.")
    })
}

/// MCP catalog entries contributed by this module.
pub fn tools_catalog() -> Vec<Value> {
    vec![serde_json::json!({
        "name": "set_session_ttl",
        "description": "Change or clear the inactivity TTL of a top-level session. When the session tree has been inactive for ttl_seconds, the daemon's background sweeper deletes the session and all its subagent sessions. Pass ttl_seconds=null to keep the session forever.",
        "inputSchema": {
            "type": "object",
            "properties": {
                "session_id": { "type": "string", "description": "Top-level session UUID." },
                "ttl_seconds": {
                    "type": ["integer", "null"],
                    "minimum": MIN_TTL_SECONDS,
                    "maximum": MAX_TTL_SECONDS,
                    "description": format!("{TTL_DESCRIPTION} null clears the TTL (keep forever).")
                }
            },
            "required": ["session_id", "ttl_seconds"]
        }
    })]
}

/// `set_session_ttl` MCP tool.
pub fn handle_set_session_ttl(
    state: &AppState,
    arguments: &serde_json::Map<String, Value>,
) -> Result<Value, MethodError> {
    let raw_id = require_str(arguments, "session_id")?;
    let session_id = SessionId::from_str(raw_id)
        .map_err(|_| (ERR_INVALID_PARAMS, format!("invalid session_id: {raw_id}"), None))?;
    if !arguments.contains_key("ttl_seconds") {
        return Err((
            ERR_INVALID_PARAMS,
            "set_session_ttl requires `ttl_seconds` (integer seconds, or null to keep forever)".into(),
            None,
        ));
    }
    let ttl = parse_ttl(arguments.get("ttl_seconds")).map_err(|e| (ERR_INVALID_PARAMS, e, None))?;
    let session = state
        .db
        .get_session(&session_id)
        .map_err(|e| (ERR_INTERNAL_ERROR, e.to_string(), None))?
        .ok_or_else(|| (ERR_INVALID_PARAMS, format!("session not found: {session_id}"), None))?;
    if session.parent_session_id.is_some() {
        return Err((
            ERR_INVALID_PARAMS,
            "ttl_seconds can only be set on top-level sessions; subagent sessions are deleted with their parent".into(),
            None,
        ));
    }
    state
        .db
        .set_session_ttl(&session_id, ttl)
        .map_err(|e| (ERR_INTERNAL_ERROR, e.to_string(), None))?;
    let expires_at = expires_at(state, &session_id, ttl);
    Ok(serde_json::json!({
        "session_id": session_id,
        "ttl_seconds": ttl,
        "expires_at": expires_at,
    }))
}

/// When the tree rooted at `session_id` expires, given its TTL; `None` when
/// it has no TTL or its activity cannot be read.
pub fn expires_at(
    state: &AppState,
    session_id: &SessionId,
    ttl_seconds: Option<i64>,
) -> Option<DateTime<Utc>> {
    let ttl = ttl_seconds?;
    let last = state.db.tree_last_activity(session_id).ok()??;
    Some(last + chrono::Duration::seconds(ttl))
}

/// Result of one sweep.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct SweepReport {
    /// Every deleted session id (roots and their descendants).
    pub deleted: Vec<SessionId>,
    /// Expired roots skipped because the tree was busy.
    pub skipped_busy: Vec<SessionId>,
    /// Expired roots whose deletion failed for another reason.
    pub failed: usize,
}

/// Delete every expired, idle TTL session tree as of `now`. Never panics;
/// per-session failures are logged and skipped.
pub async fn sweep_expired_sessions(state: &AppState, now: DateTime<Utc>) -> SweepReport {
    let mut report = SweepReport::default();
    let candidates = match state.db.ttl_sessions() {
        Ok(candidates) => candidates,
        Err(error) => {
            tracing::warn!(%error, "session TTL sweep: failed to list TTL sessions");
            return report;
        }
    };
    for (root, ttl) in candidates {
        let last_activity = match state.db.tree_last_activity(&root) {
            Ok(Some(last)) => last,
            Ok(None) => continue,
            Err(error) => {
                tracing::warn!(%error, session_id = %root, "session TTL sweep: failed to read activity");
                report.failed += 1;
                continue;
            }
        };
        if now.signed_duration_since(last_activity) <= chrono::Duration::seconds(ttl) {
            continue;
        }
        match crate::session_delete::delete_idle_session_tree(state, root).await {
            Ok(ids) => report.deleted.extend(ids),
            Err(ServerError::RunningSession(_)) => report.skipped_busy.push(root),
            Err(ServerError::NotFoundSession(_)) => {}
            Err(error) => {
                tracing::warn!(%error, session_id = %root, "session TTL sweep: delete failed");
                report.failed += 1;
            }
        }
    }
    if report.deleted.is_empty() {
        tracing::debug!(busy = report.skipped_busy.len(), "session TTL sweep: nothing deleted");
    } else {
        let ids = report.deleted.iter().map(ToString::to_string).collect::<Vec<_>>();
        tracing::info!(
            deleted = report.deleted.len(),
            busy = report.skipped_busy.len(),
            failed = report.failed,
            ids = %ids.join(","),
            "session TTL sweep deleted expired sessions"
        );
    }
    report
}

/// Sweep interval from an optional env value: default 30 min, minimum 60 s.
pub fn sweep_interval_from(value: Option<&str>) -> Duration {
    value
        .and_then(|raw| raw.trim().parse::<u64>().ok())
        .map_or(DEFAULT_SWEEP_INTERVAL, |secs| {
            Duration::from_secs(secs).max(MIN_SWEEP_INTERVAL)
        })
}

/// Spawn the background sweeper: first sweep after [`FIRST_SWEEP_DELAY`],
/// then every interval (env [`SWEEP_INTERVAL_ENV`]).
pub fn spawn_session_ttl_sweeper(state: AppState) -> tokio::task::JoinHandle<()> {
    let period = sweep_interval_from(std::env::var(SWEEP_INTERVAL_ENV).ok().as_deref());
    tokio::spawn(async move {
        let start = tokio::time::Instant::now() + FIRST_SWEEP_DELAY;
        let mut interval = tokio::time::interval_at(start, period);
        interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        loop {
            interval.tick().await;
            sweep_expired_sessions(&state, Utc::now()).await;
        }
    })
}

#[cfg(test)]
#[path = "session_ttl_tests.rs"]
mod tests;
