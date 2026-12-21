//! Batched per-session message statistics for the session list.

use std::collections::HashMap;

use chrono::{DateTime, Utc};
use mahcode_core::SessionId;
use serde::Serialize;
use uuid::Uuid;

use super::{Database, ServerError};

/// Message-derived stats of one session, shown on the sidebar session card.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct SessionMessageStats {
    /// Timestamp of the newest message.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_message_at: Option<DateTime<Utc>>,
    /// Number of persisted messages.
    pub message_count: u64,
    /// Prompt size of the latest assistant model call (the context size the
    /// session pane's meter shows); `None` when unknown or reported as zero.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub context_tokens: Option<u64>,
    /// Context window the engine reported for the newest assistant message
    /// that has one; overrides the model catalog's window.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub context_window: Option<u64>,
}

/// Driven from `sessions` with correlated subqueries so each one is an index
/// seek (`idx_messages_session`, `idx_messages_session_role_latest`) instead of
/// a scan of the whole `messages` table.
pub(super) const SESSION_STATS_SQL: &str = "SELECT s.id,
    (SELECT COUNT(*) FROM messages m WHERE m.session_id = s.id),
    (SELECT MAX(m.created_at) FROM messages m WHERE m.session_id = s.id),
    COALESCE(
      (SELECT json_extract(m.token_usage, '$.context_tokens') FROM messages m
        WHERE m.session_id = s.id AND m.role = 'assistant' AND m.token_usage IS NOT NULL
          AND json_extract(m.token_usage, '$.context_tokens') IS NOT NULL
        ORDER BY m.created_at DESC, m.rowid DESC LIMIT 1),
      -- Rows predating `context_tokens`: a native step is one call whose
      -- `input_tokens` already is the full prompt; an external engine's row
      -- sums a whole turn, so its context stays unknown.
      (SELECT json_extract(m.token_usage, '$.input_tokens') FROM messages m
        WHERE m.session_id = s.id AND m.role = 'assistant' AND m.token_usage IS NOT NULL
          AND (s.last_engine IS NULL OR s.last_engine = 'native') AND s.external_model IS NULL
        ORDER BY m.created_at DESC, m.rowid DESC LIMIT 1))
,
    (SELECT json_extract(m.token_usage, '$.context_window') FROM messages m
      WHERE m.session_id = s.id AND m.role = 'assistant' AND m.token_usage IS NOT NULL
        AND json_extract(m.token_usage, '$.context_window') IS NOT NULL
      ORDER BY m.created_at DESC, m.rowid DESC LIMIT 1)
 FROM sessions s";

impl Database {
    /// Stats for every session that has at least one message, computed with a
    /// single query. Sessions without messages are absent from the map.
    pub fn session_message_stats(
        &self,
    ) -> Result<HashMap<SessionId, SessionMessageStats>, ServerError> {
        let conn = self.lock();
        let mut stmt = conn.prepare(SESSION_STATS_SQL)?;
        let rows = stmt.query_map([], |row| {
            let id: Uuid = row.get(0)?;
            let count: i64 = row.get(1)?;
            let last_at: Option<i64> = row.get(2)?;
            let input: Option<i64> = row.get(3)?;
            let window: Option<i64> = row.get(4)?;
            Ok((id, count, last_at, input, window))
        })?;
        let mut out = HashMap::new();
        for row in rows {
            let (id, count, last_at, input, window) = row?;
            if count == 0 {
                continue;
            }
            out.insert(
                SessionId(id),
                SessionMessageStats {
                    last_message_at: last_at.and_then(DateTime::from_timestamp_micros),
                    message_count: count.max(0) as u64,
                    context_tokens: input.filter(|n| *n > 0).map(|n| n as u64),
                    context_window: window.filter(|n| *n > 0).map(|n| n as u64),
                },
            );
        }
        Ok(out)
    }
}
