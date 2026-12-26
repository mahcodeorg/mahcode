use super::*;

pub(super) fn migrate_sessions(conn: &Connection) -> Result<(), ServerError> {
    let has_status_changed_at = {
        let mut statement = conn.prepare("PRAGMA table_info(sessions)")?;
        let columns = statement.query_map([], |row| row.get::<_, String>(1))?;
        columns
            .collect::<rusqlite::Result<Vec<_>>>()?
            .iter()
            .any(|name| name == "status_changed_at")
    };
    if !has_status_changed_at {
        conn.execute(
            "ALTER TABLE sessions ADD COLUMN status_changed_at INTEGER",
            [],
        )?;
    }
    let has_selected_model = {
        let mut statement = conn.prepare("PRAGMA table_info(sessions)")?;
        let columns = statement.query_map([], |row| row.get::<_, String>(1))?;
        columns
            .collect::<rusqlite::Result<Vec<_>>>()?
            .iter()
            .any(|name| name == "selected_model")
    };
    if !has_selected_model {
        conn.execute("ALTER TABLE sessions ADD COLUMN selected_model TEXT", [])?;
    }
    let has_model_selected_at = {
        let mut statement = conn.prepare("PRAGMA table_info(sessions)")?;
        let columns = statement.query_map([], |row| row.get::<_, String>(1))?;
        columns
            .collect::<rusqlite::Result<Vec<_>>>()?
            .iter()
            .any(|name| name == "model_selected_at")
    };
    if !has_model_selected_at {
        conn.execute(
            "ALTER TABLE sessions ADD COLUMN model_selected_at INTEGER",
            [],
        )?;
        conn.execute(
            "UPDATE sessions SET model_selected_at = updated_at
             WHERE parent_session_id IS NULL AND selected_model IS NOT NULL",
            [],
        )?;
    }
    let has_last_outcome = {
        let mut statement = conn.prepare("PRAGMA table_info(sessions)")?;
        let columns = statement.query_map([], |row| row.get::<_, String>(1))?;
        columns
            .collect::<rusqlite::Result<Vec<_>>>()?
            .iter()
            .any(|name| name == "last_outcome")
    };
    if !has_last_outcome {
        conn.execute("ALTER TABLE sessions ADD COLUMN last_outcome TEXT", [])?;
    }
    // `inference_session_id` was once called `opencode_session_id`. Live
    // databases are renamed in place so the stored identities survive.
    let has_inference_session_id = session_column_exists(conn, "inference_session_id")?;
    let has_legacy_session_id = session_column_exists(conn, "opencode_session_id")?;
    if !has_inference_session_id {
        if has_legacy_session_id {
            conn.execute(
                "ALTER TABLE sessions RENAME COLUMN opencode_session_id TO inference_session_id",
                [],
            )?;
        } else {
            conn.execute(
                "ALTER TABLE sessions ADD COLUMN inference_session_id TEXT",
                [],
            )?;
        }
    }
    if !session_column_exists(conn, "automation_id")? {
        conn.execute("ALTER TABLE sessions ADD COLUMN automation_id TEXT", [])?;
    }
    if !session_column_exists(conn, "last_error")? {
        conn.execute("ALTER TABLE sessions ADD COLUMN last_error TEXT", [])?;
    }
    for column in ["pinned_at", "archived_at", "ttl_seconds"] {
        if !session_column_exists(conn, column)? {
            conn.execute(
                &format!("ALTER TABLE sessions ADD COLUMN {column} INTEGER"),
                [],
            )?;
        }
    }
    // External engine identity catch-up columns: the model the engine last
    // ran under and when mahcode last established its context. Legacy rows
    // have never established anything, so both stay NULL.
    for column in ["external_model", "external_synced_at"] {
        if !session_column_exists(conn, column)? {
            let kind = if column == "external_model" { "TEXT" } else { "INTEGER" };
            conn.execute(
                &format!("ALTER TABLE sessions ADD COLUMN {column} {kind}"),
                [],
            )?;
        }
    }
    if !session_column_exists(conn, "working_dir")? {
        conn.execute("ALTER TABLE sessions ADD COLUMN working_dir TEXT", [])?;
    }
    // TRANSITIONAL: track the engine key (`antigravity`, `claude_code`, `codex`,
    // `native`) that last ran a turn on this session so engine switches can
    // surface a migration card.
    if !session_column_exists(conn, "last_engine")? {
        conn.execute("ALTER TABLE sessions ADD COLUMN last_engine TEXT", [])?;
    }
    // TRANSITIONAL: persist the user's remembered cross-engine migration
    // strategy (`as_is`, `summarize`, `fresh`) per session.
    if !session_column_exists(conn, "migration_strategy")? {
        conn.execute(
            "ALTER TABLE sessions ADD COLUMN migration_strategy TEXT",
            [],
        )?;
    }
    if !session_column_exists(conn, "migration_summary_model")? {
        conn.execute(
            "ALTER TABLE sessions ADD COLUMN migration_summary_model TEXT",
            [],
        )?;
    }
    // TRANSITIONAL: attach external-CLI-created sessions to their creating
    // session (`owner_session_id`) for UI grouping without making them
    // subagent children.
    if !session_column_exists(conn, "owner_session_id")? {
        conn.execute(
            "ALTER TABLE sessions ADD COLUMN owner_session_id TEXT REFERENCES sessions(id) ON DELETE SET NULL",
            [],
        )?;
    }
    conn.execute(
        "CREATE INDEX IF NOT EXISTS idx_sessions_owner ON sessions(owner_session_id)",
        [],
    )?;
    if !session_column_exists(conn, "hidden")? {
        conn.execute(
            "ALTER TABLE sessions ADD COLUMN hidden INTEGER NOT NULL DEFAULT 0",
            [],
        )?;
        // Preserve existing behavior: previously-attached sessions were always hidden.
        conn.execute(
            "UPDATE sessions SET hidden = 1 WHERE owner_session_id IS NOT NULL",
            [],
        )?;
    }
    if !session_column_exists(conn, "quota_blocked_json")? {
        conn.execute("ALTER TABLE sessions ADD COLUMN quota_blocked_json TEXT", [])?;
    }
    let missing_session_ids = {
        let mut statement =
            conn.prepare("SELECT id FROM sessions WHERE inference_session_id IS NULL")?;
        statement
            .query_map([], |row| row.get::<_, Uuid>(0))?
            .collect::<rusqlite::Result<Vec<_>>>()?
    };
    for session_id in missing_session_ids {
        conn.execute(
            "UPDATE sessions SET inference_session_id = ?1 WHERE id = ?2 AND inference_session_id IS NULL",
            params![mahcode_core::inference_session_id(), session_id],
        )?;
    }
    Ok(())
}

