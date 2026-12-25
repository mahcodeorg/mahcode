//! Messages between bots that wait for their turn, and whom each bot belongs to.
//! The row's id is the transcript message's id, so none is delivered twice.

use std::collections::HashMap;

use mahcode_core::{MessageId, SessionId};
use rusqlite::{Connection, OptionalExtension, params};
use uuid::Uuid;

use crate::db::Database;
use crate::error::ServerError;

pub(crate) fn migrate(conn: &Connection) -> Result<(), ServerError> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS bot_owners (bot_id TEXT PRIMARY KEY, belongs_to TEXT NOT NULL);
         CREATE TABLE IF NOT EXISTS bot_messages (
             id TEXT PRIMARY KEY,
             from_bot TEXT NOT NULL,
             to_bot TEXT NOT NULL,
             body TEXT NOT NULL,
             notice INTEGER NOT NULL DEFAULT 0,
             after_message TEXT,
             created_at INTEGER NOT NULL,
             state TEXT NOT NULL DEFAULT 'pending',
             attempts INTEGER NOT NULL DEFAULT 0
         );
         CREATE INDEX IF NOT EXISTS idx_bot_messages_state ON bot_messages(state);",
    )?;
    Ok(())
}

/// A message on its way. A `notice` is the daemon telling `to_bot` what became
/// of its message to `from_bot`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct BotMessage {
    pub id: MessageId,
    pub from_bot: String,
    pub to_bot: String,
    pub body: String,
    pub notice: bool,
}

impl Database {
    pub(crate) fn bot_owner(&self, bot_id: &str) -> Result<String, ServerError> {
        let owner = self
            .lock()
            .query_row("SELECT belongs_to FROM bot_owners WHERE bot_id = ?1", params![bot_id], |row| {
                row.get(0)
            })
            .optional()?;
        Ok(owner.unwrap_or_default())
    }

    /// Empty forgets it.
    pub(crate) fn set_bot_owner(&self, bot_id: &str, owner: &str) -> Result<(), ServerError> {
        let conn = self.lock();
        if owner.is_empty() {
            conn.execute("DELETE FROM bot_owners WHERE bot_id = ?1", params![bot_id])?;
        } else {
            conn.execute(
                "INSERT OR REPLACE INTO bot_owners (bot_id, belongs_to) VALUES (?1, ?2)",
                params![bot_id, owner],
            )?;
        }
        Ok(())
    }

    pub(crate) fn bot_owners(&self) -> Result<HashMap<String, String>, ServerError> {
        let conn = self.lock();
        let mut stmt = conn.prepare("SELECT bot_id, belongs_to FROM bot_owners")?;
        let rows = stmt.query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?;
        rows.collect::<rusqlite::Result<_>>().map_err(Into::into)
    }

    pub(crate) fn add_bot_message(&self, message: &BotMessage) -> Result<(), ServerError> {
        self.lock().execute(
            "INSERT INTO bot_messages (id, from_bot, to_bot, body, notice, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![
                message.id.0.to_string(),
                message.from_bot,
                message.to_bot,
                message.body,
                message.notice,
                chrono::Utc::now().timestamp()
            ],
        )?;
        Ok(())
    }

    /// Waiting messages, oldest first.
    pub(crate) fn pending_bot_messages(&self) -> Result<Vec<BotMessage>, ServerError> {
        let conn = self.lock();
        let mut stmt = conn.prepare(
            "SELECT id, from_bot, to_bot, body, notice FROM bot_messages
              WHERE state = 'pending' ORDER BY rowid",
        )?;
        let rows = stmt.query_map([], |row| {
            Ok((row.get::<_, String>(0)?, row.get(1)?, row.get(2)?, row.get(3)?, row.get(4)?))
        })?;
        let mut found = Vec::new();
        for row in rows {
            let (id, from_bot, to_bot, body, notice) = row?;
            if let Ok(id) = Uuid::parse_str(&id) {
                found.push(BotMessage { id: MessageId(id), from_bot, to_bot, body, notice });
            }
        }
        Ok(found)
    }

    /// `delivered` or `failed`.
    pub(crate) fn close_bot_message(&self, id: MessageId, state: &str) -> Result<(), ServerError> {
        self.lock().execute(
            "UPDATE bot_messages SET state = ?1 WHERE id = ?2",
            params![state, id.0.to_string()],
        )?;
        Ok(())
    }

    /// Count a failed try; returns how many there were.
    pub(crate) fn retry_bot_message(&self, id: MessageId) -> Result<i64, ServerError> {
        let conn = self.lock();
        conn.query_row(
            "UPDATE bot_messages SET attempts = attempts + 1 WHERE id = ?1 RETURNING attempts",
            params![id.0.to_string()],
            |row| row.get(0),
        )
        .map_err(Into::into)
    }

    /// The last user message of `session`: what its running turn answers.
    pub(crate) fn answered_message(&self, session: SessionId) -> Result<Option<String>, ServerError> {
        let conn = self.lock();
        let id: Option<Uuid> = conn
            .query_row(
                "SELECT id FROM messages WHERE session_id = ?1 AND role = 'user'
                  ORDER BY rowid DESC LIMIT 1",
                params![session.0],
                |row| row.get(0),
            )
            .optional()?;
        Ok(id.map(|id| id.to_string()))
    }

    /// Note which message `id` was sent in answer to.
    pub(crate) fn sent_after(&self, id: MessageId, after: &str) -> Result<(), ServerError> {
        self.lock().execute(
            "UPDATE bot_messages SET after_message = ?1 WHERE id = ?2",
            params![after, id.0.to_string()],
        )?;
        Ok(())
    }

    /// Whether `from` already messaged `to` in answer to `after`.
    pub(crate) fn already_sent(&self, from: &str, to: &str, after: &str) -> Result<bool, ServerError> {
        self.lock()
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM bot_messages
                  WHERE from_bot = ?1 AND to_bot = ?2 AND after_message = ?3 AND notice = 0)",
                params![from, to, after],
                |row| row.get(0),
            )
            .map_err(Into::into)
    }

    /// Messages between two bots, either way, since `since` (unix seconds).
    pub(crate) fn bot_messages_between(
        &self,
        a: &str,
        b: &str,
        since: i64,
    ) -> Result<i64, ServerError> {
        self.lock()
            .query_row(
                "SELECT COUNT(*) FROM bot_messages WHERE notice = 0 AND created_at > ?3
                   AND ((from_bot = ?1 AND to_bot = ?2) OR (from_bot = ?2 AND to_bot = ?1))",
                params![a, b, since],
                |row| row.get(0),
            )
            .map_err(Into::into)
    }
}
