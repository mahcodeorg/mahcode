//! Persistence for automations (scheduled sessions) and their run history.
//!
//! Timestamps are stored as fixed-width RFC 3339 UTC TEXT
//! (`YYYY-MM-DDTHH:MM:SS.mmmZ`) so string comparison orders them.

use super::*;

/// Runs kept per automation; older rows are pruned on insert.
pub const MAX_RUNS_PER_AUTOMATION: i64 = 100;

/// A persisted automation.
#[derive(Clone, Debug, PartialEq)]
pub struct AutomationRecord {
    pub id: String,
    pub name: String,
    pub project_id: String,
    pub prompt: String,
    pub schedule_json: String,
    pub enabled: bool,
    pub model: Option<String>,
    pub agent: Option<String>,
    pub session_ttl_seconds: Option<i64>,
    pub overlap: String,
    pub catch_up: String,
    pub target_bot_id: Option<String>,
    pub next_run_at: Option<DateTime<Utc>>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

/// One firing of an automation.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct AutomationRunRecord {
    pub id: String,
    pub automation_id: String,
    pub session_id: Option<String>,
    pub trigger: String,
    pub scheduled_for: DateTime<Utc>,
    pub started_at: DateTime<Utc>,
    pub finished_at: Option<DateTime<Utc>>,
    pub status: String,
    pub error: Option<String>,
}

/// Canonical TEXT form of a timestamp.
pub fn ts(value: DateTime<Utc>) -> String {
    value.to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
}

fn parse_ts(raw: String, column: usize) -> rusqlite::Result<DateTime<Utc>> {
    DateTime::parse_from_rfc3339(&raw)
        .map(|value| value.with_timezone(&Utc))
        .map_err(|_| Error::InvalidColumnType(column, "timestamp".into(), Type::Text))
}

fn opt_ts(raw: Option<String>, column: usize) -> rusqlite::Result<Option<DateTime<Utc>>> {
    raw.map(|value| parse_ts(value, column)).transpose()
}

pub(crate) fn migrate_automations(conn: &Connection) -> Result<(), ServerError> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS automations (
            id TEXT PRIMARY KEY,
            name TEXT NOT NULL,
            project_id TEXT NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
            prompt TEXT NOT NULL,
            schedule_json TEXT NOT NULL,
            enabled INTEGER NOT NULL DEFAULT 1,
            model TEXT,
            agent TEXT,
            session_ttl_seconds INTEGER,
            overlap TEXT NOT NULL DEFAULT 'skip',
            catch_up TEXT NOT NULL DEFAULT 'skip',
            next_run_at TEXT,
            created_at TEXT NOT NULL,
            updated_at TEXT NOT NULL
         );
         CREATE TABLE IF NOT EXISTS automation_runs (
            id TEXT PRIMARY KEY,
            automation_id TEXT NOT NULL REFERENCES automations(id) ON DELETE CASCADE,
            session_id TEXT,
            trigger TEXT NOT NULL,
            scheduled_for TEXT NOT NULL,
            started_at TEXT NOT NULL,
            finished_at TEXT,
            status TEXT NOT NULL,
            error TEXT
         );
         CREATE INDEX IF NOT EXISTS idx_automations_project ON automations(project_id);
         CREATE INDEX IF NOT EXISTS idx_automations_due ON automations(enabled, next_run_at);
         CREATE INDEX IF NOT EXISTS idx_automation_runs_automation ON automation_runs(automation_id, started_at DESC);
         CREATE INDEX IF NOT EXISTS idx_automation_runs_status ON automation_runs(status);",
    )?;
    // The prompt's message id in the run's session, and whether it got there.
    // Older rows have neither.
    for (column, kind) in [("prompt_message_id", "BLOB"), ("delivered", "INTEGER")] {
        let exists: bool = conn.query_row(
            "SELECT COUNT(*) > 0 FROM pragma_table_info('automation_runs') WHERE name = ?1",
            params![column],
            |row| row.get(0),
        )?;
        if !exists {
            conn.execute(&format!("ALTER TABLE automation_runs ADD COLUMN {column} {kind}"), [])?;
        }
    }
    Ok(())
}

