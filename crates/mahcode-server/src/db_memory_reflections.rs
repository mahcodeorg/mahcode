//! Persistence for session reflection tracking and reflection run history.

use chrono::{DateTime, Utc};
use mahcode_core::SessionId;
use rusqlite::types::Type;
use rusqlite::{Connection, Error, params};
use uuid::Uuid;

use crate::db::Database;
use crate::db_memories::{parse_ts, ts};
use crate::db_memories_types::{
    PendingReflectionSession, ReflectionRunCounters, ReflectionRunRecord, ReflectionRunStatus,
    ReflectionTrigger,
};
use crate::error::ServerError;

/// Create the memory, FTS5, session-reflection, and reflection-run tables.
pub(crate) fn migrate_memories(conn: &Connection) -> Result<(), ServerError> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS memories (
            id TEXT PRIMARY KEY,
            scope TEXT NOT NULL,
            project_id TEXT REFERENCES projects(id) ON DELETE CASCADE,
            kind TEXT NOT NULL,
            content TEXT NOT NULL,
            evidence_json TEXT NOT NULL DEFAULT '[]',
            confidence REAL NOT NULL DEFAULT 0.5,
            confirm_count INTEGER NOT NULL DEFAULT 1,
            status TEXT NOT NULL DEFAULT 'active',
            source TEXT NOT NULL,
            superseded_by TEXT,
            created_at TEXT NOT NULL,
            updated_at TEXT NOT NULL,
            last_confirmed_at TEXT NOT NULL
         );
         CREATE VIRTUAL TABLE IF NOT EXISTS memories_fts USING fts5(
            content,
            content='memories',
            content_rowid='rowid'
         );
         CREATE TRIGGER IF NOT EXISTS memories_ai AFTER INSERT ON memories BEGIN
            INSERT INTO memories_fts(rowid, content) VALUES (new.rowid, new.content);
         END;
         CREATE TRIGGER IF NOT EXISTS memories_ad AFTER DELETE ON memories BEGIN
            INSERT INTO memories_fts(memories_fts, rowid, content)
            VALUES('delete', old.rowid, old.content);
         END;
         CREATE TRIGGER IF NOT EXISTS memories_au AFTER UPDATE OF content ON memories BEGIN
            INSERT INTO memories_fts(memories_fts, rowid, content)
            VALUES('delete', old.rowid, old.content);
            INSERT INTO memories_fts(rowid, content) VALUES (new.rowid, new.content);
         END;
         CREATE TABLE IF NOT EXISTS session_reflections (
            session_id TEXT PRIMARY KEY REFERENCES sessions(id) ON DELETE CASCADE,
            last_message_at TEXT NOT NULL,
            reflected_at TEXT NOT NULL,
            run_id TEXT
         );
         CREATE TABLE IF NOT EXISTS reflection_runs (
            id TEXT PRIMARY KEY,
            trigger TEXT NOT NULL,
            model TEXT NOT NULL,
            started_at TEXT NOT NULL,
            finished_at TEXT,
            status TEXT NOT NULL,
            sessions_seen INTEGER NOT NULL DEFAULT 0,
            added INTEGER NOT NULL DEFAULT 0,
            updated INTEGER NOT NULL DEFAULT 0,
            superseded INTEGER NOT NULL DEFAULT 0,
            input_tokens INTEGER,
            output_tokens INTEGER,
            error TEXT
         );
         CREATE INDEX IF NOT EXISTS idx_memories_scope_project_status
            ON memories(scope, project_id, status);
         CREATE INDEX IF NOT EXISTS idx_reflection_runs_started_at
            ON reflection_runs(started_at DESC);",
    )?;
    Ok(())
}

const RUN_COLUMNS: &str = "id, trigger, model, started_at, finished_at, status, \
    sessions_seen, added, updated, superseded, input_tokens, output_tokens, error";

fn enum_err(column: usize, name: &str) -> Error {
    Error::InvalidColumnType(column, name.into(), Type::Text)
}

fn opt_ts(raw: Option<String>, column: usize) -> rusqlite::Result<Option<DateTime<Utc>>> {
    raw.map(|value| parse_ts(value, column)).transpose()
}

fn run_from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<ReflectionRunRecord> {
    let trigger =
        ReflectionTrigger::parse(&row.get::<_, String>(1)?).map_err(|_| enum_err(1, "trigger"))?;
    let status =
        ReflectionRunStatus::parse(&row.get::<_, String>(5)?).map_err(|_| enum_err(5, "status"))?;
    Ok(ReflectionRunRecord {
        id: row.get(0)?,
        trigger,
        model: row.get(2)?,
        started_at: parse_ts(row.get(3)?, 3)?,
        finished_at: opt_ts(row.get(4)?, 4)?,
        status,
        sessions_seen: row.get(6)?,
        added: row.get(7)?,
        updated: row.get(8)?,
        superseded: row.get(9)?,
        input_tokens: row.get(10)?,
        output_tokens: row.get(11)?,
        error: row.get(12)?,
    })
}

