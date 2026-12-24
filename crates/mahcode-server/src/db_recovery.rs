//! Database recovery helpers for daemon restarts.

use chrono::Utc;
use rusqlite::params;

use crate::{Database, ServerError};

/// Mark persisted executions as interrupted after a daemon restart.
///
/// Running work belongs to the previous daemon process and cannot resume.
/// Mark it faulted so the TUI stops animating and users can remove the session.
pub(crate) fn recover_interrupted_sessions(db: &Database) -> Result<usize, ServerError> {
    let mut connection = db.conn.lock().expect("database mutex poisoned");
    let tx = connection.transaction()?;
    // Reports that arrived during an interrupted parent turn still need a
    // continuation, even when the interrupted turn was started by the user.
    tx.execute(
        "UPDATE pending_subagent_results SET reaction_started_at = ?1 WHERE reacted_at IS NULL AND parent_session_id IN (SELECT id FROM sessions WHERE status = 'running')",
        params![Utc::now().timestamp()],
    )?;
    // Watchdog jobs are process-local. Drop stale in-flight markers instead
    // of replaying a tool/action after restart; user-visible notes already
    // persisted in the transcript remain inert until a new turn is requested.
    tx.execute("DELETE FROM watchdog_processing", params![])?;
    tx.execute("DELETE FROM watchdog_stop_reservations", params![])?;
    crate::db_bot_wakes::owe_interrupted(&tx)?;
    let count = tx.execute(
        "UPDATE sessions SET status = 'faulted', updated_at = ?1, status_changed_at = ?1 WHERE status = 'running'",
        params![Utc::now().timestamp_micros()],
    )?;
    tx.commit()?;
    Ok(count)
}
