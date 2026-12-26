//! Which utility model section a chat's background work belongs to.
//!
//! A bot chooses General or Private. Its own chat, the sessions and subagents
//! it starts, and chats made out of those follow it. The choice is read when a
//! job runs, so changing it takes effect on the next job. This is unrelated to
//! the "Private chat" feature, which lives in `privacy`.

use mahcode_core::SessionId;
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};

use crate::db::Database;
use crate::db::db_migrations::table_column_exists;
use crate::error::ServerError;

/// The two utility models a user can set up.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Section {
    #[default]
    General,
    Private,
}

impl Section {
    pub fn as_str(self) -> &'static str {
        match self {
            Section::General => "general",
            Section::Private => "private",
        }
    }

    pub fn parse(raw: &str) -> Self {
        if raw == "private" {
            Section::Private
        } else {
            Section::General
        }
    }

    /// The name shown to people.
    pub fn label(self) -> &'static str {
        match self {
            Section::General => "General",
            Section::Private => "Private",
        }
    }
}

/// How far up the chain of parents and owners a chat is followed.
const MAX_DEPTH: usize = 32;

/// Add the bot column, the table of chats that stay Private, and the triggers
/// that keep a deleted Private bot's or chat's descendants Private.
pub(crate) fn migrate(conn: &Connection) -> Result<(), ServerError> {
    if !table_column_exists(conn, "bots", "utility_section")? {
        conn.execute(
            "ALTER TABLE bots ADD COLUMN utility_section TEXT NOT NULL DEFAULT 'general'",
            [],
        )?;
    }
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS utility_private_sessions (
            session_id BLOB PRIMARY KEY REFERENCES sessions(id) ON DELETE CASCADE
        );
        -- Deleted chats that were Private. No foreign key: the row outlives them.
        CREATE TABLE IF NOT EXISTS utility_private_gone (
            session_id BLOB PRIMARY KEY
        );

        -- Every chat that is Private now, by mark, by its bot or by the chat
        -- it came from. A view, because a trigger cannot hold a WITH clause.
        DROP VIEW IF EXISTS utility_private_chain;
        CREATE VIEW utility_private_chain AS
        WITH RECURSIVE chain(id) AS (
            SELECT session_id FROM utility_private_sessions
            UNION SELECT session_id FROM utility_private_gone
            UNION SELECT session_id FROM bots
                  WHERE utility_section = 'private' AND session_id IS NOT NULL
            UNION SELECT s.id FROM chain c JOIN sessions s ON s.parent_session_id = c.id
                  WHERE NOT EXISTS (SELECT 1 FROM bots b WHERE b.session_id = s.id)
            UNION SELECT s.id FROM chain c JOIN sessions s ON s.owner_session_id = c.id
                  WHERE s.parent_session_id IS NULL
                    AND NOT EXISTS (SELECT 1 FROM bots b WHERE b.session_id = s.id)
        )
        SELECT id FROM chain;

        DROP TRIGGER IF EXISTS utility_keep_private_on_session_delete;
        CREATE TRIGGER utility_keep_private_on_session_delete
        BEFORE DELETE ON sessions
        WHEN EXISTS (SELECT 1 FROM utility_private_chain WHERE id = OLD.id)
        BEGIN
            INSERT OR IGNORE INTO utility_private_gone (session_id) VALUES (OLD.id);
            INSERT OR IGNORE INTO utility_private_sessions (session_id)
            SELECT id FROM sessions
            WHERE parent_session_id = OLD.id OR owner_session_id = OLD.id;
        END;

        CREATE TRIGGER IF NOT EXISTS utility_keep_private_on_bot_delete
        AFTER DELETE ON bots
        WHEN OLD.utility_section = 'private'
        BEGIN
            INSERT OR IGNORE INTO utility_private_sessions (session_id)
            SELECT id FROM sessions WHERE id = OLD.session_id;
        END;",
    )?;
    crate::db_utility_memory::migrate(conn)?;
    Ok(())
}

