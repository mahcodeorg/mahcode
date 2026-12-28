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
            description TEXT NOT NULL DEFAULT '',
            icon TEXT NOT NULL DEFAULT 'bot',
            color TEXT NOT NULL DEFAULT 'purple',
            instructions TEXT NOT NULL DEFAULT '',
            compactor_model TEXT,
            compactor_prompt TEXT,
            auto_compact_tokens INTEGER DEFAULT 300000,
            auto_compact_on_idle INTEGER NOT NULL DEFAULT 1,
            keep_recent_turns INTEGER NOT NULL DEFAULT 3,
            context_enabled INTEGER NOT NULL DEFAULT 1,
            quota_resume_enabled INTEGER NOT NULL DEFAULT 1,
            created_at INTEGER NOT NULL,
            updated_at INTEGER NOT NULL
        );
        CREATE INDEX IF NOT EXISTS idx_bots_project ON bots(project_id);

        CREATE TABLE IF NOT EXISTS bot_checkpoints (
            id TEXT PRIMARY KEY,
            bot_id TEXT REFERENCES bots(id) ON DELETE CASCADE,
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

    if !table_column_exists(conn, "bots", "description")? {
        conn.execute(
            "ALTER TABLE bots ADD COLUMN description TEXT NOT NULL DEFAULT ''",
            [],
        )?;
    }

    if !table_column_exists(conn, "automations", "target_bot_id")? {
        conn.execute("ALTER TABLE automations ADD COLUMN target_bot_id TEXT", [])?;
    }

    // Relax bot_checkpoints.bot_id from NOT NULL to nullable so non-bot
    // regular sessions can share the same checkpoint table.
    let bot_id_notnull: bool = conn
        .prepare("PRAGMA table_info(bot_checkpoints)")?
        .query_map([], |row| {
            let name: String = row.get(1)?;
            let notnull: i64 = row.get(3)?;
            Ok((name, notnull != 0))
        })?
        .filter_map(Result::ok)
        .any(|(name, notnull)| name == "bot_id" && notnull);

    if bot_id_notnull {
        conn.execute_batch(
            "CREATE TABLE bot_checkpoints_new (
                id TEXT PRIMARY KEY,
                bot_id TEXT REFERENCES bots(id) ON DELETE CASCADE,
                session_id TEXT NOT NULL REFERENCES sessions(id) ON DELETE CASCADE,
                summary TEXT NOT NULL,
                tail_start_message_id TEXT,
                divider_message_id TEXT,
                compactor_model TEXT NOT NULL,
                context_tokens_before INTEGER,
                pending_external_seed INTEGER NOT NULL DEFAULT 0,
                created_at INTEGER NOT NULL
            );
            INSERT INTO bot_checkpoints_new (
                id, bot_id, session_id, summary, tail_start_message_id,
                divider_message_id, compactor_model, context_tokens_before,
                pending_external_seed, created_at
            )
            SELECT
                id, bot_id, session_id, summary, tail_start_message_id,
                divider_message_id, compactor_model, context_tokens_before,
                pending_external_seed, created_at
            FROM bot_checkpoints;
            DROP TABLE bot_checkpoints;
            ALTER TABLE bot_checkpoints_new RENAME TO bot_checkpoints;
            CREATE INDEX IF NOT EXISTS idx_bot_checkpoints_session
                ON bot_checkpoints(session_id, created_at DESC);",
        )?;
    }

    migrate_personal_bots(conn)?;

    crate::telegram::bot_settings::migrate(conn)?;

    // Must stay after the rebuild above, which copies a fixed column list.
    migrate_bot_context(conn)
}

/// Personal bots: the bot kind and switches, the marker on their projects, and
/// the restriction inherited by sessions they create. Additive and idempotent.
fn migrate_personal_bots(conn: &Connection) -> Result<(), ServerError> {
    for (table, column, definition) in [
        ("bots", "kind", "TEXT NOT NULL DEFAULT 'project'"),
        ("bots", "permissions", "TEXT"),
        ("bots", "folder_created", "INTEGER NOT NULL DEFAULT 0"),
        ("projects", "kind", "TEXT NOT NULL DEFAULT 'project'"),
        ("sessions", "restricted_by_bot_id", "TEXT"),
        ("sessions", "bot_turn", "TEXT"),
    ] {
        if !table_column_exists(conn, table, column)? {
            conn.execute(&format!("ALTER TABLE {table} ADD COLUMN {column} {definition}"), [])?;
        }
    }
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS lock_blocks (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            bot_id TEXT NOT NULL,
            at TEXT NOT NULL,
            tool TEXT NOT NULL,
            detail TEXT NOT NULL
        );
        CREATE INDEX IF NOT EXISTS idx_lock_blocks_bot ON lock_blocks(bot_id, id DESC);",
    )?;
    crate::personal::turn_limit::migrate(conn)?;
    crate::personal::messages::store::migrate(conn)?;
    crate::personal::access::store::migrate(conn)?;
    Ok(())
}

