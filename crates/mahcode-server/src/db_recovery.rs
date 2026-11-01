//! Database recovery helpers for daemon restarts.

use chrono::Utc;
use rusqlite::params;

use crate::{Database, ServerError};

/// Mark persisted executions as interrupted after a daemon restart.
///
/// Running work belongs to the previous daemon process and cannot resume.
/// Mark it faulted so the TUI stops animating and users can remove the session.
pub(crate) fn recover_interrupted_sessions(db: &Database) -> Result<usize, ServerError> {
    let connection = db.conn.lock().expect("database mutex poisoned");
    connection
        .execute(
            "UPDATE sessions SET status = 'faulted', updated_at = ?1, status_changed_at = ?1 WHERE status = 'running'",
            params![Utc::now().timestamp_micros()],
        )
        .map_err(Into::into)
}
