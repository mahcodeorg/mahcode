//! Wake-ups a Project Bot is owed about another session (see `bot_wait` and
//! `session_wake`). A row is either a one-time watch on a session the bot does
//! not own (`due = 0`, fired by that session's next event) or a wake that could
//! not be delivered yet (`due = 1`, retried). Deleting either session removes
//! the row.

use mahcode_core::SessionId;
use rusqlite::{Connection, params};
use uuid::Uuid;

use crate::ServerError;
use crate::db::Database;

pub(crate) fn migrate_bot_wakes(conn: &Connection) -> Result<(), ServerError> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS bot_wakes (
            bot_session_id TEXT NOT NULL REFERENCES sessions(id) ON DELETE CASCADE,
            target_session_id TEXT NOT NULL REFERENCES sessions(id) ON DELETE CASCADE,
            due INTEGER NOT NULL DEFAULT 0,
            PRIMARY KEY (bot_session_id, target_session_id)
        );",
    )?;
    Ok(())
}

/// Runs inside the startup recovery transaction, before running sessions are
/// marked faulted: the events those turns would have published never come, so
/// every watch and every bot's running worker becomes due.
pub(crate) fn owe_interrupted(conn: &Connection) -> Result<(), ServerError> {
    conn.execute_batch(
        "UPDATE bot_wakes SET due = 1;
         INSERT OR IGNORE INTO bot_wakes (bot_session_id, target_session_id, due)
         SELECT owner_session_id, id, 1 FROM sessions
         WHERE status = 'running'
           AND owner_session_id IN (SELECT session_id FROM bots)
           AND id NOT IN (SELECT session_id FROM bots);",
    )?;
    Ok(())
}

impl Database {
    /// Register a one-time watch; keeps an existing row as it is.
    pub(crate) fn watch_session(&self, bot: SessionId, target: SessionId) -> Result<(), ServerError> {
        self.lock().execute(
            "INSERT OR IGNORE INTO bot_wakes (bot_session_id, target_session_id) VALUES (?1, ?2)",
            params![bot.0, target.0],
        )?;
        Ok(())
    }

    /// Keep a wake that could not be delivered, to be retried.
    pub(crate) fn owe_bot_wake(&self, bot: SessionId, target: SessionId) -> Result<(), ServerError> {
        self.lock().execute(
            "INSERT INTO bot_wakes (bot_session_id, target_session_id, due) VALUES (?1, ?2, 1)
             ON CONFLICT(bot_session_id, target_session_id) DO UPDATE SET due = 1",
            params![bot.0, target.0],
        )?;
        Ok(())
    }

    /// Remove the row; `true` when there was one.
    pub(crate) fn take_bot_wake(&self, bot: SessionId, target: SessionId) -> Result<bool, ServerError> {
        let removed = self.lock().execute(
            "DELETE FROM bot_wakes WHERE bot_session_id = ?1 AND target_session_id = ?2",
            params![bot.0, target.0],
        )?;
        Ok(removed > 0)
    }

    pub(crate) fn is_watching(&self, bot: SessionId, target: SessionId) -> Result<bool, ServerError> {
        let found: i64 = self.lock().query_row(
            "SELECT COUNT(*) FROM bot_wakes WHERE bot_session_id = ?1 AND target_session_id = ?2",
            params![bot.0, target.0],
            |row| row.get(0),
        )?;
        Ok(found > 0)
    }

    /// Bots with a row about `target`.
    pub(crate) fn watchers_of(&self, target: SessionId) -> Result<Vec<SessionId>, ServerError> {
        let conn = self.lock();
        let mut statement =
            conn.prepare("SELECT bot_session_id FROM bot_wakes WHERE target_session_id = ?1")?;
        let rows = statement.query_map(params![target.0], |row| {
            row.get::<_, Uuid>(0).map(SessionId)
        })?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }

    /// `(bot, target)` pairs waiting to be retried.
    pub(crate) fn due_bot_wakes(&self) -> Result<Vec<(SessionId, SessionId)>, ServerError> {
        let conn = self.lock();
        let mut statement =
            conn.prepare("SELECT bot_session_id, target_session_id FROM bot_wakes WHERE due = 1")?;
        let rows = statement.query_map([], |row| {
            Ok((SessionId(row.get::<_, Uuid>(0)?), SessionId(row.get::<_, Uuid>(1)?)))
        })?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }
}
