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
    let has_opencode_session_id = {
        let mut statement = conn.prepare("PRAGMA table_info(sessions)")?;
        let columns = statement.query_map([], |row| row.get::<_, String>(1))?;
        columns
            .collect::<rusqlite::Result<Vec<_>>>()?
            .iter()
            .any(|name| name == "opencode_session_id")
    };
    if !has_opencode_session_id {
        conn.execute(
            "ALTER TABLE sessions ADD COLUMN opencode_session_id TEXT",
            [],
        )?;
    }
    let missing_session_ids = {
        let mut statement =
            conn.prepare("SELECT id FROM sessions WHERE opencode_session_id IS NULL")?;
        statement
            .query_map([], |row| row.get::<_, Uuid>(0))?
            .collect::<rusqlite::Result<Vec<_>>>()?
    };
    for session_id in missing_session_ids {
        conn.execute(
            "UPDATE sessions SET opencode_session_id = ?1 WHERE id = ?2 AND opencode_session_id IS NULL",
            params![mahcode_core::opencode_session_id(), session_id],
        )?;
    }
    Ok(())
}
