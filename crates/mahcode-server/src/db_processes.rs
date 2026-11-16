//! Persistence for background processes (`background_processes` table).
//!
//! Timestamps are Unix epoch microseconds. Rows are not tied to `sessions`
//! by a foreign key so engine adapters may register processes for sessions
//! whose rows are written later; they are removed with their session by
//! [`Database::delete_session_processes`].

use std::path::PathBuf;

use mahcode_core::{BackgroundProcess, ProcessEngine, ProcessStatus};

use super::*;

pub(super) fn migrate_background_processes(conn: &Connection) -> Result<(), ServerError> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS background_processes (
            id TEXT PRIMARY KEY,
            session_id TEXT NOT NULL,
            engine TEXT NOT NULL,
            command TEXT NOT NULL,
            cwd TEXT,
            status TEXT NOT NULL,
            exit_code INTEGER,
            pid INTEGER,
            started_at INTEGER NOT NULL,
            ended_at INTEGER,
            log_path TEXT NOT NULL,
            killable INTEGER NOT NULL DEFAULT 0,
            detached INTEGER NOT NULL DEFAULT 0,
            tool_call_id TEXT
        );
        CREATE INDEX IF NOT EXISTS idx_background_processes_session
            ON background_processes(session_id, started_at);
        CREATE INDEX IF NOT EXISTS idx_background_processes_status
            ON background_processes(status);",
    )?;
    Ok(())
}

const COLUMNS: &str = "id, session_id, engine, command, cwd, status, exit_code, pid, \
     started_at, ended_at, log_path, killable, detached, tool_call_id";

fn row_to_process(row: &rusqlite::Row<'_>) -> rusqlite::Result<BackgroundProcess> {
    let session: String = row.get(1)?;
    let session_id = Uuid::parse_str(&session)
        .map(SessionId)
        .map_err(|error| Error::FromSqlConversionFailure(1, Type::Text, Box::new(error)))?;
    let engine: String = row.get(2)?;
    let engine = ProcessEngine::parse(&engine).ok_or_else(|| {
        Error::FromSqlConversionFailure(2, Type::Text, format!("bad engine {engine}").into())
    })?;
    let status: String = row.get(5)?;
    let status = ProcessStatus::parse(&status).ok_or_else(|| {
        Error::FromSqlConversionFailure(5, Type::Text, format!("bad status {status}").into())
    })?;
    let pid: Option<i64> = row.get(7)?;
    let started_at: i64 = row.get(8)?;
    let ended_at: Option<i64> = row.get(9)?;
    let log_path: String = row.get(10)?;
    Ok(BackgroundProcess {
        id: row.get(0)?,
        session_id,
        engine,
        command: row.get(3)?,
        cwd: row.get(4)?,
        status,
        exit_code: row.get(6)?,
        pid: pid.and_then(|pid| u32::try_from(pid).ok()),
        started_at: micros_to_datetime(started_at),
        ended_at: ended_at.map(micros_to_datetime),
        log_path: PathBuf::from(log_path),
        killable: row.get(11)?,
        detached: row.get(12)?,
        tool_call_id: row.get(13)?,
    })
}

fn micros_to_datetime(micros: i64) -> DateTime<Utc> {
    DateTime::from_timestamp_micros(micros).unwrap_or_default()
}

impl Database {
    /// Insert or replace a background process record.
    pub fn upsert_background_process(
        &self,
        process: &BackgroundProcess,
    ) -> Result<(), ServerError> {
        let conn = self.lock();
        conn.execute(
            &format!(
                "INSERT OR REPLACE INTO background_processes ({COLUMNS})
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14)"
            ),
            params![
                process.id,
                process.session_id.0.to_string(),
                process.engine.as_str(),
                process.command,
                process.cwd,
                process.status.as_str(),
                process.exit_code,
                process.pid.map(i64::from),
                process.started_at.timestamp_micros(),
                process.ended_at.map(|at| at.timestamp_micros()),
                process.log_path.to_string_lossy(),
                process.killable,
                process.detached,
                process.tool_call_id,
            ],
        )?;
        Ok(())
    }

    /// Load one background process by id.
    pub fn get_background_process(
        &self,
        id: &str,
    ) -> Result<Option<BackgroundProcess>, ServerError> {
        let conn = self.lock();
        let process = conn
            .query_row(
                &format!("SELECT {COLUMNS} FROM background_processes WHERE id = ?1"),
                params![id],
                row_to_process,
            )
            .optional()?;
        Ok(process)
    }

    /// Every background process of `session_id`, newest first.
    pub fn list_background_processes(
        &self,
        session_id: SessionId,
    ) -> Result<Vec<BackgroundProcess>, ServerError> {
        self.query_processes(
            &format!(
                "SELECT {COLUMNS} FROM background_processes WHERE session_id = ?1
                 ORDER BY started_at DESC, id DESC"
            ),
            Some(session_id.0.to_string()),
        )
    }

    /// Every background process still marked `running` (startup recovery).
    pub fn list_running_background_processes(&self) -> Result<Vec<BackgroundProcess>, ServerError> {
        self.query_processes(
            &format!(
                "SELECT {COLUMNS} FROM background_processes WHERE status = 'running'
                 ORDER BY started_at DESC"
            ),
            None,
        )
    }

    /// Remove every background process record of `session_id`.
    pub fn delete_session_processes(&self, session_id: SessionId) -> Result<usize, ServerError> {
        let conn = self.lock();
        Ok(conn.execute(
            "DELETE FROM background_processes WHERE session_id = ?1",
            params![session_id.0.to_string()],
        )?)
    }

    fn query_processes(
        &self,
        sql: &str,
        arg: Option<String>,
    ) -> Result<Vec<BackgroundProcess>, ServerError> {
        let conn = self.lock();
        let mut statement = conn.prepare(sql)?;
        let rows = match arg {
            Some(arg) => statement.query_map(params![arg], row_to_process)?,
            None => statement.query_map([], row_to_process)?,
        };
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }
}
