//! SQLite schema migration for per-workspace `review_notes` (§4.2).

use rusqlite::Connection;

use crate::error::ServerError;

const REVIEW_NOTES_SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS review_notes (
    id TEXT PRIMARY KEY,
    workspace_id TEXT NOT NULL REFERENCES workspaces(id) ON DELETE CASCADE,
    path TEXT NOT NULL,
    start_line INTEGER,
    line INTEGER NOT NULL,
    scope TEXT NOT NULL,
    body TEXT NOT NULL,
    sent_at TEXT,
    created_at TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_review_notes_workspace_sent
    ON review_notes(workspace_id, sent_at);
";

/// Idempotent schema migration for `review_notes` (§4.2).
pub(crate) fn migrate_review_notes(conn: &Connection) -> Result<(), ServerError> {
    conn.execute_batch(REVIEW_NOTES_SCHEMA)?;
    Ok(())
}
