//! Which bots are private, and who was told so.
//!
//! Kept in tables of its own, so that bot records are unchanged. The rows have
//! no foreign key on purpose: deleting a private bot must not reveal the
//! sessions it started elsewhere.

use mahcode_core::SessionId;
use rusqlite::{Connection, OptionalExtension, params};

use crate::db::Database;
use crate::error::ServerError;

pub(crate) fn migrate(conn: &Connection) -> Result<(), ServerError> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS bot_privacy (
            bot_id TEXT PRIMARY KEY,
            private INTEGER NOT NULL DEFAULT 0,
            project_id TEXT NOT NULL,
            session_id TEXT NOT NULL,
            name TEXT NOT NULL
        );
        CREATE TABLE IF NOT EXISTS bot_privacy_told (
            bot_id TEXT NOT NULL,
            chat_id INTEGER NOT NULL,
            private_due INTEGER NOT NULL,
            visible_sent INTEGER NOT NULL DEFAULT 0,
            PRIMARY KEY (bot_id, chat_id)
        );
        CREATE TABLE IF NOT EXISTS bot_privacy_memories (
            memory_id TEXT PRIMARY KEY,
            bot_id TEXT NOT NULL
        );",
    )?;
    Ok(())
}

/// A bot that is private now.
#[derive(Debug, Clone)]
pub(crate) struct PrivateBot {
    pub bot_id: String,
    pub project_id: String,
    pub session_id: String,
    pub name: String,
}

/// Somebody who was told that a chat is private and has to be told when it
/// stops being so.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Told {
    pub chat_id: i64,
    /// The "now private" message is still to be delivered.
    pub private_due: bool,
    /// Telegram accepted the "now visible" message.
    pub visible_sent: bool,
}

/// What ties a session to a bot.
pub(crate) struct Lineage {
    /// The personal bot whose switches the session carries.
    pub restricted_by: Option<String>,
    pub project: String,
    pub parent: Option<SessionId>,
}

impl Database {
    pub(crate) fn private_bots(&self) -> Result<Vec<PrivateBot>, ServerError> {
        let conn = self.lock();
        let mut statement = conn.prepare(
            "SELECT p.bot_id, p.project_id, p.session_id, COALESCE(b.name, p.name)
             FROM bot_privacy p LEFT JOIN bots b ON b.id = p.bot_id
             WHERE p.private = 1",
        )?;
        let rows = statement.query_map([], |row| {
            Ok(PrivateBot {
                bot_id: row.get(0)?,
                project_id: row.get(1)?,
                session_id: row.get::<_, String>(2)?,
                name: row.get(3)?,
            })
        })?;
        rows.collect::<Result<_, _>>().map_err(Into::into)
    }

    pub(crate) fn is_private_bot(&self, bot_id: &str) -> Result<bool, ServerError> {
        let conn = self.lock();
        Ok(conn
            .query_row(
                "SELECT private FROM bot_privacy WHERE bot_id = ?1",
                params![bot_id],
                |row| row.get::<_, bool>(0),
            )
            .optional()?
            .unwrap_or(false))
    }

    /// Make `bot` private or visible.
    pub(crate) fn set_bot_private(
        &self,
        bot: &crate::db_bots::BotRecord,
        private: bool,
    ) -> Result<(), ServerError> {
        self.lock().execute(
            "INSERT INTO bot_privacy (bot_id, private, project_id, session_id, name)
             VALUES (?1, ?2, ?3, ?4, ?5)
             ON CONFLICT (bot_id) DO UPDATE SET private = ?2, name = ?5",
            params![
                bot.id,
                private,
                bot.project_id,
                bot.session_id.to_string(),
                bot.name
            ],
        )?;
        Ok(())
    }

    /// Remember that `chat_id` has to hear about a reveal. `private_due` when
    /// the person has not been told yet that the chat is private.
    pub(crate) fn add_told(
        &self,
        bot_id: &str,
        chat_id: i64,
        private_due: bool,
    ) -> Result<(), ServerError> {
        self.lock().execute(
            "INSERT OR REPLACE INTO bot_privacy_told (bot_id, chat_id, private_due, visible_sent)
             VALUES (?1, ?2, ?3, 0)",
            params![bot_id, chat_id, private_due],
        )?;
        Ok(())
    }

    pub(crate) fn told(&self, bot_id: &str) -> Result<Vec<Told>, ServerError> {
        let conn = self.lock();
        let mut statement = conn.prepare(
            "SELECT chat_id, private_due, visible_sent FROM bot_privacy_told WHERE bot_id = ?1",
        )?;
        let rows = statement.query_map(params![bot_id], |row| {
            Ok(Told {
                chat_id: row.get(0)?,
                private_due: row.get(1)?,
                visible_sent: row.get(2)?,
            })
        })?;
        rows.collect::<Result<_, _>>().map_err(Into::into)
    }

    pub(crate) fn private_notice_sent(
        &self,
        bot_id: &str,
        chat_id: i64,
    ) -> Result<(), ServerError> {
        self.lock().execute(
            "UPDATE bot_privacy_told SET private_due = 0 WHERE bot_id = ?1 AND chat_id = ?2",
            params![bot_id, chat_id],
        )?;
        Ok(())
    }

    pub(crate) fn visible_notice_sent(
        &self,
        bot_id: &str,
        chat_id: i64,
    ) -> Result<(), ServerError> {
        self.lock().execute(
            "UPDATE bot_privacy_told SET visible_sent = 1, private_due = 0
             WHERE bot_id = ?1 AND chat_id = ?2",
            params![bot_id, chat_id],
        )?;
        Ok(())
    }

    /// Everybody has been told: the chat is visible again, in one step.
    pub(crate) fn finish_reveal(&self, bot_id: &str) -> Result<(), ServerError> {
        let mut conn = self.lock();
        let transaction = conn.transaction()?;
        transaction.execute(
            "UPDATE bot_privacy SET private = 0 WHERE bot_id = ?1",
            params![bot_id],
        )?;
        transaction.execute(
            "DELETE FROM bot_privacy_told WHERE bot_id = ?1",
            params![bot_id],
        )?;
        transaction.commit()?;
        Ok(())
    }

    /// Note that a memory was written by a personal bot.
    pub(crate) fn note_bot_memory(&self, memory_id: &str, bot_id: &str) -> Result<(), ServerError> {
        self.lock().execute(
            "INSERT OR IGNORE INTO bot_privacy_memories (memory_id, bot_id) VALUES (?1, ?2)",
            params![memory_id, bot_id],
        )?;
        Ok(())
    }

    pub(crate) fn bot_of_memory(&self, memory_id: &str) -> Result<Option<String>, ServerError> {
        let conn = self.lock();
        conn.query_row(
            "SELECT bot_id FROM bot_privacy_memories WHERE memory_id = ?1",
            params![memory_id],
            |row| row.get(0),
        )
        .optional()
        .map_err(Into::into)
    }

    pub(crate) fn session_lineage(
        &self,
        session_id: &SessionId,
    ) -> Result<Option<Lineage>, ServerError> {
        let conn = self.lock();
        conn.query_row(
            "SELECT restricted_by_bot_id, project_id, parent_session_id FROM sessions WHERE id = ?1",
            params![session_id.0],
            |row| {
                let parent: Option<uuid::Uuid> = row.get(2)?;
                Ok(Lineage {
                    restricted_by: row.get(0)?,
                    project: row.get(1)?,
                    parent: parent.map(SessionId),
                })
            },
        )
        .optional()
        .map_err(Into::into)
    }
}
