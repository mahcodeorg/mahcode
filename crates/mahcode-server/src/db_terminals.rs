//! SQLite persistence for project terminals (`project_terminals` table).

use chrono::{DateTime, SecondsFormat, Utc};
use rusqlite::{Connection, params};

use crate::error::ServerError;
use crate::terminals::{TerminalRecord, TerminalStatus};

pub(super) fn migrate_project_terminals(conn: &Connection) -> Result<(), ServerError> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS project_terminals (
            id TEXT PRIMARY KEY,
            project_id TEXT NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
            title TEXT NOT NULL,
            cwd TEXT NOT NULL,
            cols INTEGER NOT NULL,
            rows INTEGER NOT NULL,
            save_history INTEGER NOT NULL DEFAULT 1,
            history_tail BLOB NOT NULL DEFAULT X'',
            created_at TEXT NOT NULL,
            updated_at TEXT NOT NULL
        );
        CREATE INDEX IF NOT EXISTS idx_project_terminals_project
            ON project_terminals(project_id, created_at);",
    )?;
    Ok(())
}

fn format_ts(dt: DateTime<Utc>) -> String {
    dt.to_rfc3339_opts(SecondsFormat::Millis, true)
}

fn parse_ts(raw: &str) -> DateTime<Utc> {
    DateTime::parse_from_rfc3339(raw)
        .map(|dt| dt.with_timezone(&Utc))
        .unwrap_or_else(|_| Utc::now())
}

impl super::Database {
    /// Insert or update a terminal's metadata without clobbering `history_tail`.
    pub fn upsert_terminal(&self, rec: &TerminalRecord) -> Result<(), ServerError> {
        let conn = self.lock();
        let now = format_ts(Utc::now());
        conn.execute(
            "INSERT INTO project_terminals (
                id, project_id, title, cwd, cols, rows, save_history, created_at, updated_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)
             ON CONFLICT(id) DO UPDATE SET
                title = excluded.title,
                cwd = excluded.cwd,
                cols = excluded.cols,
                rows = excluded.rows,
                save_history = excluded.save_history,
                updated_at = excluded.updated_at",
            params![
                rec.id,
                rec.project_id,
                rec.title,
                rec.cwd,
                i64::from(rec.cols),
                i64::from(rec.rows),
                rec.save_history,
                format_ts(rec.created_at),
                now,
            ],
        )?;
        Ok(())
    }

    /// Update a terminal's title and `save_history` flag.
    pub fn update_terminal_meta(
        &self,
        id: &str,
        title: &str,
        save_history: bool,
    ) -> Result<(), ServerError> {
        let conn = self.lock();
        let now = format_ts(Utc::now());
        conn.execute(
            "UPDATE project_terminals
             SET title = ?2, save_history = ?3, updated_at = ?4
             WHERE id = ?1",
            params![id, title, save_history, now],
        )?;
        Ok(())
    }

    /// Update a terminal's persisted dimensions.
    pub fn update_terminal_size(
        &self,
        id: &str,
        cols: u16,
        rows: u16,
    ) -> Result<(), ServerError> {
        let conn = self.lock();
        let now = format_ts(Utc::now());
        conn.execute(
            "UPDATE project_terminals
             SET cols = ?2, rows = ?3, updated_at = ?4
             WHERE id = ?1",
            params![id, i64::from(cols), i64::from(rows), now],
        )?;
        Ok(())
    }

    /// Persist the trimmed output tail for a terminal.
    pub fn save_terminal_history_tail(&self, id: &str, tail: &[u8]) -> Result<(), ServerError> {
        let conn = self.lock();
        let now = format_ts(Utc::now());
        conn.execute(
            "UPDATE project_terminals
             SET history_tail = ?2, updated_at = ?3
             WHERE id = ?1",
            params![id, tail, now],
        )?;
        Ok(())
    }

    /// Load all saved terminals and their persisted history tails, oldest first.
    pub fn list_saved_terminals(&self) -> Result<Vec<(TerminalRecord, Vec<u8>)>, ServerError> {
        let conn = self.lock();
        let mut stmt = conn.prepare(
            "SELECT id, project_id, title, cwd, cols, rows, save_history, history_tail, created_at
             FROM project_terminals
             ORDER BY created_at ASC",
        )?;
        let rows = stmt.query_map([], |row| {
            let cols: i64 = row.get(4)?;
            let rows_val: i64 = row.get(5)?;
            let created_raw: String = row.get(8)?;
            let rec = TerminalRecord {
                id: row.get(0)?,
                project_id: row.get(1)?,
                title: row.get(2)?,
                cwd: row.get(3)?,
                cols: cols.clamp(1, i64::from(u16::MAX)) as u16,
                rows: rows_val.clamp(1, i64::from(u16::MAX)) as u16,
                status: TerminalStatus::Running,
                save_history: row.get(6)?,
                created_at: parse_ts(&created_raw),
            };
            let tail: Vec<u8> = row.get(7)?;
            Ok((rec, tail))
        })?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row?);
        }
        Ok(out)
    }

    /// Delete a single terminal row by ID.
    pub fn delete_terminal(&self, id: &str) -> Result<(), ServerError> {
        let conn = self.lock();
        conn.execute("DELETE FROM project_terminals WHERE id = ?1", params![id])?;
        Ok(())
    }

    /// Delete all terminal rows belonging to `project_id`.
    pub fn delete_terminals_for_project(&self, project_id: &str) -> Result<(), ServerError> {
        let conn = self.lock();
        conn.execute(
            "DELETE FROM project_terminals WHERE project_id = ?1",
            params![project_id],
        )?;
        Ok(())
    }
}
