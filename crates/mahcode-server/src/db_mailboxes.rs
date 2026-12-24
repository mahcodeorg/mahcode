//! Agent mailboxes: one watched file per bot (see `mailbox`).

use chrono::Utc;
use rusqlite::{Connection, OptionalExtension, Row, params};

use crate::db::Database;
use crate::error::ServerError;

pub(crate) fn migrate_mailboxes(conn: &Connection) -> Result<(), ServerError> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS bot_mailboxes (
            id TEXT PRIMARY KEY,
            project_id TEXT NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
            bot_id TEXT NOT NULL UNIQUE REFERENCES bots(id) ON DELETE CASCADE,
            file_path TEXT NOT NULL,
            remote TEXT NOT NULL,
            branch TEXT NOT NULL,
            instructions TEXT NOT NULL DEFAULT '',
            enabled INTEGER NOT NULL DEFAULT 1,
            last_commit TEXT,
            last_checked_at INTEGER,
            last_error TEXT,
            failures INTEGER NOT NULL DEFAULT 0,
            notified INTEGER NOT NULL DEFAULT 0,
            last_change_author TEXT,
            last_change_at INTEGER,
            waiting INTEGER NOT NULL DEFAULT 0,
            pending_message_id TEXT,
            pending_commit TEXT,
            generation INTEGER NOT NULL DEFAULT 0,
            created_at INTEGER NOT NULL,
            updated_at INTEGER NOT NULL,
            UNIQUE (project_id, file_path)
        );",
    )?;
    Ok(())
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Mailbox {
    pub id: String,
    pub project_id: String,
    pub bot_id: String,
    pub file_path: String,
    pub remote: String,
    pub branch: String,
    pub instructions: String,
    pub enabled: bool,
    /// The last handled commit; `None` until the first successful fetch.
    pub last_commit: Option<String>,
    pub last_checked_at: Option<i64>,
    pub last_error: Option<String>,
    /// Scheduled checks that failed in a row.
    pub failures: i64,
    /// The user was told about the failures.
    pub notified: bool,
    pub last_change_author: Option<String>,
    pub last_change_at: Option<i64>,
    /// New entries wait until the bot can take them.
    pub waiting: bool,
    /// A message handed to the bot and not yet seen in its transcript.
    pub pending_message_id: Option<String>,
    /// Becomes `last_commit` once that message is there.
    pub pending_commit: Option<String>,
    /// Bumped by every settings change; a check writes only what it read.
    pub generation: i64,
    pub created_at: i64,
    pub updated_at: i64,
}

const COLUMNS: &str = "id, project_id, bot_id, file_path, remote, branch, instructions, enabled, \
    last_commit, last_checked_at, last_error, failures, notified, last_change_author, \
    last_change_at, waiting, pending_message_id, pending_commit, generation, created_at, updated_at";

fn from_row(row: &Row<'_>) -> rusqlite::Result<Mailbox> {
    Ok(Mailbox {
        id: row.get(0)?,
        project_id: row.get(1)?,
        bot_id: row.get(2)?,
        file_path: row.get(3)?,
        remote: row.get(4)?,
        branch: row.get(5)?,
        instructions: row.get(6)?,
        enabled: row.get(7)?,
        last_commit: row.get(8)?,
        last_checked_at: row.get(9)?,
        last_error: row.get(10)?,
        failures: row.get(11)?,
        notified: row.get(12)?,
        last_change_author: row.get(13)?,
        last_change_at: row.get(14)?,
        waiting: row.get(15)?,
        pending_message_id: row.get(16)?,
        pending_commit: row.get(17)?,
        generation: row.get(18)?,
        created_at: row.get(19)?,
        updated_at: row.get(20)?,
    })
}

