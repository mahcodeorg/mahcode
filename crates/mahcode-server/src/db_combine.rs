//! SQLite persistence for resumable multi-session combine jobs.
//!
//! Stores job metadata in `combine_jobs` and per-source-session summarization
//! checkpoints in `combine_job_items` so an interrupted or paused combine can
//! resume without re-summarizing completed sessions.

use chrono::Utc;
use mahcode_core::SessionId;
use rusqlite::{Connection, Error, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::{Database, ServerError};

/// Create `combine_jobs` and `combine_job_items` if they do not exist yet.
pub(crate) fn migrate_combine_jobs(conn: &Connection) -> Result<(), ServerError> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS combine_jobs (
            id TEXT PRIMARY KEY,
            project_id TEXT NOT NULL,
            workspace_id TEXT,
            title TEXT,
            status TEXT NOT NULL,
            model TEXT,
            delete_sources INTEGER NOT NULL DEFAULT 1,
            save_memory INTEGER NOT NULL DEFAULT 1,
            target_session_id TEXT,
            synthesized_text TEXT,
            error TEXT,
            created_at TEXT NOT NULL,
            updated_at TEXT NOT NULL
        );

        CREATE TABLE IF NOT EXISTS combine_job_items (
            job_id TEXT NOT NULL REFERENCES combine_jobs(id) ON DELETE CASCADE,
            session_id TEXT NOT NULL,
            position INTEGER NOT NULL,
            session_title TEXT NOT NULL,
            session_created_at TEXT NOT NULL,
            status TEXT NOT NULL,
            summary_text TEXT,
            attempts INTEGER NOT NULL DEFAULT 0,
            error TEXT,
            PRIMARY KEY (job_id, session_id)
        );

        CREATE INDEX IF NOT EXISTS idx_combine_jobs_status
            ON combine_jobs(status, created_at);
        CREATE INDEX IF NOT EXISTS idx_combine_job_items_order
            ON combine_job_items(job_id, position ASC);",
    )?;
    Ok(())
}

/// Lifecycle state of a combine job.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CombineJobStatus {
    Summarizing,
    Synthesizing,
    SavingMemory,
    Committing,
    CleaningUp,
    Done,
    Paused,
    Failed,
}

impl CombineJobStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Summarizing => "summarizing",
            Self::Synthesizing => "synthesizing",
            Self::SavingMemory => "saving_memory",
            Self::Committing => "committing",
            Self::CleaningUp => "cleaning_up",
            Self::Done => "done",
            Self::Paused => "paused",
            Self::Failed => "failed",
        }
    }

    pub fn parse(raw: &str) -> Result<Self, ServerError> {
        match raw {
            "summarizing" => Ok(Self::Summarizing),
            "synthesizing" => Ok(Self::Synthesizing),
            "saving_memory" => Ok(Self::SavingMemory),
            "committing" => Ok(Self::Committing),
            "cleaning_up" => Ok(Self::CleaningUp),
            "done" => Ok(Self::Done),
            "paused" => Ok(Self::Paused),
            "failed" => Ok(Self::Failed),
            other => Err(ServerError::BadRequest(format!(
                "invalid combine job status: {other}"
            ))),
        }
    }

    pub fn is_in_flight(self) -> bool {
        matches!(
            self,
            Self::Summarizing
                | Self::Synthesizing
                | Self::SavingMemory
                | Self::Committing
                | Self::CleaningUp
        )
    }

    pub fn is_resumable(self) -> bool {
        matches!(self, Self::Paused | Self::Failed)
    }
}

/// Lifecycle state of a single source session inside a combine job.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CombineItemStatus {
    Pending,
    Done,
    Failed,
}

impl CombineItemStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::Done => "done",
            Self::Failed => "failed",
        }
    }

    pub fn parse(raw: &str) -> Result<Self, ServerError> {
        match raw {
            "pending" => Ok(Self::Pending),
            "done" => Ok(Self::Done),
            "failed" => Ok(Self::Failed),
            other => Err(ServerError::BadRequest(format!(
                "invalid combine item status: {other}"
            ))),
        }
    }
}