pub(crate) fn section_of(conn: &Connection, id: &SessionId) -> rusqlite::Result<Section> {
    let mut current = id.0;
    for _ in 0..MAX_DEPTH {
        let marked: bool = conn.query_row(
            "SELECT EXISTS (SELECT 1 FROM utility_private_sessions WHERE session_id = ?1)
                 OR EXISTS (SELECT 1 FROM utility_private_gone WHERE session_id = ?1)",
            params![current],
            |row| row.get(0),
        )?;
        if marked {
            return Ok(Section::Private);
        }
        let bot: Option<String> = conn
            .query_row(
                "SELECT utility_section FROM bots WHERE session_id = ?1",
                params![current],
                |row| row.get(0),
            )
            .optional()?;
        if let Some(section) = bot {
            return Ok(Section::parse(&section));
        }
        let up: Option<Option<uuid::Uuid>> = conn
            .query_row(
                "SELECT COALESCE(parent_session_id, owner_session_id) FROM sessions WHERE id = ?1",
                params![current],
                |row| row.get(0),
            )
            .optional()?;
        match up.flatten() {
            Some(next) => current = next,
            None => break,
        }
    }
    Ok(Section::General)
}

impl Database {
    /// The section of one chat's background work.
    pub fn session_section(&self, id: &SessionId) -> Result<Section, ServerError> {
        Ok(section_of(&self.lock(), id)?)
    }

    /// Private if any of `ids` is. A failed read counts as Private, so text is
    /// never sent to the General model by mistake.
    pub fn sessions_section(&self, ids: &[SessionId]) -> Section {
        let conn = self.lock();
        let private = ids
            .iter()
            .any(|id| !matches!(section_of(&conn, id), Ok(Section::General)));
        if private {
            Section::Private
        } else {
            Section::General
        }
    }

    /// Keep `derived` Private when the chat it was made from is.
    pub fn carry_section(
        &self,
        source: &SessionId,
        derived: &SessionId,
    ) -> Result<(), ServerError> {
        if self.sessions_section(std::slice::from_ref(source)) == Section::Private {
            self.keep_private(derived)?;
        }
        Ok(())
    }

    /// Mark a chat whose text came from a Private one.
    pub fn keep_private(&self, id: &SessionId) -> Result<(), ServerError> {
        self.lock().execute(
            "INSERT OR IGNORE INTO utility_private_sessions (session_id) VALUES (?1)",
            params![id.0],
        )?;
        Ok(())
    }

    /// Whether any chat of a workspace is Private.
    pub fn workspace_section(&self, workspace_id: &str) -> Result<Section, ServerError> {
        let ids: Vec<SessionId> = {
            let conn = self.lock();
            let mut stmt = conn.prepare("SELECT id FROM sessions WHERE workspace_id = ?1")?;
            let rows = stmt.query_map(params![workspace_id], |row| row.get(0).map(SessionId))?;
            rows.collect::<rusqlite::Result<_>>()?
        };
        Ok(self.sessions_section(&ids))
    }

    /// The section a bot chose.
    pub fn bot_section(&self, bot_id: &str) -> Result<Section, ServerError> {
        let raw: Option<String> = self
            .lock()
            .query_row(
                "SELECT utility_section FROM bots WHERE id = ?1",
                params![bot_id],
                |row| row.get(0),
            )
            .optional()?;
        Ok(raw.as_deref().map(Section::parse).unwrap_or_default())
    }

    pub fn set_bot_section(&self, bot_id: &str, section: Section) -> Result<(), ServerError> {
        self.lock().execute(
            "UPDATE bots SET utility_section = ?1 WHERE id = ?2",
            params![section.as_str(), bot_id],
        )?;
        Ok(())
    }
}

#[cfg(test)]
#[path = "db_utility_tests.rs"]
mod tests;
