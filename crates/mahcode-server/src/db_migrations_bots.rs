//! SQLite schema migrations for Project Bots (`bots`, `bot_checkpoints`,
//! and `automations.target_bot_id`).

use rusqlite::Connection;

use crate::db::db_migrations::table_column_exists;
use crate::error::ServerError;

/// Create the `bots` and `bot_checkpoints` tables and idempotently add the
/// nullable `target_bot_id` column to `automations`.
pub(crate) fn migrate_bots(conn: &Connection) -> Result<(), ServerError> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS bots (
            id TEXT PRIMARY KEY,
            project_id TEXT NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
            session_id TEXT NOT NULL UNIQUE REFERENCES sessions(id) ON DELETE CASCADE,
            name TEXT NOT NULL,
            icon TEXT NOT NULL DEFAULT 'bot',
            color TEXT NOT NULL DEFAULT 'purple',
            instructions TEXT NOT NULL DEFAULT '',
            compactor_model TEXT,
            compactor_prompt TEXT,
            auto_compact_tokens INTEGER DEFAULT 200000,
            auto_compact_on_idle INTEGER NOT NULL DEFAULT 0,
            keep_recent_turns INTEGER NOT NULL DEFAULT 5,
            created_at INTEGER NOT NULL,
            updated_at INTEGER NOT NULL
        );
        CREATE INDEX IF NOT EXISTS idx_bots_project ON bots(project_id);

        CREATE TABLE IF NOT EXISTS bot_checkpoints (
            id TEXT PRIMARY KEY,
            bot_id TEXT NOT NULL REFERENCES bots(id) ON DELETE CASCADE,
            session_id TEXT NOT NULL REFERENCES sessions(id) ON DELETE CASCADE,
            summary TEXT NOT NULL,
            tail_start_message_id TEXT,
            divider_message_id TEXT,
            compactor_model TEXT NOT NULL,
            context_tokens_before INTEGER,
            pending_external_seed INTEGER NOT NULL DEFAULT 0,
            created_at INTEGER NOT NULL
        );
        CREATE INDEX IF NOT EXISTS idx_bot_checkpoints_session
            ON bot_checkpoints(session_id, created_at DESC);",
    )?;

    if !table_column_exists(conn, "bots", "auto_compact_on_idle")? {
        conn.execute(
            "ALTER TABLE bots ADD COLUMN auto_compact_on_idle INTEGER NOT NULL DEFAULT 0",
            [],
        )?;
    }

    if !table_column_exists(conn, "automations", "target_bot_id")? {
        conn.execute("ALTER TABLE automations ADD COLUMN target_bot_id TEXT", [])?;
    }

    Ok(())
}
