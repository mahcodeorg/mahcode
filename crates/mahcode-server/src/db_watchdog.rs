//! Durable user-interrupt and watchdog-stop suppression for session roots.

use rusqlite::{OptionalExtension, params};

use crate::error::ServerError;
use crate::Database;
use mahcode_core::SessionId;

/// Why watchdog reactions are suppressed for a stopped session.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SessionStopSource {
    ManualUser,
    Watchdog,
}

impl SessionStopSource {
    fn as_str(self) -> &'static str {
        match self {
            Self::ManualUser => "manual_user",
            Self::Watchdog => "watchdog",
        }
    }
}

impl Database {
    /// Whether this session has opted in to the project watchdog.
    ///
    /// A missing row means the session has not opted in; project enablement
    /// alone never activates a session.
    pub(crate) fn session_watchdog_enabled(&self, session_id: &SessionId) -> Result<bool, ServerError> {
        let conn = self.lock();
        let enabled: Option<i64> = conn.query_row(
            "SELECT enabled FROM session_watchdog WHERE session_id = ?1",
            params![session_id.0],
            |row| row.get(0),
        ).optional()?;
        Ok(enabled.is_some_and(|value| value != 0))
    }

    /// Record this session's watchdog opt-in state.
    pub(crate) fn set_session_watchdog_enabled(
        &self,
        session_id: &SessionId,
        enabled: bool,
    ) -> Result<(), ServerError> {
        self.lock().execute(
            "INSERT INTO session_watchdog (session_id, enabled, updated_at) VALUES (?1, ?2, ?3)
             ON CONFLICT(session_id) DO UPDATE SET enabled=excluded.enabled, updated_at=excluded.updated_at",
            params![session_id.0, i64::from(enabled), chrono::Utc::now().timestamp()],
        )?;
        Ok(())
    }

    /// Claim watchdog processing for one session and coalesce concurrent ticks.
    pub(crate) fn begin_watchdog_processing(&self, session_id: &SessionId) -> Result<bool, ServerError> {
        let conn = self.lock();
        let changed = conn.execute(
            "INSERT OR IGNORE INTO watchdog_processing (session_id, started_at) VALUES (?1, ?2)",
            params![session_id.0, chrono::Utc::now().timestamp()],
        )?;
        Ok(changed == 1)
    }

    /// Clear the processing marker after evaluation and any requested turn finish.
    pub(crate) fn finish_watchdog_processing(&self, session_id: &SessionId) -> Result<(), ServerError> {
        self.lock().execute("DELETE FROM watchdog_processing WHERE session_id = ?1", params![session_id.0])?;
        Ok(())
    }

    /// Reserve a stop-mode handoff independently of periodic evaluation coalescing.
    pub(crate) fn reserve_watchdog_stop(&self, session_id: &SessionId) -> Result<bool, ServerError> {
        let changed = self.lock().execute(
            "INSERT OR IGNORE INTO watchdog_stop_reservations (session_id, reserved_at) VALUES (?1, ?2)",
            params![session_id.0, chrono::Utc::now().timestamp()],
        )?;
        Ok(changed == 1)
    }

    pub(crate) fn clear_watchdog_stop_reservation(&self, session_id: &SessionId) -> Result<(), ServerError> {
        self.lock().execute("DELETE FROM watchdog_stop_reservations WHERE session_id = ?1", params![session_id.0])?;
        Ok(())
    }

    pub(crate) fn watchdog_stop_reserved(&self, session_id: &SessionId) -> Result<bool, ServerError> {
        let conn = self.lock();
        let found: bool = conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM watchdog_stop_reservations WHERE session_id = ?1)",
            params![session_id.0],
            |row| row.get(0),
        )?;
        Ok(found)
    }

    /// Atomically turn a pending stop reservation into the processing marker.
    /// Returns false while a periodic evaluation owns the processing marker.
    pub(crate) fn promote_watchdog_stop_reservation(&self, session_id: &SessionId) -> Result<bool, ServerError> {
        let mut conn = self.lock();
        let tx = conn.transaction()?;
        let reserved: bool = tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM watchdog_stop_reservations WHERE session_id = ?1)",
            params![session_id.0],
            |row| row.get(0),
        )?;
        if !reserved {
            tx.commit()?;
            return Ok(false);
        }
        let processing: bool = tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM watchdog_processing WHERE session_id = ?1)",
            params![session_id.0],
            |row| row.get(0),
        )?;
        if processing {
            tx.commit()?;
            return Ok(false);
        }
        tx.execute(
            "INSERT INTO watchdog_processing (session_id, started_at) VALUES (?1, ?2)",
            params![session_id.0, chrono::Utc::now().timestamp()],
        )?;
        tx.execute("DELETE FROM watchdog_stop_reservations WHERE session_id = ?1", params![session_id.0])?;
        tx.commit()?;
        Ok(true)
    }

    /// Whether a watchdog evaluation or its follow-up action is active.
    pub(crate) fn watchdog_processing(&self, session_id: &SessionId) -> Result<bool, ServerError> {
        let conn = self.lock();
        let found: Option<i64> = conn.query_row(
            "SELECT 1 FROM watchdog_processing WHERE session_id = ?1
             UNION ALL SELECT 1 FROM watchdog_stop_reservations WHERE session_id = ?1 LIMIT 1",
            params![session_id.0],
            |row| row.get(0),
        ).optional()?;
        Ok(found.is_some())
    }

    /// Persist a stop latch until the next explicit user message.
    pub(crate) fn set_stop_latch(
        &self,
        session_id: &SessionId,
        source: SessionStopSource,
    ) -> Result<(), ServerError> {
        let conn = self.lock();
        conn.execute(
            "INSERT INTO session_stop_latches (session_id, source, created_at) VALUES (?1, ?2, ?3)
             ON CONFLICT(session_id) DO UPDATE SET source=excluded.source, created_at=excluded.created_at",
            params![session_id.0, source.as_str(), chrono::Utc::now().timestamp()],
        )?;
        Ok(())
    }

    /// Clear stop suppression after an explicit new user message.
    pub(crate) fn clear_stop_latch(&self, session_id: &SessionId) -> Result<(), ServerError> {
        self.lock().execute(
            "DELETE FROM session_stop_latches WHERE session_id = ?1",
            params![session_id.0],
        )?;
        Ok(())
    }

    /// Whether a manual or watchdog stop still suppresses autonomous actions.
    pub(crate) fn has_stop_latch(&self, session_id: &SessionId) -> Result<bool, ServerError> {
        let conn = self.lock();
        let source: Option<String> = conn
            .query_row(
                "SELECT source FROM session_stop_latches WHERE session_id = ?1",
                params![session_id.0],
                |row| row.get(0),
            )
            .optional()?;
        Ok(source.is_some())
    }

    /// Read the active suppression source for action validation.
    pub(crate) fn stop_latch_source(
        &self,
        session_id: &SessionId,
    ) -> Result<Option<SessionStopSource>, ServerError> {
        let conn = self.lock();
        let source: Option<String> = conn
            .query_row(
                "SELECT source FROM session_stop_latches WHERE session_id = ?1",
                params![session_id.0],
                |row| row.get(0),
            )
            .optional()?;
        Ok(source.map(|value| match value.as_str() {
            "watchdog" => SessionStopSource::Watchdog,
            _ => SessionStopSource::ManualUser,
        }))
    }
}
