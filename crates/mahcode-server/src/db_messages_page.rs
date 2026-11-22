//! Cursor-paginated message queries for fast session loading and scrollback.

use std::collections::HashMap;

use mahcode_core::{MessageId, SessionId};
use rusqlite::{OptionalExtension, params};

use super::{Database, MessageRecord, ServerError, message_from_row, tool_call_from_row};

impl Database {
    /// Whether `needle` appears verbatim in any stored message content
    /// (user/assistant text) or tool call arguments/result of `session_id`
    /// or of its direct child sessions. Uses `instr`, so LIKE wildcards in
    /// `needle` have no special meaning.
    pub fn session_mentions_text(
        &self,
        session_id: &SessionId,
        needle: &str,
    ) -> Result<bool, ServerError> {
        if needle.is_empty() {
            return Ok(false);
        }
        let conn = self.lock();
        let found: i64 = conn.query_row(
            "WITH scope(id) AS (
                 SELECT ?1 UNION SELECT id FROM sessions WHERE parent_session_id = ?1
             )
             SELECT EXISTS (
                 SELECT 1 FROM messages
                 WHERE session_id IN (SELECT id FROM scope) AND instr(content, ?2) > 0
             ) OR EXISTS (
                 SELECT 1 FROM tool_calls
                 WHERE session_id IN (SELECT id FROM scope)
                   AND (instr(arguments, ?2) > 0 OR instr(COALESCE(result, ''), ?2) > 0)
             )",
            params![session_id.0, needle],
            |row| row.get(0),
        )?;
        Ok(found != 0)
    }

    /// List up to `limit` messages for `session_id` (oldest first), optionally
    /// restricted to messages strictly older than `before`. Returns `(messages, has_more)`.
    pub fn list_messages_page(
        &self,
        session_id: &SessionId,
        limit: usize,
        before: Option<&MessageId>,
    ) -> Result<(Vec<MessageRecord>, bool), ServerError> {
        let fetch_limit = limit.saturating_add(1) as i64;
        let mut messages = {
            let conn = self.lock();
            let cursor: Option<(i64, i64)> = match before {
                Some(before_id) => conn
                    .query_row(
                        "SELECT created_at, rowid FROM messages WHERE session_id = ?1 AND id = ?2",
                        params![session_id.0, before_id.0],
                        |row| Ok((row.get(0)?, row.get(1)?)),
                    )
                    .optional()?,
                None => None,
            };

            let mut rows_vec = match cursor {
                Some((ts, rowid)) => {
                    let mut stmt = conn.prepare(
                        "SELECT id, session_id, role, content, thinking, token_usage, created_at
                         FROM messages
                         WHERE session_id = ?1 AND (created_at < ?2 OR (created_at = ?2 AND rowid < ?3))
                         ORDER BY created_at DESC, rowid DESC
                         LIMIT ?4",
                    )?;
                    let rows = stmt.query_map(
                        params![session_id.0, ts, rowid, fetch_limit],
                        message_from_row,
                    )?;
                    rows.collect::<rusqlite::Result<Vec<_>>>()?
                }
                None if before.is_some() => Vec::new(),
                None => {
                    let mut stmt = conn.prepare(
                        "SELECT id, session_id, role, content, thinking, token_usage, created_at
                         FROM messages
                         WHERE session_id = ?1
                         ORDER BY created_at DESC, rowid DESC
                         LIMIT ?2",
                    )?;
                    let rows =
                        stmt.query_map(params![session_id.0, fetch_limit], message_from_row)?;
                    rows.collect::<rusqlite::Result<Vec<_>>>()?
                }
            };
            rows_vec.reverse();
            rows_vec
        };

        let has_more = messages.len() > limit;
        if has_more {
            let excess = messages.len() - limit;
            messages.drain(..excess);
        }

        if messages.is_empty() {
            return Ok((messages, false));
        }

        let index_by_id: HashMap<MessageId, usize> = messages
            .iter()
            .enumerate()
            .map(|(i, m)| (m.id, i))
            .collect();

        let tool_calls = {
            let conn = self.lock();
            let mut stmt = conn.prepare(
                "SELECT id, session_id, message_id, tool_name, arguments, result, is_error, duration_ms, created_at
                 FROM tool_calls
                 WHERE session_id = ?1
                 ORDER BY created_at ASC, rowid ASC",
            )?;
            let rows = stmt.query_map(params![session_id.0], tool_call_from_row)?;
            rows.collect::<rusqlite::Result<Vec<_>>>()?
        };

        for tc in tool_calls {
            if let Some(msg_id) = tc.message_id
                && let Some(&idx) = index_by_id.get(&msg_id)
            {
                messages[idx].tool_calls.push(tc);
            }
        }

        Ok((messages, has_more))
    }
}

#[cfg(test)]
#[path = "db_messages_page_tests.rs"]
mod tests;