/// Persisted row from `combine_jobs`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CombineJobRecord {
    pub id: String,
    pub project_id: String,
    pub workspace_id: Option<String>,
    pub title: Option<String>,
    pub status: CombineJobStatus,
    pub model: Option<String>,
    pub delete_sources: bool,
    pub save_memory: bool,
    pub target_session_id: Option<SessionId>,
    pub synthesized_text: Option<String>,
    pub error: Option<String>,
    pub created_at: String,
    pub updated_at: String,
}

/// Persisted row from `combine_job_items`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CombineJobItemRecord {
    pub job_id: String,
    pub session_id: SessionId,
    pub position: i64,
    pub session_title: String,
    pub session_created_at: String,
    pub status: CombineItemStatus,
    pub summary_text: Option<String>,
    pub attempts: i64,
    pub error: Option<String>,
}

/// A combine job paired with its chronologically ordered items.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CombineJobWithItems {
    pub job: CombineJobRecord,
    pub items: Vec<CombineJobItemRecord>,
}

impl CombineJobWithItems {
    pub fn completed_count(&self) -> usize {
        self.items
            .iter()
            .filter(|i| i.status == CombineItemStatus::Done)
            .count()
    }

    pub fn total_count(&self) -> usize {
        self.items.len()
    }

    pub fn session_ids(&self) -> Vec<SessionId> {
        self.items.iter().map(|i| i.session_id).collect()
    }
}

/// Parameters for creating a new combine job.
#[derive(Clone, Debug)]
pub struct NewCombineJob {
    pub id: String,
    pub project_id: String,
    pub workspace_id: Option<String>,
    pub title: Option<String>,
    pub model: Option<String>,
    pub delete_sources: bool,
    pub save_memory: bool,
}

/// Parameters for one source session item in a new combine job.
#[derive(Clone, Debug)]
pub struct NewCombineJobItem {
    pub session_id: SessionId,
    pub position: i64,
    pub session_title: String,
    pub session_created_at: String,
}

fn job_from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<CombineJobRecord> {
    let status_raw: String = row.get(4)?;
    let status = CombineJobStatus::parse(&status_raw).map_err(|_| {
        Error::InvalidColumnType(4, "status".to_string(), rusqlite::types::Type::Text)
    })?;
    let target_raw: Option<String> = row.get(8)?;
    let target_session_id = target_raw
        .as_deref()
        .map(|raw| {
            Uuid::parse_str(raw).map(SessionId).map_err(|_| {
                Error::InvalidColumnType(
                    8,
                    "target_session_id".to_string(),
                    rusqlite::types::Type::Text,
                )
            })
        })
        .transpose()?;
    Ok(CombineJobRecord {
        id: row.get(0)?,
        project_id: row.get(1)?,
        workspace_id: row.get(2)?,
        title: row.get(3)?,
        status,
        model: row.get(5)?,
        delete_sources: row.get::<_, i64>(6)? != 0,
        save_memory: row.get::<_, i64>(7)? != 0,
        target_session_id,
        synthesized_text: row.get(9)?,
        error: row.get(10)?,
        created_at: row.get(11)?,
        updated_at: row.get(12)?,
    })
}

fn item_from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<CombineJobItemRecord> {
    let session_raw: String = row.get(1)?;
    let session_id = Uuid::parse_str(&session_raw).map(SessionId).map_err(|_| {
        Error::InvalidColumnType(1, "session_id".to_string(), rusqlite::types::Type::Text)
    })?;
    let status_raw: String = row.get(5)?;
    let status = CombineItemStatus::parse(&status_raw).map_err(|_| {
        Error::InvalidColumnType(5, "status".to_string(), rusqlite::types::Type::Text)
    })?;
    Ok(CombineJobItemRecord {
        job_id: row.get(0)?,
        session_id,
        position: row.get(2)?,
        session_title: row.get(3)?,
        session_created_at: row.get(4)?,
        status,
        summary_text: row.get(6)?,
        attempts: row.get(7)?,
        error: row.get(8)?,
    })
}