impl Database {
    /// Top-level non-automation sessions idle since before `idle_before` that have
    /// not yet been reflected (or have newer messages since their last reflection).
    pub fn sessions_pending_reflection(
        &self,
        idle_before: DateTime<Utc>,
        limit: u32,
    ) -> Result<Vec<PendingReflectionSession>, ServerError> {
        let conn = self.lock();
        let mut stmt = conn.prepare(
            "SELECT s.id, s.project_id,
                    MAX(CASE
                        WHEN ABS(m.created_at) >= 100000000000000 THEN m.created_at
                        WHEN ABS(m.created_at) >= 100000000000 THEN m.created_at * 1000
                        ELSE m.created_at * 1000000
                    END) AS max_msg_micros,
                    sr.last_message_at
             FROM sessions s
             JOIN messages m ON m.session_id = s.id
             LEFT JOIN session_reflections sr ON sr.session_id = s.id
             WHERE s.parent_session_id IS NULL
               AND s.automation_id IS NULL
               AND s.restricted_by_bot_id IS NULL
               AND s.project_id NOT IN (SELECT id FROM projects WHERE kind <> 'project')
             GROUP BY s.id
             HAVING max_msg_micros < ?1
             ORDER BY max_msg_micros DESC",
        )?;
        let mut out = Vec::new();
        let rows = stmt.query_map(params![idle_before.timestamp_micros()], |row| {
            let sid = SessionId(row.get(0)?);
            let project_id: String = row.get(1)?;
            let max_micros: i64 = row.get(2)?;
            let reflected_raw: Option<String> = row.get(3)?;
            Ok((sid, project_id, max_micros, reflected_raw))
        })?;
        for item in rows {
            let (session_id, project_id, max_micros, reflected_raw) = item?;
            let last_message_at = DateTime::from_timestamp_micros(max_micros).ok_or_else(|| {
                ServerError::Sqlite(Error::InvalidColumnType(
                    2,
                    "max_msg_micros".into(),
                    Type::Integer,
                ))
            })?;
            if let Some(raw) = reflected_raw {
                let reflected_at = parse_ts(raw, 3)?;
                if ts(reflected_at) >= ts(last_message_at) {
                    continue;
                }
            }
            out.push(PendingReflectionSession {
                session_id,
                project_id,
                last_message_at,
            });
            if limit > 0 && out.len() >= limit as usize {
                break;
            }
        }
        Ok(out)
    }

    /// Record that `session_id` has been reflected up to `last_message_at`.
    pub fn mark_session_reflected(
        &self,
        session_id: SessionId,
        last_message_at: DateTime<Utc>,
        run_id: Option<&str>,
    ) -> Result<(), ServerError> {
        self.lock().execute(
            "INSERT INTO session_reflections (session_id, last_message_at, reflected_at, run_id)
             VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT(session_id) DO UPDATE SET
                last_message_at = excluded.last_message_at,
                reflected_at = excluded.reflected_at,
                run_id = excluded.run_id",
            params![session_id.0, ts(last_message_at), ts(Utc::now()), run_id],
        )?;
        Ok(())
    }

    /// Insert a new reflection run in `running` state.
    pub fn start_reflection_run(
        &self,
        trigger: ReflectionTrigger,
        model: &str,
    ) -> Result<ReflectionRunRecord, ServerError> {
        let now = Utc::now();
        let record = ReflectionRunRecord {
            id: Uuid::new_v4().to_string(),
            trigger,
            model: model.to_string(),
            started_at: now,
            finished_at: None,
            status: ReflectionRunStatus::Running,
            sessions_seen: 0,
            added: 0,
            updated: 0,
            superseded: 0,
            input_tokens: None,
            output_tokens: None,
            error: None,
        };
        self.lock().execute(
            &format!("INSERT INTO reflection_runs ({RUN_COLUMNS}) VALUES (?1, ?2, ?3, ?4, NULL, ?5, 0, 0, 0, 0, NULL, NULL, NULL)"),
            params![
                record.id,
                record.trigger.as_str(),
                record.model,
                ts(record.started_at),
                record.status.as_str(),
            ],
        )?;
        Ok(record)
    }

    /// Finalize a reflection run with its terminal status, counters, token usage, and optional error.
    pub fn finish_reflection_run(
        &self,
        id: &str,
        status: ReflectionRunStatus,
        counters: ReflectionRunCounters,
        input_tokens: Option<i64>,
        output_tokens: Option<i64>,
        error: Option<&str>,
    ) -> Result<bool, ServerError> {
        let changed = self.lock().execute(
            "UPDATE reflection_runs
             SET finished_at = ?2, status = ?3, sessions_seen = ?4, added = ?5,
                 updated = ?6, superseded = ?7, input_tokens = ?8, output_tokens = ?9, error = ?10
             WHERE id = ?1",
            params![
                id,
                ts(Utc::now()),
                status.as_str(),
                counters.sessions_seen,
                counters.added,
                counters.updated,
                counters.superseded,
                input_tokens,
                output_tokens,
                error,
            ],
        )?;
        Ok(changed > 0)
    }

    /// List recent reflection runs, newest first.
    pub fn list_reflection_runs(&self, limit: u32) -> Result<Vec<ReflectionRunRecord>, ServerError> {
        let limit = if limit == 0 { 50 } else { limit };
        let conn = self.lock();
        let mut stmt = conn.prepare(&format!(
            "SELECT {RUN_COLUMNS} FROM reflection_runs ORDER BY started_at DESC, rowid DESC LIMIT ?1"
        ))?;
        let rows = stmt.query_map(params![i64::from(limit)], run_from_row)?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }

    /// Mark any `running` reflection runs as `failed` on server startup.
    pub fn fail_stale_running_runs(&self) -> Result<usize, ServerError> {
        let changed = self.lock().execute(
            "UPDATE reflection_runs
             SET status = 'failed', finished_at = ?1,
                 error = COALESCE(error, 'interrupted by server restart')
             WHERE status = 'running'",
            params![ts(Utc::now())],
        )?;
        Ok(changed)
    }
}
