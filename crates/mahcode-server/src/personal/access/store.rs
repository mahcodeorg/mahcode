//! The tables: shared folders (removed ones are kept, see `lock/git.rs`),
//! access requests, and the bot each bot's requests are sent through.

use mahcode_core::{MessageId, SessionId};
use rusqlite::{Connection, OptionalExtension, Row, params};
use serde::Serialize;
use std::str::FromStr;

use crate::db::Database;
use crate::error::ServerError;

/// A repository found in a shared folder when it was shared.
pub(crate) type Repo = (String, u64, u64);

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub(crate) struct Folder {
    pub id: String,
    pub bot_id: String,
    /// The real path when it was shared.
    pub path: String,
    pub write: bool,
    pub created_at: i64,
    /// It led somewhere else at least once; given again, it works again.
    pub stale: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Status {
    Pending,
    Allowed,
    ReadOnly,
    Denied,
    Expired,
    /// The folder could no longer be shared when it was answered.
    Cancelled,
}

impl Status {
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::Allowed => "allowed",
            Self::ReadOnly => "read_only",
            Self::Denied => "denied",
            Self::Expired => "expired",
            Self::Cancelled => "cancelled",
        }
    }

    fn parse(raw: &str) -> Self {
        match raw {
            "pending" => Self::Pending,
            "allowed" => Self::Allowed,
            "read_only" => Self::ReadOnly,
            "expired" => Self::Expired,
            "cancelled" => Self::Cancelled,
            _ => Self::Denied,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub(crate) struct Request {
    pub id: String,
    pub bot_id: String,
    pub path: String,
    pub write: bool,
    /// The bot's words. Left out while its chat is private.
    pub reason: String,
    pub status: Status,
    pub created_at: i64,
    pub decided_at: Option<i64>,
    /// The chat message that told the bot the answer.
    pub notice_id: Option<MessageId>,
    #[serde(skip)]
    pub notice_due: bool,
    /// The Telegram chat the asking turn was answering.
    #[serde(skip)]
    pub follow_chat: Option<i64>,
}

pub(crate) fn migrate(conn: &Connection) -> Result<(), ServerError> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS bot_folders (
            id TEXT PRIMARY KEY,
            bot_id TEXT NOT NULL,
            path TEXT NOT NULL,
            write INTEGER NOT NULL,
            created_at INTEGER NOT NULL,
            removed_at INTEGER,
            stale INTEGER NOT NULL DEFAULT 0,
            repos TEXT NOT NULL DEFAULT '[]'
        );
        CREATE INDEX IF NOT EXISTS idx_bot_folders ON bot_folders(bot_id, removed_at);
        CREATE TABLE IF NOT EXISTS bot_access_requests (
            id TEXT PRIMARY KEY,
            bot_id TEXT NOT NULL,
            path TEXT NOT NULL,
            write INTEGER NOT NULL,
            reason TEXT NOT NULL,
            status TEXT NOT NULL,
            created_at INTEGER NOT NULL,
            decided_at INTEGER,
            notice_id TEXT,
            notice_due INTEGER NOT NULL DEFAULT 0,
            tries INTEGER NOT NULL DEFAULT 0,
            follow_chat INTEGER
        );
        CREATE INDEX IF NOT EXISTS idx_access_requests ON bot_access_requests(bot_id, status);
        CREATE TABLE IF NOT EXISTS bot_access_delivery (
            bot_id TEXT PRIMARY KEY,
            via_bot_id TEXT NOT NULL
        );",
    )?;
    Ok(())
}

fn folder(row: &Row<'_>) -> rusqlite::Result<Folder> {
    Ok(Folder {
        id: row.get(0)?,
        bot_id: row.get(1)?,
        path: row.get(2)?,
        write: row.get(3)?,
        created_at: row.get(4)?,
        stale: row.get(5)?,
    })
}

const FOLDER: &str = "SELECT id, bot_id, path, write, created_at, stale FROM bot_folders";

fn request(row: &Row<'_>) -> rusqlite::Result<Request> {
    let notice: Option<String> = row.get(8)?;
    Ok(Request {
        id: row.get(0)?,
        bot_id: row.get(1)?,
        path: row.get(2)?,
        write: row.get(3)?,
        reason: row.get(4)?,
        status: Status::parse(&row.get::<_, String>(5)?),
        created_at: row.get(6)?,
        decided_at: row.get(7)?,
        notice_id: notice.and_then(|id| MessageId::from_str(&id).ok()),
        notice_due: row.get(9)?,
        follow_chat: row.get(10)?,
    })
}

const REQUEST: &str = "SELECT id, bot_id, path, write, reason, status, created_at, decided_at, \
     notice_id, notice_due, follow_chat FROM bot_access_requests";

pub(crate) fn folders_in(conn: &Connection, bot_id: &str) -> rusqlite::Result<Vec<Folder>> {
    let mut stmt = conn.prepare(&format!(
        "{FOLDER} WHERE bot_id = ?1 AND removed_at IS NULL ORDER BY created_at, path"
    ))?;
    stmt.query_map(params![bot_id], folder)?.collect()
}

pub(crate) fn request_in(conn: &Connection, id: &str) -> rusqlite::Result<Option<Request>> {
    conn.query_row(&format!("{REQUEST} WHERE id = ?1"), params![id], request)
        .optional()
}

