//! Per-engine conversation bindings for external engines (`antigravity`,
//! `claude_code`, `codex`).
//!
//! Each `(session_id, engine)` pair stores at most one external conversation
//! id along with the model and catch-up watermark (`synced_at`) established for
//! that engine, keeping multi-engine sessions isolated from each other and
//! keeping `sessions.inference_session_id` dedicated to mahcode's native
//! provider identity.

use chrono::{DateTime, Utc};
use mahcode_core::SessionId;
use rusqlite::{OptionalExtension, params};

use super::{Database, timestamp_to_datetime};
use crate::error::ServerError;

/// Persisted external engine binding for a `(session, engine)` pair.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct EngineBinding {
    pub conversation_id: String,
    pub model: Option<String>,
    pub synced_at: Option<DateTime<Utc>>,
}

impl Database {
    /// Look up the binding for `(id, engine)`.
    pub(crate) fn engine_binding(
        &self,
        id: &SessionId,
        engine: &str,
    ) -> Result<Option<EngineBinding>, ServerError> {
        let conn = self.lock();
        let row: Option<(String, Option<String>, Option<i64>)> = conn
            .query_row(
                "SELECT conversation_id, model, synced_at
                 FROM session_engine_bindings
                 WHERE session_id = ?1 AND engine = ?2",
                params![id.0, engine],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )
            .optional()?;
        match row {
            Some((conversation_id, model, synced_at)) => Ok(Some(EngineBinding {
                conversation_id,
                model,
                synced_at: synced_at.map(timestamp_to_datetime).transpose()?,
            })),
            None => Ok(None),
        }
    }

    /// Upsert the conversation id for `(session, engine)`; leaves `model` and
    /// `synced_at` untouched when the row already exists.
    pub(crate) fn bind_engine_conversation(
        &self,
        id: &SessionId,
        engine: &str,
        conversation_id: &str,
    ) -> Result<(), ServerError> {
        let conn = self.lock();
        let now = Utc::now().timestamp_micros();
        conn.execute(
            "INSERT INTO session_engine_bindings
                 (session_id, engine, conversation_id, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?4)
             ON CONFLICT(session_id, engine) DO UPDATE SET
                 conversation_id = excluded.conversation_id,
                 updated_at = excluded.updated_at",
            params![id.0, engine, conversation_id, now],
        )?;
        Ok(())
    }

    /// Stamp `model` + `synced_at = now` for `(session, engine)`. No-op (`Ok`)
    /// when no conversation id is bound yet.
    pub(crate) fn establish_engine_identity(
        &self,
        id: &SessionId,
        engine: &str,
        model: &str,
    ) -> Result<(), ServerError> {
        let conn = self.lock();
        let now = Utc::now().timestamp_micros();
        conn.execute(
            "UPDATE session_engine_bindings
             SET model = ?1, synced_at = ?2, updated_at = ?2
             WHERE session_id = ?3 AND engine = ?4",
            params![model, now, id.0, engine],
        )?;
        Ok(())
    }

    /// Advance `synced_at` forward only (`MAX` semantics), like the legacy
    /// `touch_external_sync`.
    pub(crate) fn touch_engine_sync(
        &self,
        id: &SessionId,
        engine: &str,
        at: DateTime<Utc>,
    ) -> Result<(), ServerError> {
        let conn = self.lock();
        conn.execute(
            "UPDATE session_engine_bindings
             SET synced_at = MAX(COALESCE(synced_at, 0), ?1)
             WHERE session_id = ?2 AND engine = ?3",
            params![at.timestamp_micros(), id.0, engine],
        )?;
        Ok(())
    }

    /// Drop every binding for a session.
    #[cfg_attr(not(test), allow(dead_code))]
    pub(crate) fn clear_engine_bindings(&self, id: &SessionId) -> Result<(), ServerError> {
        let conn = self.lock();
        conn.execute(
            "DELETE FROM session_engine_bindings WHERE session_id = ?1",
            params![id.0],
        )?;
        Ok(())
    }
}