/// Facts cut only for room used to be stored as `outdated`. Those whose latest
/// change is such a cut become `archived`; the logged state moves with them, so
/// undo still sees the item unchanged. Idempotent.
fn migrate_archived_status(conn: &Connection) -> Result<(), ServerError> {
    conn.execute_batch(
        "UPDATE bot_context_items SET status = 'archived'
         WHERE status = 'outdated' AND (
             SELECT c.action = 'archive' AND c.undone = 0 FROM bot_context_changes c
             WHERE c.bot_id = bot_context_items.bot_id AND c.item_id = bot_context_items.id
             ORDER BY c.created_at DESC, c.rowid DESC LIMIT 1);
         UPDATE bot_context_changes SET after_json = json_set(after_json, '$.status', 'archived')
         WHERE action = 'archive' AND undone = 0
           AND json_extract(after_json, '$.status') = 'outdated'
           AND rowid = (
               SELECT c.rowid FROM bot_context_changes c
               WHERE c.bot_id = bot_context_changes.bot_id AND c.item_id = bot_context_changes.item_id
               ORDER BY c.created_at DESC, c.rowid DESC LIMIT 1)
           AND item_id IN (SELECT id FROM bot_context_items WHERE status = 'archived');",
    )?;
    Ok(())
}

/// Schema for Bot Context: the per-bot flag, the checkpoint snapshot and the
/// item, change-log, bookmark and pending-note tables. Additive and idempotent.
fn migrate_bot_context(conn: &Connection) -> Result<(), ServerError> {
    if !table_column_exists(conn, "bots", "context_enabled")? {
        conn.execute(
            "ALTER TABLE bots ADD COLUMN context_enabled INTEGER NOT NULL DEFAULT 0",
            [],
        )?;
    }
    if !table_column_exists(conn, "bot_checkpoints", "context_snapshot")? {
        conn.execute("ALTER TABLE bot_checkpoints ADD COLUMN context_snapshot TEXT", [])?;
    }
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS bot_context_items (
            id TEXT PRIMARY KEY,
            bot_id TEXT NOT NULL REFERENCES bots(id) ON DELETE CASCADE,
            section TEXT NOT NULL,
            text TEXT NOT NULL,
            status TEXT NOT NULL,
            pinned INTEGER NOT NULL DEFAULT 0,
            edited_by TEXT NOT NULL,
            source_message_id TEXT,
            source_quote TEXT,
            created_at INTEGER NOT NULL,
            updated_at INTEGER NOT NULL,
            confirmed_at INTEGER
        );
        CREATE INDEX IF NOT EXISTS idx_bot_context_items_bot ON bot_context_items(bot_id);
        CREATE TABLE IF NOT EXISTS bot_context_changes (
            id TEXT PRIMARY KEY,
            bot_id TEXT NOT NULL REFERENCES bots(id) ON DELETE CASCADE,
            item_id TEXT NOT NULL,
            action TEXT NOT NULL,
            actor TEXT NOT NULL,
            trigger_kind TEXT NOT NULL,
            before_json TEXT,
            after_json TEXT,
            quote TEXT,
            created_at INTEGER NOT NULL,
            undone INTEGER NOT NULL DEFAULT 0
        );
        CREATE INDEX IF NOT EXISTS idx_bot_context_changes_bot ON bot_context_changes(bot_id);
        CREATE INDEX IF NOT EXISTS idx_bot_context_changes_page
            ON bot_context_changes(bot_id, created_at);
        CREATE TABLE IF NOT EXISTS bot_context_state (
            bot_id TEXT PRIMARY KEY REFERENCES bots(id) ON DELETE CASCADE,
            bookmark_message_id TEXT,
            bookmark_at INTEGER,
            version INTEGER NOT NULL DEFAULT 0,
            updated_at INTEGER,
            last_attempt_at INTEGER,
            last_error TEXT,
            built INTEGER NOT NULL DEFAULT 0
        );
        CREATE TABLE IF NOT EXISTS bot_context_notes (
            seq INTEGER PRIMARY KEY AUTOINCREMENT,
            bot_id TEXT NOT NULL REFERENCES bots(id) ON DELETE CASCADE,
            line TEXT NOT NULL,
            message_id TEXT,
            created_at INTEGER NOT NULL
        );
        CREATE INDEX IF NOT EXISTS idx_bot_context_notes_bot ON bot_context_notes(bot_id);",
    )?;

    migrate_archived_status(conn)?;

    // When the last update failed; a new attempt leaves it alone.
    if !table_column_exists(conn, "bot_context_state", "failed_at")? {
        conn.execute("ALTER TABLE bot_context_state ADD COLUMN failed_at INTEGER", [])?;
    }
    // The compaction cycle whose update ahead of the size limit was started.
    if !table_column_exists(conn, "bot_context_state", "limit_cycle")? {
        conn.execute("ALTER TABLE bot_context_state ADD COLUMN limit_cycle TEXT", [])?;
    }
    if !table_column_exists(conn, "bots", "quota_resume_enabled")? {
        conn.execute(
            "ALTER TABLE bots ADD COLUMN quota_resume_enabled INTEGER NOT NULL DEFAULT 0",
            [],
        )?;
    }
    Ok(())
}