impl Database {
    fn mailbox_where(&self, filter: &str, args: &[&str]) -> Result<Vec<Mailbox>, ServerError> {
        let conn = self.lock();
        let mut stmt = conn.prepare(&format!(
            "SELECT {COLUMNS} FROM bot_mailboxes WHERE {filter} ORDER BY created_at, id"
        ))?;
        let rows = stmt.query_map(rusqlite::params_from_iter(args), from_row)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub(crate) fn mailbox(&self, id: &str) -> Result<Option<Mailbox>, ServerError> {
        Ok(self.mailbox_where("id = ?1", &[id])?.pop())
    }

    pub(crate) fn mailbox_of_bot(&self, bot_id: &str) -> Result<Option<Mailbox>, ServerError> {
        Ok(self.mailbox_where("bot_id = ?1", &[bot_id])?.pop())
    }

    pub(crate) fn mailbox_of_file(
        &self,
        project_id: &str,
        file_path: &str,
    ) -> Result<Option<Mailbox>, ServerError> {
        Ok(self
            .mailbox_where("project_id = ?1 AND file_path = ?2", &[project_id, file_path])?
            .pop())
    }

    pub(crate) fn enabled_mailboxes(&self) -> Result<Vec<Mailbox>, ServerError> {
        self.mailbox_where("enabled = 1", &[])
    }

    /// Insert or replace the whole row, as the user's settings change does.
    pub(crate) fn put_mailbox(&self, m: &Mailbox) -> Result<(), ServerError> {
        self.lock().execute(
            &format!(
                "INSERT INTO bot_mailboxes ({COLUMNS}) VALUES \
                 (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18, ?19, ?20, ?21) \
                 ON CONFLICT(id) DO UPDATE SET bot_id = ?3, file_path = ?4, remote = ?5, \
                 branch = ?6, instructions = ?7, enabled = ?8, last_commit = ?9, \
                 last_checked_at = ?10, last_error = ?11, failures = ?12, notified = ?13, \
                 last_change_author = ?14, last_change_at = ?15, waiting = ?16, \
                 pending_message_id = ?17, pending_commit = ?18, generation = ?19, updated_at = ?21"
            ),
            params![
                m.id,
                m.project_id,
                m.bot_id,
                m.file_path,
                m.remote,
                m.branch,
                m.instructions,
                m.enabled,
                m.last_commit,
                m.last_checked_at,
                m.last_error,
                m.failures,
                m.notified,
                m.last_change_author,
                m.last_change_at,
                m.waiting,
                m.pending_message_id,
                m.pending_commit,
                m.generation,
                m.created_at,
                m.updated_at,
            ],
        )?;
        Ok(())
    }

    /// Store what a check learned, unless the settings changed under it.
    pub(crate) fn save_mailbox_progress(&self, m: &Mailbox) -> Result<bool, ServerError> {
        let changed = self.lock().execute(
            "UPDATE bot_mailboxes SET last_commit = ?1, last_checked_at = ?2, last_error = ?3, \
             failures = ?4, notified = ?5, last_change_author = ?6, last_change_at = ?7, \
             waiting = ?8, pending_message_id = ?9, pending_commit = ?10, updated_at = ?11 \
             WHERE id = ?12 AND generation = ?13",
            params![
                m.last_commit,
                m.last_checked_at,
                m.last_error,
                m.failures,
                m.notified,
                m.last_change_author,
                m.last_change_at,
                m.waiting,
                m.pending_message_id,
                m.pending_commit,
                Utc::now().timestamp_millis(),
                m.id,
                m.generation,
            ],
        )?;
        Ok(changed > 0)
    }

    pub(crate) fn delete_mailbox(&self, id: &str) -> Result<bool, ServerError> {
        Ok(self.lock().execute("DELETE FROM bot_mailboxes WHERE id = ?1", [id])? > 0)
    }

    /// Whether a mailbox exists in the database, for tests and diagnostics.
    #[cfg(test)]
    pub(crate) fn mailbox_count(&self) -> Result<i64, ServerError> {
        Ok(self
            .lock()
            .query_row("SELECT COUNT(*) FROM bot_mailboxes", [], |r| r.get(0))
            .optional()?
            .unwrap_or(0))
    }
}