const AUTOMATION_COLUMNS: &str = "id, name, project_id, prompt, schedule_json, enabled, model, agent, session_ttl_seconds, overlap, catch_up, next_run_at, created_at, updated_at, target_bot_id";
const RUN_COLUMNS: &str = "id, automation_id, session_id, trigger, scheduled_for, started_at, finished_at, status, error";

fn automation_from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<AutomationRecord> {
    Ok(AutomationRecord {
        id: row.get(0)?,
        name: row.get(1)?,
        project_id: row.get(2)?,
        prompt: row.get(3)?,
        schedule_json: row.get(4)?,
        enabled: row.get::<_, i64>(5)? != 0,
        model: row.get(6)?,
        agent: row.get(7)?,
        session_ttl_seconds: row.get(8)?,
        overlap: row.get(9)?,
        catch_up: row.get(10)?,
        next_run_at: opt_ts(row.get(11)?, 11)?,
        created_at: parse_ts(row.get(12)?, 12)?,
        updated_at: parse_ts(row.get(13)?, 13)?,
        target_bot_id: row.get(14)?,
    })
}

fn run_from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<AutomationRunRecord> {
    Ok(AutomationRunRecord {
        id: row.get(0)?,
        automation_id: row.get(1)?,
        session_id: row.get(2)?,
        trigger: row.get(3)?,
        scheduled_for: parse_ts(row.get(4)?, 4)?,
        started_at: parse_ts(row.get(5)?, 5)?,
        finished_at: opt_ts(row.get(6)?, 6)?,
        status: row.get(7)?,
        error: row.get(8)?,
    })
}

impl Database {
    /// Insert a new automation row.
    pub fn insert_automation(&self, a: &AutomationRecord) -> Result<(), ServerError> {
        self.lock().execute(
            &format!("INSERT INTO automations ({AUTOMATION_COLUMNS}) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15)"),
            params![
                a.id, a.name, a.project_id, a.prompt, a.schedule_json, a.enabled as i64, a.model,
                a.agent, a.session_ttl_seconds, a.overlap, a.catch_up, a.next_run_at.map(ts),
                ts(a.created_at), ts(a.updated_at), a.target_bot_id
            ],
        )?;
        Ok(())
    }

    /// Replace every mutable column of an existing automation. Returns
    /// `false` when the row no longer exists.
    pub fn update_automation(&self, a: &AutomationRecord) -> Result<bool, ServerError> {
        let changed = self.lock().execute(
            "UPDATE automations SET name = ?2, project_id = ?3, prompt = ?4, schedule_json = ?5,
                enabled = ?6, model = ?7, agent = ?8, session_ttl_seconds = ?9, overlap = ?10,
                catch_up = ?11, next_run_at = ?12, updated_at = ?13, target_bot_id = ?14 WHERE id = ?1",
            params![
                a.id, a.name, a.project_id, a.prompt, a.schedule_json, a.enabled as i64, a.model,
                a.agent, a.session_ttl_seconds, a.overlap, a.catch_up, a.next_run_at.map(ts),
                ts(a.updated_at), a.target_bot_id
            ],
        )?;
        Ok(changed > 0)
    }

    /// Scheduler bookkeeping: store the next run and enabled flag without
    /// touching `updated_at` (that tracks user edits).
    pub fn set_automation_next_run(
        &self,
        id: &str,
        next_run_at: Option<DateTime<Utc>>,
        enabled: bool,
    ) -> Result<(), ServerError> {
        self.lock().execute(
            "UPDATE automations SET next_run_at = ?2, enabled = ?3 WHERE id = ?1",
            params![id, next_run_at.map(ts), enabled as i64],
        )?;
        Ok(())
    }

    pub fn get_automation(&self, id: &str) -> Result<Option<AutomationRecord>, ServerError> {
        Ok(self
            .lock()
            .query_row(
                &format!("SELECT {AUTOMATION_COLUMNS} FROM automations WHERE id = ?1"),
                params![id],
                automation_from_row,
            )
            .optional()?)
    }

