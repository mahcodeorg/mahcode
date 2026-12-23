//! Persistence helpers for `messages.origin_session_id` (§4.8, §6.4).
//!
//! Records which session originated a delivered message so callers and the UI
//! can label it (e.g. "Task from <title>" or "Message from <title>").

use std::collections::HashMap;

use mahcode_core::{MessageId, SessionId};
use rusqlite::{Connection, OptionalExtension, params};
use uuid::Uuid;

use crate::db::Database;
use crate::error::ServerError;

fn column_exists(conn: &Connection, table: &str, column: &str) -> Result<bool, ServerError> {
    let mut stmt = conn.prepare(&format!("PRAGMA table_info({table})"))?;
    let cols = stmt.query_map([], |row| row.get::<_, String>(1))?;
    Ok(cols
        .collect::<rusqlite::Result<Vec<_>>>()?
        .iter()
        .any(|name| name == column))
}

fn parse_session_id(raw: &str) -> Option<SessionId> {
    Uuid::parse_str(raw).ok().map(SessionId)
}

/// Idempotent schema migration adding nullable `origin_session_id TEXT` to
/// `messages` (§4.8).
pub(crate) fn migrate_message_origin(conn: &Connection) -> Result<(), ServerError> {
    let table_exists: bool = conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = 'messages')",
        [],
        |row| row.get(0),
    )?;
    if !table_exists {
        return Ok(());
    }
    // Where a message came from when not from a mahcode client.
    if !column_exists(conn, "messages", "via")? {
        conn.execute("ALTER TABLE messages ADD COLUMN via TEXT", [])?;
    }
    if !column_exists(conn, "messages", "origin_session_id")? {
        conn.execute(
            "ALTER TABLE messages ADD COLUMN origin_session_id TEXT",
            [],
        )?;
    }
    Ok(())
}

impl Database {
    /// Set `messages.origin_session_id` for the message identified by
    /// `message_id`. Returns `true` if a row was updated.
    pub fn set_message_origin(
        &self,
        message_id: MessageId,
        origin_session_id: SessionId,
    ) -> Result<bool, ServerError> {
        let conn = self.lock();
        let affected = conn.execute(
            "UPDATE messages SET origin_session_id = ?1 WHERE id = ?2",
            params![origin_session_id.0.to_string(), message_id.0],
        )?;
        Ok(affected > 0)
    }

    /// `messages.via` of one message.
    pub fn get_message_via(&self, message_id: MessageId) -> Result<Option<String>, ServerError> {
        let conn = self.lock();
        Ok(conn
            .query_row(
                "SELECT via FROM messages WHERE id = ?1",
                params![message_id.0],
                |row| row.get::<_, Option<String>>(0),
            )
            .optional()?
            .flatten())
    }

    /// Every message of `session_id` with a `via` marker.
    pub fn list_message_vias(
        &self,
        session_id: SessionId,
    ) -> Result<HashMap<MessageId, String>, ServerError> {
        let conn = self.lock();
        let mut stmt = conn
            .prepare("SELECT id, via FROM messages WHERE session_id = ?1 AND via IS NOT NULL")?;
        let rows = stmt.query_map(params![session_id.0], |row| {
            Ok((MessageId(row.get::<_, Uuid>(0)?), row.get::<_, String>(1)?))
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Read and parse `messages.origin_session_id` for `message_id`.
    pub fn get_message_origin(
        &self,
        message_id: MessageId,
    ) -> Result<Option<SessionId>, ServerError> {
        let conn = self.lock();
        let raw: Option<String> = conn
            .query_row(
                "SELECT origin_session_id FROM messages WHERE id = ?1",
                params![message_id.0],
                |row| row.get(0),
            )
            .optional()?
            .flatten();
        Ok(raw.as_deref().and_then(parse_session_id))
    }

    /// Return all non-null `(message_id, origin_session_id)` pairs belonging to
    /// `session_id` so callers/UI can label cross-session messages.
    pub fn list_message_origins_for_session(
        &self,
        session_id: SessionId,
    ) -> Result<HashMap<MessageId, SessionId>, ServerError> {
        let conn = self.lock();
        let mut stmt = conn.prepare(
            "SELECT id, origin_session_id FROM messages \
             WHERE session_id = ?1 AND origin_session_id IS NOT NULL",
        )?;
        let rows = stmt.query_map(params![session_id.0], |row| {
            let msg_uuid: Uuid = row.get(0)?;
            let origin_raw: String = row.get(1)?;
            Ok((MessageId(msg_uuid), origin_raw))
        })?;
        let mut origins = HashMap::new();
        for row in rows {
            let (msg_id, origin_raw) = row?;
            if let Some(origin_id) = parse_session_id(&origin_raw) {
                origins.insert(msg_id, origin_id);
            }
        }
        Ok(origins)
    }
}
