//! Messages that wait for a compaction to finish (see `held_messages`). Kept
//! outside `messages` so the summary being written never contains them, and on
//! disk so a daemon restart cannot lose them.

use mahcode_core::{MessageId, SessionId};
use rusqlite::{Connection, OptionalExtension, Row, params};
use uuid::Uuid;

use crate::ServerError;
use crate::db::Database;

pub(crate) fn migrate_held_messages(conn: &Connection) -> Result<(), ServerError> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS held_messages (
            seq INTEGER PRIMARY KEY AUTOINCREMENT,
            message_id TEXT NOT NULL UNIQUE,
            group_id TEXT NOT NULL,
            session_id TEXT NOT NULL REFERENCES sessions(id) ON DELETE CASCADE,
            content TEXT NOT NULL,
            model TEXT,
            origin_session_id TEXT,
            via TEXT,
            hold_reason TEXT NOT NULL DEFAULT 'compaction',
            resume_at TEXT
        );",
    )?;
    if !crate::db::db_migrations::table_column_exists(conn, "held_messages", "hold_reason")? {
        conn.execute(
            "ALTER TABLE held_messages ADD COLUMN hold_reason TEXT NOT NULL DEFAULT 'compaction'",
            [],
        )?;
    }
    if !crate::db::db_migrations::table_column_exists(conn, "held_messages", "resume_at")? {
        conn.execute("ALTER TABLE held_messages ADD COLUMN resume_at TEXT", [])?;
    }
    Ok(())
}

/// One waiting message.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct HeldMessage {
    pub id: MessageId,
    /// Messages sent together are delivered in one turn.
    pub group: MessageId,
    pub content: String,
    pub model: Option<String>,
    pub origin: Option<SessionId>,
    pub via: Option<String>,
    pub hold_reason: String,
    pub resume_at: Option<String>,
}

const COLUMNS: &str = "message_id, group_id, content, model, origin_session_id, via, hold_reason, resume_at";

fn from_row(row: &Row<'_>) -> rusqlite::Result<HeldMessage> {
    Ok(HeldMessage {
        id: MessageId(row.get::<_, Uuid>(0)?),
        group: MessageId(row.get::<_, Uuid>(1)?),
        content: row.get(2)?,
        model: row.get(3)?,
        origin: row.get::<_, Option<Uuid>>(4)?.map(SessionId),
        via: row.get(5)?,
        hold_reason: row.get::<_, Option<String>>(6)?.unwrap_or_else(|| "compaction".to_string()),
        resume_at: row.get(7)?,
    })
}

impl Database {
    /// Keep `message`; a repeat of the same id changes nothing, except that a
    /// hidden `queued` copy becomes the real waiting entry.
    pub(crate) fn hold_message(&self, session_id: SessionId, message: &HeldMessage) -> Result<(), ServerError> {
        self.lock().execute(
            "INSERT INTO held_messages
             (message_id, group_id, session_id, content, model, origin_session_id, via, hold_reason, resume_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)
             ON CONFLICT(message_id) DO UPDATE SET group_id = excluded.group_id, model = excluded.model,
                 hold_reason = excluded.hold_reason, resume_at = excluded.resume_at
             WHERE held_messages.hold_reason = 'queued' AND excluded.hold_reason != 'queued'",
            params![
                message.id.0,
                message.group.0,
                session_id.0,
                message.content,
                message.model,
                message.origin.map(|id| id.0),
                message.via,
                message.hold_reason,
                message.resume_at,
            ],
        )?;
        Ok(())
    }

    /// Waiting messages of one session, oldest first.
    pub(crate) fn held_messages(&self, session_id: SessionId) -> Result<Vec<HeldMessage>, ServerError> {
        let conn = self.lock();
        let mut stmt = conn.prepare(&format!(
            "SELECT {COLUMNS} FROM held_messages WHERE session_id = ?1 AND hold_reason != 'queued' ORDER BY seq"
        ))?;
        let rows = stmt.query_map(params![session_id.0], from_row)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// The waiting entry or `queued` copy of one message.
    pub(crate) fn waiting_copy(&self, session_id: SessionId, message_id: MessageId) -> Result<Option<HeldMessage>, ServerError> {
        Ok(self
            .lock()
            .query_row(
                &format!("SELECT {COLUMNS} FROM held_messages WHERE session_id = ?1 AND message_id = ?2"),
                params![session_id.0, message_id.0],
                from_row,
            )
            .optional()?)
    }

    /// Forget a `queued` copy.
    pub(crate) fn drop_queued_copy(&self, session_id: SessionId, message_id: MessageId) -> Result<(), ServerError> {
        self.lock().execute(
            "DELETE FROM held_messages WHERE session_id = ?1 AND message_id = ?2 AND hold_reason = 'queued'",
            params![session_id.0, message_id.0],
        )?;
        Ok(())
    }

    /// The group a waiting message belongs to.
    pub(crate) fn held_group(&self, message_id: MessageId) -> Result<Option<MessageId>, ServerError> {
        Ok(self
            .lock()
            .query_row(
                "SELECT group_id FROM held_messages WHERE message_id = ?1",
                params![message_id.0],
                |row| row.get::<_, Uuid>(0),
            )
            .optional()?
            .map(MessageId))
    }

    /// Forget a waiting message; `true` when there was one.
    pub(crate) fn drop_held_message(&self, session_id: SessionId, message_id: MessageId) -> Result<bool, ServerError> {
        let removed = self.lock().execute(
            "DELETE FROM held_messages WHERE session_id = ?1 AND message_id = ?2",
            params![session_id.0, message_id.0],
        )?;
        Ok(removed > 0)
    }

    /// Every group still waiting for a specific `hold_reason`, oldest first.
    pub(crate) fn all_held_groups_for_reason(&self, reason: &str) -> Result<Vec<(SessionId, MessageId)>, ServerError> {
        let conn = self.lock();
        let mut stmt = conn.prepare(
            "SELECT session_id, group_id FROM held_messages WHERE hold_reason = ?1 GROUP BY session_id, group_id ORDER BY MIN(seq)",
        )?;
        let rows = stmt.query_map(params![reason], |row| {
            Ok((SessionId(row.get::<_, Uuid>(0)?), MessageId(row.get::<_, Uuid>(1)?)))
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Atomically remove and return all `quota_reset` held messages for `session_id`, oldest first.
    pub(crate) fn drain_quota_held_messages(&self, session_id: SessionId) -> Result<Vec<HeldMessage>, ServerError> {
        let conn = self.lock();
        let tx = conn.unchecked_transaction()?;
        let messages = {
            let mut stmt = tx.prepare(&format!(
                "SELECT {COLUMNS} FROM held_messages WHERE session_id = ?1 AND hold_reason = 'quota_reset' ORDER BY seq"
            ))?;
            let rows = stmt.query_map(params![session_id.0], from_row)?;
            rows.collect::<rusqlite::Result<Vec<_>>>()?
        };
        if !messages.is_empty() {
            tx.execute(
                "DELETE FROM held_messages WHERE session_id = ?1 AND hold_reason = 'quota_reset'",
                params![session_id.0],
            )?;
        }
        tx.commit()?;
        Ok(messages)
    }
}