fn load_items_for_job(
    conn: &Connection,
    job_id: &str,
) -> Result<Vec<CombineJobItemRecord>, ServerError> {
    let mut stmt = conn.prepare(
        "SELECT job_id, session_id, position, session_title, session_created_at, status,
                summary_text, attempts, error
         FROM combine_job_items
         WHERE job_id = ?1
         ORDER BY position ASC",
    )?;
    let rows = stmt.query_map(params![job_id], item_from_row)?;
    rows.collect::<rusqlite::Result<Vec<_>>>()
        .map_err(Into::into)
}

const JOB_COLUMNS: &str = "id, project_id, workspace_id, title, status, model, delete_sources, \
                           save_memory, target_session_id, synthesized_text, error, created_at, \
                           updated_at";

impl Database {
    /// Insert a new combine job and all of its ordered source session items atomically.
    pub fn create_combine_job(
        &self,
        job: &NewCombineJob,
        items: &[NewCombineJobItem],
    ) -> Result<CombineJobWithItems, ServerError> {
        let now = Utc::now().to_rfc3339();
        let mut conn = self.lock();
        let tx = conn.transaction()?;
        tx.execute(
            "INSERT INTO combine_jobs
                (id, project_id, workspace_id, title, status, model, delete_sources,
                 save_memory, target_session_id, synthesized_text, error, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, NULL, NULL, NULL, ?9, ?9)",
            params![
                job.id,
                job.project_id,
                job.workspace_id,
                job.title,
                CombineJobStatus::Summarizing.as_str(),
                job.model,
                if job.delete_sources { 1_i64 } else { 0_i64 },
                if job.save_memory { 1_i64 } else { 0_i64 },
                now,
            ],
        )?;
        for item in items {
            tx.execute(
                "INSERT INTO combine_job_items
                    (job_id, session_id, position, session_title, session_created_at, status,
                     summary_text, attempts, error)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, NULL, 0, NULL)",
                params![
                    job.id,
                    item.session_id.to_string(),
                    item.position,
                    item.session_title,
                    item.session_created_at,
                    CombineItemStatus::Pending.as_str(),
                ],
            )?;
        }
        tx.commit()?;
        let stored_job = conn.query_row(
            &format!("SELECT {JOB_COLUMNS} FROM combine_jobs WHERE id = ?1"),
            params![job.id],
            job_from_row,
        )?;
        let stored_items = load_items_for_job(&conn, &job.id)?;
        Ok(CombineJobWithItems {
            job: stored_job,
            items: stored_items,
        })
    }

    /// Whether `session_id` holds the briefing produced by an earlier combine.
    pub fn is_combine_target(&self, session_id: &SessionId) -> Result<bool, ServerError> {
        let conn = self.lock();
        let found = conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM combine_jobs WHERE target_session_id = ?1)",
            params![session_id.to_string()],
            |row| row.get::<_, bool>(0),
        )?;
        Ok(found)
    }

    /// Load a single combine job and its ordered items by id.
    pub fn get_combine_job(&self, job_id: &str) -> Result<Option<CombineJobWithItems>, ServerError> {
        let conn = self.lock();
        let job = conn
            .query_row(
                &format!("SELECT {JOB_COLUMNS} FROM combine_jobs WHERE id = ?1"),
                params![job_id],
                job_from_row,
            )
            .optional()?;
        match job {
            Some(job) => {
                let items = load_items_for_job(&conn, &job.id)?;
                Ok(Some(CombineJobWithItems { job, items }))
            }
            None => Ok(None),
        }
    }

    /// List all non-terminal combine jobs (`status != 'done'`) in creation order.
    pub fn list_active_combine_jobs(&self) -> Result<Vec<CombineJobWithItems>, ServerError> {
        let conn = self.lock();
        let mut stmt = conn.prepare(&format!(
            "SELECT {JOB_COLUMNS} FROM combine_jobs WHERE status != 'done' ORDER BY created_at ASC"
        ))?;
        let jobs = stmt
            .query_map([], job_from_row)?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let mut out = Vec::with_capacity(jobs.len());
        for job in jobs {
            let items = load_items_for_job(&conn, &job.id)?;
            out.push(CombineJobWithItems { job, items });
        }
        Ok(out)
    }

    /// Checkpoint one item's summarization progress.
    pub fn update_combine_item_checkpoint(
        &self,
        job_id: &str,
        session_id: &SessionId,
        status: CombineItemStatus,
        summary_text: Option<&str>,
        attempts: i64,
        error: Option<&str>,
    ) -> Result<(), ServerError> {
        let now = Utc::now().to_rfc3339();
        let conn = self.lock();
        conn.execute(
            "UPDATE combine_job_items
             SET status = ?1, summary_text = ?2, attempts = ?3, error = ?4
             WHERE job_id = ?5 AND session_id = ?6",
            params![
                status.as_str(),
                summary_text,
                attempts,
                error,
                job_id,
                session_id.to_string(),
            ],
        )?;
        conn.execute(
            "UPDATE combine_jobs SET updated_at = ?1 WHERE id = ?2",
            params![now, job_id],
        )?;
        Ok(())
    }

    /// Update a job's pipeline stage/status and optional error message.
    pub fn update_combine_job_status(
        &self,
        job_id: &str,
        status: CombineJobStatus,
        error: Option<&str>,
    ) -> Result<(), ServerError> {
        let now = Utc::now().to_rfc3339();
        let conn = self.lock();
        conn.execute(
            "UPDATE combine_jobs SET status = ?1, error = ?2, updated_at = ?3 WHERE id = ?4",
            params![status.as_str(), error, now, job_id],
        )?;
        Ok(())
    }

    /// Persist the resolved utility model on a combine job.
    pub fn set_combine_job_model(&self, job_id: &str, model: &str) -> Result<(), ServerError> {
        let now = Utc::now().to_rfc3339();
        let conn = self.lock();
        conn.execute(
            "UPDATE combine_jobs SET model = ?1, updated_at = ?2 WHERE id = ?3",
            params![model, now, job_id],
        )?;
        Ok(())
    }

    /// Persist the synthesized Collective Knowledge text after stage 2.
    pub fn set_combine_job_synthesized_text(
        &self,
        job_id: &str,
        synthesized_text: &str,
    ) -> Result<(), ServerError> {
        let now = Utc::now().to_rfc3339();
        let conn = self.lock();
        conn.execute(
            "UPDATE combine_jobs SET synthesized_text = ?1, error = NULL, updated_at = ?2 WHERE id = ?3",
            params![synthesized_text, now, job_id],
        )?;
        Ok(())
    }

    /// Persist the committed target session id immediately after creation.
    pub fn set_combine_job_target_session(
        &self,
        job_id: &str,
        target_session_id: &SessionId,
    ) -> Result<(), ServerError> {
        let now = Utc::now().to_rfc3339();
        let conn = self.lock();
        conn.execute(
            "UPDATE combine_jobs SET target_session_id = ?1, error = NULL, updated_at = ?2 WHERE id = ?3",
            params![target_session_id.to_string(), now, job_id],
        )?;
        Ok(())
    }

    /// Mark a job `done` and prune heavy intermediate payloads (`combine_job_items`
    /// and `synthesized_text`) so the database stays lean.
    pub fn complete_and_prune_combine_job(&self, job_id: &str) -> Result<(), ServerError> {
        let now = Utc::now().to_rfc3339();
        let mut conn = self.lock();
        let tx = conn.transaction()?;
        tx.execute(
            "UPDATE combine_jobs
             SET status = ?1, synthesized_text = NULL, error = NULL, updated_at = ?2
             WHERE id = ?3",
            params![CombineJobStatus::Done.as_str(), now, job_id],
        )?;
        tx.execute(
            "DELETE FROM combine_job_items WHERE job_id = ?1",
            params![job_id],
        )?;
        tx.commit()?;
        Ok(())
    }

    /// Delete a combine job and cascade-delete its items. Returns `true` if a row was removed.
    pub fn delete_combine_job(&self, job_id: &str) -> Result<bool, ServerError> {
        let conn = self.lock();
        let deleted = conn.execute("DELETE FROM combine_jobs WHERE id = ?1", params![job_id])?;
        Ok(deleted > 0)
    }
}

#[cfg(test)]
#[path = "db_combine_tests.rs"]
mod db_combine_tests;
