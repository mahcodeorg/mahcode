//! Persistence helpers for session inactivity TTLs (auto-delete).

use super::*;

impl Database {
    /// Set or clear (`None`) the inactivity TTL of a session.
    pub fn set_session_ttl(
        &self,
        id: &SessionId,
        ttl_seconds: Option<i64>,
    ) -> Result<(), ServerError> {
        let changed = self.lock().execute(
            "UPDATE sessions SET ttl_seconds = ?1 WHERE id = ?2",
            params![ttl_seconds, id.0],
        )?;
        if changed == 0 {
            return Err(ServerError::NotFoundSession(id.to_string()));
        }
        Ok(())
    }

    /// Top-level sessions that carry a TTL, with their TTL in seconds.
    pub(crate) fn ttl_sessions(&self) -> Result<Vec<(SessionId, i64)>, ServerError> {
        let conn = self.lock();
        let mut statement = conn.prepare(
            "SELECT id, ttl_seconds FROM sessions
             WHERE ttl_seconds IS NOT NULL AND parent_session_id IS NULL
             ORDER BY created_at ASC, rowid ASC",
        )?;
        let rows = statement.query_map([], |row| {
            Ok((SessionId(row.get::<_, Uuid>(0)?), row.get::<_, i64>(1)?))
        })?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }

    /// Most recent activity anywhere in the session tree rooted at `root`:
    /// the max of every member's `created_at`, `updated_at`,
    /// `status_changed_at`, newest message and newest tool call. Returns
    /// `None` when the root does not exist.
    ///
    /// Message inserts do not bump `sessions.updated_at` (it drives list
    /// ordering), so message and tool-call timestamps are read directly.
    pub(crate) fn tree_last_activity(
        &self,
        root: &SessionId,
    ) -> Result<Option<DateTime<Utc>>, ServerError> {
        let conn = self.lock();
        let mut statement = conn.prepare(
            "WITH RECURSIVE tree(id, path) AS (
                SELECT id, ',' || id || ',' FROM sessions WHERE id = ?1
                UNION ALL
                SELECT child.id, parent.path || child.id || ','
                FROM sessions child JOIN tree parent ON child.parent_session_id = parent.id
                WHERE instr(parent.path, ',' || child.id || ',') = 0
             )
             SELECT s.created_at, s.updated_at, s.status_changed_at,
                    (SELECT MAX(created_at) FROM messages WHERE session_id = s.id),
                    (SELECT MAX(created_at) FROM tool_calls WHERE session_id = s.id)
             FROM sessions s JOIN tree ON tree.id = s.id",
        )?;
        let rows = statement.query_map(params![root.0], |row| {
            let mut stamps = vec![row.get::<_, i64>(0)?, row.get::<_, i64>(1)?];
            for index in 2..5 {
                if let Some(value) = row.get::<_, Option<i64>>(index)? {
                    stamps.push(value);
                }
            }
            stamps
                .into_iter()
                .map(timestamp_to_datetime)
                .collect::<rusqlite::Result<Vec<_>>>()
        })?;
        let mut latest: Option<DateTime<Utc>> = None;
        for row in rows {
            for stamp in row? {
                latest = Some(latest.map_or(stamp, |current| current.max(stamp)));
            }
        }
        Ok(latest)
    }
}