pub(crate) fn table_column_exists(
    conn: &Connection,
    table: &str,
    column: &str,
) -> Result<bool, ServerError> {
    let mut statement = conn.prepare(&format!("PRAGMA table_info({table})"))?;
    let columns = statement.query_map([], |row| row.get::<_, String>(1))?;
    Ok(columns
        .collect::<rusqlite::Result<Vec<_>>>()?
        .iter()
        .any(|name| name == column))
}

pub(crate) fn session_column_exists(conn: &Connection, column: &str) -> Result<bool, ServerError> {
    table_column_exists(conn, "sessions", column)
}

/// Per-model OpenCode Go dollar charges (`provider_charges` table). One row is
/// recorded per native model step whose usage reported a positive `allowance`
/// against the plan pool, so per-model monthly spend can be metered where the
/// API does not expose it.
pub(super) fn migrate_provider_charges(conn: &Connection) -> Result<(), ServerError> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS provider_charges (
            id INTEGER PRIMARY KEY,
            session_id TEXT,
            provider TEXT NOT NULL,
            model TEXT NOT NULL,
            cost_nanos INTEGER NOT NULL,
            list_cost_nanos INTEGER NOT NULL,
            created_at INTEGER NOT NULL
        );
        CREATE INDEX IF NOT EXISTS idx_provider_charges_spend
            ON provider_charges(provider, model, created_at);
        CREATE INDEX IF NOT EXISTS idx_provider_charges_session
            ON provider_charges(session_id);",
    )?;
    Ok(())
}