pub(crate) fn requests_in(
    conn: &Connection,
    condition: &str,
    values: impl rusqlite::Params,
) -> rusqlite::Result<Vec<Request>> {
    let mut stmt = conn.prepare(&format!("{REQUEST} WHERE {condition}"))?;
    stmt.query_map(values, request)?.collect()
}

impl Database {
    pub(crate) fn bot_folders(&self, bot_id: &str) -> Result<Vec<Folder>, ServerError> {
        Ok(folders_in(&self.lock(), bot_id)?)
    }

    pub(crate) fn mark_folder_stale(&self, id: &str) -> Result<(), ServerError> {
        self.lock().execute(
            "UPDATE bot_folders SET stale = 1 WHERE id = ?1",
            params![id],
        )?;
        Ok(())
    }

    /// Every folder ever shared for writing, with its repositories.
    pub(crate) fn written_folders(&self) -> Result<Vec<(String, Vec<Repo>)>, ServerError> {
        let conn = self.lock();
        let mut stmt = conn.prepare("SELECT path, repos FROM bot_folders WHERE write = 1")?;
        let rows = stmt.query_map([], |row| {
            let repos: String = row.get(1)?;
            Ok((
                row.get(0)?,
                serde_json::from_str(&repos).unwrap_or_default(),
            ))
        })?;
        rows.collect::<rusqlite::Result<_>>().map_err(Into::into)
    }

    pub(crate) fn access_request(&self, id: &str) -> Result<Option<Request>, ServerError> {
        Ok(request_in(&self.lock(), id)?)
    }

    /// Newest first.
    pub(crate) fn access_requests(
        &self,
        bot_id: &str,
        limit: usize,
    ) -> Result<Vec<Request>, ServerError> {
        Ok(requests_in(
            &self.lock(),
            "bot_id = ?1 ORDER BY status <> 'pending', created_at DESC, rowid DESC LIMIT ?2",
            params![bot_id, limit as i64],
        )?)
    }

    pub(crate) fn pending_access_requests(&self) -> Result<Vec<Request>, ServerError> {
        Ok(requests_in(
            &self.lock(),
            "status = 'pending' ORDER BY created_at, rowid",
            [],
        )?)
    }

    pub(crate) fn due_access_notices(&self) -> Result<Vec<Request>, ServerError> {
        Ok(requests_in(
            &self.lock(),
            "notice_due = 1 ORDER BY decided_at, rowid",
            [],
        )?)
    }

    pub(crate) fn waiting_access_count(&self, bot_id: &str) -> Result<usize, ServerError> {
        let count: i64 = self.lock().query_row(
            "SELECT COUNT(*) FROM bot_access_requests WHERE bot_id = ?1 AND status = 'pending'",
            params![bot_id],
            |row| row.get(0),
        )?;
        Ok(usize::try_from(count).unwrap_or_default())
    }

    pub(crate) fn close_access_notice(&self, id: &str) -> Result<(), ServerError> {
        self.lock().execute(
            "UPDATE bot_access_requests SET notice_due = 0 WHERE id = ?1",
            params![id],
        )?;
        Ok(())
    }

    /// Count one failed start; answers how many there were.
    pub(crate) fn retry_access_notice(&self, id: &str) -> Result<i64, ServerError> {
        let conn = self.lock();
        conn.execute(
            "UPDATE bot_access_requests SET tries = tries + 1 WHERE id = ?1",
            params![id],
        )?;
        Ok(conn.query_row(
            "SELECT tries FROM bot_access_requests WHERE id = ?1",
            params![id],
            |row| row.get(0),
        )?)
    }

    pub(crate) fn access_via(&self, bot_id: &str) -> Result<Option<String>, ServerError> {
        self.lock()
            .query_row(
                "SELECT via_bot_id FROM bot_access_delivery WHERE bot_id = ?1",
                params![bot_id],
                |row| row.get(0),
            )
            .optional()
            .map_err(Into::into)
    }

    pub(crate) fn set_access_via(
        &self,
        bot_id: &str,
        via: Option<&str>,
    ) -> Result<(), ServerError> {
        let conn = self.lock();
        match via {
            Some(via) => conn.execute(
                "INSERT INTO bot_access_delivery (bot_id, via_bot_id) VALUES (?1, ?2)
                 ON CONFLICT(bot_id) DO UPDATE SET via_bot_id = ?2",
                params![bot_id, via],
            )?,
            None => conn.execute(
                "DELETE FROM bot_access_delivery WHERE bot_id = ?1",
                params![bot_id],
            )?,
        };
        Ok(())
    }

    /// Forget a deleted bot's access. Its folders stay as removed ones.
    pub(crate) fn delete_bot_access(&self, bot_id: &str) -> Result<(), ServerError> {
        let conn = self.lock();
        conn.execute(
            "UPDATE bot_folders SET removed_at = ?2 WHERE bot_id = ?1 AND removed_at IS NULL",
            params![bot_id, chrono::Utc::now().timestamp()],
        )?;
        conn.execute(
            "DELETE FROM bot_access_requests WHERE bot_id = ?1",
            params![bot_id],
        )?;
        conn.execute(
            "DELETE FROM bot_access_delivery WHERE bot_id = ?1 OR via_bot_id = ?1",
            params![bot_id],
        )?;
        Ok(())
    }

    /// The chat session a request's bot talks in.
    pub(crate) fn access_bot_session(&self, bot_id: &str) -> Option<SessionId> {
        self.get_bot(bot_id)
            .ok()
            .flatten()
            .map(|bot| bot.session_id)
    }
}