    /// Every automation (optionally of one project), oldest first.
    pub fn list_automations(
        &self,
        project_id: Option<&str>,
    ) -> Result<Vec<AutomationRecord>, ServerError> {
        let conn = self.lock();
        let mut statement = conn.prepare(&format!(
            "SELECT {AUTOMATION_COLUMNS} FROM automations
             WHERE (?1 IS NULL OR project_id = ?1) ORDER BY created_at ASC, rowid ASC"
        ))?;
        let rows = statement.query_map(params![project_id], automation_from_row)?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }

    /// Every automation targeting `bot_id`, oldest first.
    pub fn list_automations_for_bot(
        &self,
        bot_id: &str,
    ) -> Result<Vec<AutomationRecord>, ServerError> {
        let conn = self.lock();
        let mut statement = conn.prepare(&format!(
            "SELECT {AUTOMATION_COLUMNS} FROM automations
             WHERE target_bot_id = ?1 ORDER BY created_at ASC, rowid ASC"
        ))?;
        let rows = statement.query_map(params![bot_id], automation_from_row)?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }

    /// Delete an automation and (by cascade) its runs. Returns whether it existed.
    pub fn delete_automation(&self, id: &str) -> Result<bool, ServerError> {
        Ok(self.lock().execute("DELETE FROM automations WHERE id = ?1", params![id])? > 0)
    }

    /// Enabled automations whose `next_run_at` is at or before `now`.
    pub fn due_automations(&self, now: DateTime<Utc>) -> Result<Vec<AutomationRecord>, ServerError> {
        let conn = self.lock();
        let mut statement = conn.prepare(&format!(
            "SELECT {AUTOMATION_COLUMNS} FROM automations
             WHERE enabled = 1 AND next_run_at IS NOT NULL AND next_run_at <= ?1
             ORDER BY next_run_at ASC, rowid ASC"
        ))?;
        let rows = statement.query_map(params![ts(now)], automation_from_row)?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }

    /// The soonest pending run across enabled automations.
    pub fn soonest_automation_run(&self) -> Result<Option<DateTime<Utc>>, ServerError> {
        let raw: Option<String> = self.lock().query_row(
            "SELECT MIN(next_run_at) FROM automations WHERE enabled = 1 AND next_run_at IS NOT NULL",
            [],
            |row| row.get(0),
        )?;
        Ok(opt_ts(raw, 0)?)
    }

