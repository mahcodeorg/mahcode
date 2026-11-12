//! Relay SQLite store (design §2.5): machines and client-token hashes only.

use std::path::Path;
use std::sync::Mutex;

use rusqlite::{Connection, OptionalExtension, params};

use crate::relay_proto::control::ClientTokenInfo;
use crate::relay_proto::ids::unix_now;

/// Thread-safe relay database.
pub struct RelayDb {
    conn: Mutex<Connection>,
}

type DbResult<T> = Result<T, rusqlite::Error>;

const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS relay_meta (key TEXT PRIMARY KEY, value TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS machines (
  id TEXT PRIMARY KEY, name TEXT NOT NULL, secret_hash TEXT NOT NULL,
  created_at INTEGER NOT NULL, last_seen_at INTEGER);
CREATE TABLE IF NOT EXISTS client_tokens (
  token_hash TEXT PRIMARY KEY, token_id TEXT NOT NULL,
  machine_id TEXT NOT NULL REFERENCES machines(id) ON DELETE CASCADE,
  label TEXT NOT NULL, created_at INTEGER NOT NULL, last_used_at INTEGER,
  UNIQUE (machine_id, token_id));
INSERT OR IGNORE INTO relay_meta (key, value) VALUES ('schema_version', '1');
";

impl RelayDb {
    /// Open (or create) the database file.
    pub fn open(path: &Path) -> DbResult<Self> {
        let conn = Connection::open(path)?;
        conn.pragma_update(None, "journal_mode", "WAL")?;
        Self::init(conn)
    }

    /// In-memory database (tests).
    pub fn open_in_memory() -> DbResult<Self> {
        Self::init(Connection::open_in_memory()?)
    }

    fn init(conn: Connection) -> DbResult<Self> {
        conn.pragma_update(None, "foreign_keys", "ON")?;
        conn.execute_batch(SCHEMA)?;
        Ok(Self {
            conn: Mutex::new(conn),
        })
    }

    fn with<T>(&self, f: impl FnOnce(&Connection) -> DbResult<T>) -> DbResult<T> {
        let conn = self
            .conn
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        f(&conn)
    }

    /// Number of registered machines.
    pub fn machine_count(&self) -> DbResult<usize> {
        self.with(|c| c.query_row("SELECT COUNT(*) FROM machines", [], |r| r.get::<_, i64>(0)))
            .map(|count| usize::try_from(count).unwrap_or(usize::MAX))
    }

    /// Insert a machine.
    pub fn insert_machine(&self, id: &str, name: &str, secret_hash: &str) -> DbResult<()> {
        self.with(|c| {
            c.execute(
                "INSERT INTO machines (id, name, secret_hash, created_at) VALUES (?1, ?2, ?3, ?4)",
                params![id, name, secret_hash, unix_now()],
            )
            .map(drop)
        })
    }

    /// Stored secret hash of a machine.
    pub fn machine_secret_hash(&self, id: &str) -> DbResult<Option<String>> {
        self.with(|c| {
            c.query_row(
                "SELECT secret_hash FROM machines WHERE id = ?1",
                [id],
                |r| r.get(0),
            )
            .optional()
        })
    }

    /// Record a tunnel connection.
    pub fn touch_machine(&self, id: &str) -> DbResult<()> {
        self.with(|c| {
            c.execute(
                "UPDATE machines SET last_seen_at = ?2 WHERE id = ?1",
                params![id, unix_now()],
            )
            .map(drop)
        })
    }

    /// Rename a machine.
    pub fn set_machine_name(&self, id: &str, name: &str) -> DbResult<()> {
        self.with(|c| {
            c.execute(
                "UPDATE machines SET name = ?2 WHERE id = ?1",
                params![id, name],
            )
            .map(drop)
        })
    }

    /// Delete a machine and (cascade) its tokens.
    pub fn delete_machine(&self, id: &str) -> DbResult<()> {
        self.with(|c| {
            c.execute("DELETE FROM machines WHERE id = ?1", [id])
                .map(drop)
        })
    }

    /// Register a client token hash.
    pub fn add_token(
        &self,
        machine_id: &str,
        token_id: &str,
        hash: &str,
        label: &str,
    ) -> DbResult<()> {
        self.with(|c| {
            c.execute(
                "INSERT INTO client_tokens (token_hash, token_id, machine_id, label, created_at)
                 VALUES (?1, ?2, ?3, ?4, ?5)",
                params![hash, token_id, machine_id, label, unix_now()],
            )
            .map(drop)
        })
    }

    /// Revoke a token (idempotent).
    pub fn revoke_token(&self, machine_id: &str, token_id: &str) -> DbResult<()> {
        self.with(|c| {
            c.execute(
                "DELETE FROM client_tokens WHERE machine_id = ?1 AND token_id = ?2",
                params![machine_id, token_id],
            )
            .map(drop)
        })
    }

    /// Tokens of a machine.
    pub fn list_tokens(&self, machine_id: &str) -> DbResult<Vec<ClientTokenInfo>> {
        self.with(|c| {
            let mut stmt = c.prepare(
                "SELECT token_id, label, created_at, last_used_at FROM client_tokens
                 WHERE machine_id = ?1 ORDER BY created_at",
            )?;
            let rows = stmt.query_map([machine_id], |r| {
                Ok(ClientTokenInfo {
                    token_id: r.get(0)?,
                    label: r.get(1)?,
                    created_at: r.get(2)?,
                    last_used_at: r.get(3)?,
                })
            })?;
            rows.collect()
        })
    }

    /// `(machine_id, token_id)` of a token hash; refreshes `last_used_at` at most once a minute.
    pub fn lookup_token(&self, hash: &str) -> DbResult<Option<(String, String)>> {
        self.with(|c| {
            let found = c
                .query_row(
                    "SELECT machine_id, token_id FROM client_tokens WHERE token_hash = ?1",
                    [hash],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )
                .optional()?;
            if found.is_some() {
                let now = unix_now();
                c.execute(
                    "UPDATE client_tokens SET last_used_at = ?2 WHERE token_hash = ?1
                     AND (last_used_at IS NULL OR last_used_at <= ?3)",
                    params![hash, now, now - 60],
                )?;
            }
            Ok(found)
        })
    }
}