// Existing reports predate automatic reactions and must not wake old sessions.
pub(super) fn migrate_reaction_markers(conn: &Connection) -> Result<(), ServerError> {
    let exists = {
        let mut statement = conn.prepare("PRAGMA table_info(pending_subagent_results)")?;
        let columns = statement.query_map([], |row| row.get::<_, String>(1))?;
        columns
            .collect::<rusqlite::Result<Vec<_>>>()?
            .iter()
            .any(|name| name == "reacted_at")
    };
    if !exists {
        let tx = conn.unchecked_transaction()?;
        tx.execute(
            "ALTER TABLE pending_subagent_results ADD COLUMN reacted_at INTEGER",
            [],
        )?;
        tx.execute(
            "UPDATE pending_subagent_results SET reacted_at = ?1 WHERE delivered_at IS NOT NULL",
            [Utc::now().timestamp()],
        )?;
        tx.commit()?;
    }
    let has_started = {
        let mut statement = conn.prepare("PRAGMA table_info(pending_subagent_results)")?;
        let columns = statement.query_map([], |row| row.get::<_, String>(1))?;
        columns
            .collect::<rusqlite::Result<Vec<_>>>()?
            .iter()
            .any(|name| name == "reaction_started_at")
    };
    if !has_started {
        conn.execute(
            "ALTER TABLE pending_subagent_results ADD COLUMN reaction_started_at INTEGER",
            [],
        )?;
    }
    let has_report_id = {
        let mut statement = conn.prepare("PRAGMA table_info(pending_subagent_results)")?;
        let columns = statement.query_map([], |row| row.get::<_, String>(1))?;
        columns
            .collect::<rusqlite::Result<Vec<_>>>()?
            .iter()
            .any(|name| name == "reaction_report_id")
    };
    if !has_report_id {
        let tx = conn.unchecked_transaction()?;
        tx.execute(
            "ALTER TABLE pending_subagent_results ADD COLUMN reaction_report_id TEXT",
            [],
        )?;
        tx.execute(
            "UPDATE pending_subagent_results SET reaction_report_id = lower(hex(randomblob(16)))",
            [],
        )?;
        tx.commit()?;
    }
    let has_message_id = {
        let mut statement = conn.prepare("PRAGMA table_info(pending_subagent_results)")?;
        let columns = statement.query_map([], |row| row.get::<_, String>(1))?;
        columns
            .collect::<rusqlite::Result<Vec<_>>>()?
            .iter()
            .any(|name| name == "reaction_message_id")
    };
    if !has_message_id {
        conn.execute(
            "ALTER TABLE pending_subagent_results ADD COLUMN reaction_message_id TEXT",
            [],
        )?;
    }
    Ok(())
}

/// Paired relay devices (Phase 12 relay design §6.2). Rows are deleted on
/// revocation so a revoked key is gone even if the relay is compromised.
pub(super) fn migrate_relay_devices(conn: &Connection) -> Result<(), ServerError> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS relay_devices (
           id TEXT PRIMARY KEY, name TEXT NOT NULL, platform TEXT NOT NULL,
           public_key BLOB NOT NULL UNIQUE, token_id TEXT NOT NULL UNIQUE,
           created_at TEXT NOT NULL, last_seen_at TEXT);",
    )?;
    Ok(())
}

// TRANSITIONAL: Backfill legacy single-slot `sessions.inference_session_id`
// (`agy:` / `claude:` / `codex:` prefix) + `external_model` + `external_synced_at`
// into `session_engine_bindings`, and reset `sessions.inference_session_id` to
// a fresh native identity.
//
// Naturally idempotent: after the rewrite no row carries an engine prefix any
// more, so subsequent boots match zero rows and skip the backfill. Delete this
// migration once every live database has been migrated.
pub(super) fn migrate_engine_bindings(conn: &Connection) -> Result<(), ServerError> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS session_engine_bindings (
            session_id TEXT NOT NULL REFERENCES sessions(id) ON DELETE CASCADE,
            engine TEXT NOT NULL,
            conversation_id TEXT NOT NULL,
            model TEXT,
            synced_at INTEGER,
            created_at INTEGER NOT NULL,
            updated_at INTEGER NOT NULL,
            PRIMARY KEY (session_id, engine)
        );",
    )?;

    let tx = conn.unchecked_transaction()?;
    let rows = {
        let mut stmt = tx.prepare(
            "SELECT id, inference_session_id, external_model, external_synced_at
             FROM sessions
             WHERE inference_session_id LIKE 'agy:%'
                OR inference_session_id LIKE 'claude:%'
                OR inference_session_id LIKE 'codex:%'",
        )?;
        let mapped = stmt.query_map([], |row| {
            let id: rusqlite::types::Value = row.get(0)?;
            let inference_id: Option<String> = row.get(1).ok().flatten();
            let model: Option<String> = row.get(2).ok().flatten();
            let synced_at: Option<i64> = row.get(3).ok().flatten();
            Ok((id, inference_id, model, synced_at))
        })?;
        mapped.filter_map(Result::ok).collect::<Vec<_>>()
    };

    let now = Utc::now().timestamp_micros();
    for (id, inference_id, model, synced_at) in rows {
        let Some(inf) = inference_id else { continue };
        let parsed = inf
            .strip_prefix("agy:")
            .map(|c| ("antigravity", c))
            .or_else(|| inf.strip_prefix("claude:").map(|c| ("claude_code", c)))
            .or_else(|| inf.strip_prefix("codex:").map(|c| ("codex", c)));
        if let Some((engine, conv_id)) = parsed {
            if !conv_id.trim().is_empty() {
                tx.execute(
                    "INSERT OR IGNORE INTO session_engine_bindings
                         (session_id, engine, conversation_id, model, synced_at, created_at, updated_at)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?6)",
                    params![&id, engine, conv_id, model, synced_at, now],
                )?;
            }
            tx.execute(
                "UPDATE sessions SET inference_session_id = ?1 WHERE id = ?2",
                params![mahcode_core::inference_session_id(), &id],
            )?;
        }
    }
    tx.commit()?;
    Ok(())
}