    /// Insert a run and prune the automation's history to the newest
    /// [`MAX_RUNS_PER_AUTOMATION`] rows.
    pub fn insert_automation_run(&self, run: &AutomationRunRecord) -> Result<(), ServerError> {
        let conn = self.lock();
        conn.execute(
            &format!("INSERT INTO automation_runs ({RUN_COLUMNS}) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)"),
            params![
                run.id, run.automation_id, run.session_id, run.trigger, ts(run.scheduled_for),
                ts(run.started_at), run.finished_at.map(ts), run.status, run.error
            ],
        )?;
        conn.execute(
            "DELETE FROM automation_runs WHERE automation_id = ?1 AND id NOT IN (
                SELECT id FROM automation_runs WHERE automation_id = ?1
                ORDER BY started_at DESC, rowid DESC LIMIT ?2)",
            params![run.automation_id, MAX_RUNS_PER_AUTOMATION],
        )?;
        Ok(())
    }

    pub fn set_automation_run_session(&self, run_id: &str, session_id: &str) -> Result<(), ServerError> {
        self.lock().execute(
            "UPDATE automation_runs SET session_id = ?2 WHERE id = ?1",
            params![run_id, session_id],
        )?;
        Ok(())
    }

    /// Remember which message carries a run's prompt.
    pub fn set_automation_run_message(&self, run_id: &str, message_id: MessageId) -> Result<(), ServerError> {
        self.lock().execute(
            "UPDATE automation_runs SET prompt_message_id = ?2 WHERE id = ?1",
            params![run_id, message_id.0],
        )?;
        Ok(())
    }

    pub fn automation_run_message(&self, run_id: &str) -> Result<Option<MessageId>, ServerError> {
        let id: Option<uuid::Uuid> = self
            .lock()
            .query_row(
                "SELECT prompt_message_id FROM automation_runs WHERE id = ?1",
                params![run_id],
                |row| row.get(0),
            )
            .optional()?
            .flatten();
        Ok(id.map(MessageId))
    }

    pub fn set_automation_run_delivered(&self, run_id: &str, delivered: bool) -> Result<(), ServerError> {
        self.lock().execute(
            "UPDATE automation_runs SET delivered = ?2 WHERE id = ?1",
            params![run_id, delivered as i64],
        )?;
        Ok(())
    }

    /// Delete a one-time automation that has run: its latest scheduled firing
    /// delivered the prompt for the current `at`, nothing is still running and
    /// the user has not edited it since. One statement, so a concurrent edit
    /// cannot slip in between check and delete. Rows without a `delivered`
    /// value count only when they succeeded. Returns whether it was deleted.
    pub fn delete_spent_once_automation(&self, id: &str) -> Result<bool, ServerError> {
        Ok(self.lock().execute(
            "DELETE FROM automations WHERE id = ?1
               AND json_extract(schedule_json, '$.type') = 'once'
               AND NOT EXISTS (SELECT 1 FROM automation_runs
                               WHERE automation_id = ?1 AND status = 'running')
               AND EXISTS (
                 SELECT 1 FROM (
                   SELECT status, delivered, started_at, scheduled_for FROM automation_runs
                   WHERE automation_id = ?1 AND trigger IN ('schedule', 'catch_up')
                   ORDER BY started_at DESC, rowid DESC LIMIT 1) AS run
                 WHERE (run.delivered = 1 OR (run.delivered IS NULL AND run.status = 'succeeded'))
                   AND automations.updated_at <= run.started_at
                   AND ABS(julianday(run.scheduled_for)
                       - julianday(json_extract(automations.schedule_json, '$.at'))) < 1.0 / 86400.0)",
            params![id],
        )? > 0)
    }

    /// Mark a still-running run finished. Returns `false` when the run is
    /// gone or was already finished.
    pub fn finish_automation_run(
        &self,
        run_id: &str,
        status: &str,
        error: Option<&str>,
        finished_at: DateTime<Utc>,
    ) -> Result<bool, ServerError> {
        Ok(self.lock().execute(
            "UPDATE automation_runs SET status = ?2, error = ?3, finished_at = ?4
             WHERE id = ?1 AND status = 'running'",
            params![run_id, status, error, ts(finished_at)],
        )? > 0)
    }

    pub fn get_automation_run(&self, run_id: &str) -> Result<Option<AutomationRunRecord>, ServerError> {
        Ok(self
            .lock()
            .query_row(
                &format!("SELECT {RUN_COLUMNS} FROM automation_runs WHERE id = ?1"),
                params![run_id],
                run_from_row,
            )
            .optional()?)
    }

    /// Newest runs of an automation first.
    pub fn list_automation_runs(
        &self,
        automation_id: &str,
        limit: usize,
    ) -> Result<Vec<AutomationRunRecord>, ServerError> {
        let conn = self.lock();
        let mut statement = conn.prepare(&format!(
            "SELECT {RUN_COLUMNS} FROM automation_runs WHERE automation_id = ?1
             ORDER BY started_at DESC, rowid DESC LIMIT ?2"
        ))?;
        let rows = statement.query_map(params![automation_id, limit as i64], run_from_row)?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }

    /// Every run still marked `running`, across all automations.
    pub fn running_automation_runs(&self) -> Result<Vec<AutomationRunRecord>, ServerError> {
        let conn = self.lock();
        let mut statement = conn.prepare(&format!(
            "SELECT {RUN_COLUMNS} FROM automation_runs WHERE status = 'running' ORDER BY started_at ASC"
        ))?;
        let rows = statement.query_map([], run_from_row)?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }

    /// Tag a session as produced by an automation.
    pub fn set_session_automation(&self, id: &SessionId, automation_id: &str) -> Result<(), ServerError> {
        let changed = self.lock().execute(
            "UPDATE sessions SET automation_id = ?1 WHERE id = ?2",
            params![automation_id, id.0],
        )?;
        if changed == 0 {
            return Err(ServerError::NotFoundSession(id.to_string()));
        }
        Ok(())
    }
}
