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
            via TEXT
        );",
    )?;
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
}

const COLUMNS: &str = "message_id, group_id, content, model, origin_session_id, via";

fn from_row(row: &Row<'_>) -> rusqlite::Result<HeldMessage> {
    Ok(HeldMessage {
        id: MessageId(row.get::<_, Uuid>(0)?),
        group: MessageId(row.get::<_, Uuid>(1)?),
        content: row.get(2)?,
        model: row.get(3)?,
        origin: row.get::<_, Option<Uuid>>(4)?.map(SessionId),
        via: row.get(5)?,
    })
}

impl Database {
    /// Keep `message`; a repeat of the same id changes nothing.
    pub(crate) fn hold_message(&self, session_id: SessionId, message: &HeldMessage) -> Result<(), ServerError> {
        self.lock().execute(
            "INSERT OR IGNORE INTO held_messages
             (message_id, group_id, session_id, content, model, origin_session_id, via)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                message.id.0,
                message.group.0,
                session_id.0,
                message.content,
                message.model,
                message.origin.map(|id| id.0),
                message.via,
            ],
        )?;
        Ok(())
    }

    /// Waiting messages of one session, oldest first.
    pub(crate) fn held_messages(&self, session_id: SessionId) -> Result<Vec<HeldMessage>, ServerError> {
        let conn = self.lock();
        let mut stmt = conn.prepare(&format!(
            "SELECT {COLUMNS} FROM held_messages WHERE session_id = ?1 ORDER BY seq"
        ))?;
        let rows = stmt.query_map(params![session_id.0], from_row)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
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

    /// Every group still waiting, oldest first (startup).
    pub(crate) fn all_held_groups(&self) -> Result<Vec<(SessionId, MessageId)>, ServerError> {
        let conn = self.lock();
        let mut stmt = conn.prepare(
            "SELECT session_id, group_id FROM held_messages GROUP BY session_id, group_id ORDER BY MIN(seq)",
        )?;
        let rows = stmt.query_map([], |row| {
            Ok((SessionId(row.get::<_, Uuid>(0)?), MessageId(row.get::<_, Uuid>(1)?)))
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }
}
