//! Persistence layer for Project Bots and their split-tail compaction
//! checkpoints.

use chrono::Utc;
use mahcode_core::SessionId;
use rusqlite::{OptionalExtension, Row, params};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::db::Database;
use crate::error::ServerError;

/// Maximum number of persistent bots allowed per project.
pub const MAX_BOTS_PER_PROJECT: usize = 4;

/// Default token threshold that triggers automatic split-tail compaction.
pub const DEFAULT_AUTO_COMPACT_TOKENS: i64 = 300_000;

/// Default number of recent complete turns preserved verbatim during compaction.
pub const DEFAULT_KEEP_RECENT_TURNS: i64 = 3;

const BOT_COLUMNS: &str = "id, project_id, session_id, name, icon, color, instructions, \
    compactor_model, compactor_prompt, auto_compact_tokens, auto_compact_on_idle, \
    keep_recent_turns, created_at, updated_at, description, context_enabled, quota_resume_enabled";

const CHECKPOINT_COLUMNS: &str = "id, bot_id, session_id, summary, tail_start_message_id, \
    divider_message_id, compactor_model, context_tokens_before, pending_external_seed, \
    created_at";

/// Persisted metadata for a project-scoped manager bot backed by a normal session.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BotRecord {
    pub id: String,
    pub project_id: String,
    pub session_id: SessionId,
    pub name: String,
    pub description: String,
    pub icon: String,
    pub color: String,
    pub instructions: String,
    pub compactor_model: Option<String>,
    pub compactor_prompt: Option<String>,
    pub auto_compact_tokens: Option<i64>,
    pub auto_compact_on_idle: bool,
    pub keep_recent_turns: i64,
    /// Whether Bot Context is maintained and given to this bot.
    pub context_enabled: bool,
    /// Whether proactive 5h quota-reset follow-up reminders are enabled.
    pub quota_resume_enabled: bool,
    pub created_at: i64,
    pub updated_at: i64,
}

/// Non-destructive split-tail compaction checkpoint for a session (bot or regular).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BotCheckpointRecord {
    pub id: String,
    pub bot_id: Option<String>,
    pub session_id: SessionId,
    pub summary: String,
    pub tail_start_message_id: Option<String>,
    pub divider_message_id: Option<String>,
    pub compactor_model: String,
    pub context_tokens_before: Option<i64>,
    pub pending_external_seed: bool,
    pub created_at: i64,
}

/// Partial update applied to an existing [`BotRecord`].
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct BotPatch {
    pub name: Option<String>,
    pub description: Option<String>,
    pub icon: Option<String>,
    pub color: Option<String>,
    pub instructions: Option<String>,
    pub compactor_model: Option<Option<String>>,
    pub compactor_prompt: Option<Option<String>>,
    pub auto_compact_tokens: Option<Option<i64>>,
    pub auto_compact_on_idle: Option<bool>,
    pub keep_recent_turns: Option<i64>,
    pub context_enabled: Option<bool>,
    pub quota_resume_enabled: Option<bool>,
}

fn bot_from_row(row: &Row<'_>) -> rusqlite::Result<BotRecord> {
    let session_uuid: Uuid = row.get(2)?;
    let auto_compact_on_idle: i64 = row.get(10)?;
    Ok(BotRecord {
        id: row.get(0)?,
        project_id: row.get(1)?,
        session_id: SessionId(session_uuid),
        name: row.get(3)?,
        icon: row.get(4)?,
        color: row.get(5)?,
        instructions: row.get(6)?,
        compactor_model: row.get(7)?,
        compactor_prompt: row.get(8)?,
        auto_compact_tokens: row.get(9)?,
        auto_compact_on_idle: auto_compact_on_idle != 0,
        keep_recent_turns: row.get(11)?,
        created_at: row.get(12)?,
        updated_at: row.get(13)?,
        description: row.get(14)?,
        context_enabled: row.get::<_, i64>(15)? != 0,
        quota_resume_enabled: row.get::<_, i64>(16)? != 0,
    })
}

fn checkpoint_from_row(row: &Row<'_>) -> rusqlite::Result<BotCheckpointRecord> {
    let session_uuid: Uuid = row.get(2)?;
    let pending: i64 = row.get(8)?;
    Ok(BotCheckpointRecord {
        id: row.get(0)?,
        bot_id: row.get(1)?,
        session_id: SessionId(session_uuid),
        summary: row.get(3)?,
        tail_start_message_id: row.get(4)?,
        divider_message_id: row.get(5)?,
        compactor_model: row.get(6)?,
        context_tokens_before: row.get(7)?,
        pending_external_seed: pending != 0,
        created_at: row.get(9)?,
    })
}

impl Database {
    /// Insert a new bot record.
    pub fn insert_bot(&self, bot: &BotRecord) -> Result<(), ServerError> {
        let conn = self.lock();
        Self::insert_bot_conn(&conn, bot)
    }

    /// Atomically check the per-project bot cap and insert `bot` under the
    /// database lock. Returns `Ok(false)` when `project_id` already has at
    /// least `max_per_project` bots.
    pub fn insert_bot_checked(
        &self,
        bot: &BotRecord,
        max_per_project: usize,
    ) -> Result<bool, ServerError> {
        let conn = self.lock();
        let count: i64 = conn.query_row(
            "SELECT COUNT(*) FROM bots WHERE project_id = ?1",
            params![bot.project_id],
            |row| row.get(0),
        )?;
        if count.max(0) as usize >= max_per_project {
            return Ok(false);
        }
        Self::insert_bot_conn(&conn, bot)?;
        Ok(true)
    }

    fn insert_bot_conn(conn: &rusqlite::Connection, bot: &BotRecord) -> Result<(), ServerError> {
        conn.execute(
            &format!(
                "INSERT INTO bots ({BOT_COLUMNS}) \
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17)"
            ),
            params![
                bot.id,
                bot.project_id,
                bot.session_id.0,
                bot.name,
                bot.icon,
                bot.color,
                bot.instructions,
                bot.compactor_model,
                bot.compactor_prompt,
                bot.auto_compact_tokens,
                i64::from(bot.auto_compact_on_idle),
                bot.keep_recent_turns,
                bot.created_at,
                bot.updated_at,
                bot.description,
                i64::from(bot.context_enabled),
                i64::from(bot.quota_resume_enabled),
            ],
        )?;
        Ok(())
    }

    /// Fetch a bot by its bot id.
    pub fn get_bot(&self, id: &str) -> Result<Option<BotRecord>, ServerError> {
        let conn = self.lock();
        conn.query_row(
            &format!("SELECT {BOT_COLUMNS} FROM bots WHERE id = ?1"),
            params![id],
            bot_from_row,
        )
        .optional()
        .map_err(Into::into)
    }

    /// Fetch the bot record backing `session_id`, if any.
    pub fn get_bot_by_session_id(
        &self,
        session_id: &SessionId,
    ) -> Result<Option<BotRecord>, ServerError> {
        let conn = self.lock();
        conn.query_row(
            &format!("SELECT {BOT_COLUMNS} FROM bots WHERE session_id = ?1"),
            params![session_id.0],
            bot_from_row,
        )
        .optional()
        .map_err(Into::into)
    }

    /// List bots, optionally filtered to a single `project_id`, ordered by creation time.
    pub fn list_bots(&self, project_id: Option<&str>) -> Result<Vec<BotRecord>, ServerError> {
        let conn = self.lock();
        let (sql, filter) = match project_id {
            Some(pid) => (
                format!(
                    "SELECT {BOT_COLUMNS} FROM bots WHERE project_id = ?1 \
                     ORDER BY created_at ASC, id ASC"
                ),
                Some(pid),
            ),
            None => (
                format!("SELECT {BOT_COLUMNS} FROM bots ORDER BY created_at ASC, id ASC"),
                None,
            ),
        };
        let mut stmt = conn.prepare(&sql)?;
        let rows = match filter {
            Some(pid) => stmt.query_map(params![pid], bot_from_row)?,
            None => stmt.query_map([], bot_from_row)?,
        };
        rows.collect::<rusqlite::Result<Vec<_>>>()
            .map_err(Into::into)
    }

    /// Count how many bots belong to `project_id`.
    pub fn count_bots_for_project(&self, project_id: &str) -> Result<usize, ServerError> {
        let conn = self.lock();
        let count: i64 = conn.query_row(
            "SELECT COUNT(*) FROM bots WHERE project_id = ?1",
            params![project_id],
            |row| row.get(0),
        )?;
        Ok(count.max(0) as usize)
    }

    /// Apply `patch` to the bot with `id` and return the updated record.
    pub fn update_bot(&self, id: &str, patch: &BotPatch) -> Result<Option<BotRecord>, ServerError> {
        let conn = self.lock();
        let existing = conn
            .query_row(
                &format!("SELECT {BOT_COLUMNS} FROM bots WHERE id = ?1"),
                params![id],
                bot_from_row,
            )
            .optional()?;
        let Some(mut bot) = existing else {
            return Ok(None);
        };

        if let Some(name) = &patch.name {
            bot.name = name.clone();
        }
        if let Some(description) = &patch.description {
            bot.description = description.clone();
        }
        if let Some(icon) = &patch.icon {
            bot.icon = icon.clone();
        }
        if let Some(color) = &patch.color {
            bot.color = color.clone();
        }
        if let Some(instructions) = &patch.instructions {
            bot.instructions = instructions.clone();
        }
        if let Some(compactor_model) = &patch.compactor_model {
            bot.compactor_model = compactor_model.clone();
        }
        if let Some(compactor_prompt) = &patch.compactor_prompt {
            bot.compactor_prompt = compactor_prompt.clone();
        }
        if let Some(auto_compact_tokens) = &patch.auto_compact_tokens {
            bot.auto_compact_tokens = *auto_compact_tokens;
        }
        if let Some(auto_compact_on_idle) = patch.auto_compact_on_idle {
            bot.auto_compact_on_idle = auto_compact_on_idle;
        }
        if let Some(keep_recent_turns) = patch.keep_recent_turns {
            bot.keep_recent_turns = keep_recent_turns;
        }
        let was_enabled = bot.context_enabled;
        if let Some(context_enabled) = patch.context_enabled {
            bot.context_enabled = context_enabled;
        }
        if let Some(quota_resume_enabled) = patch.quota_resume_enabled {
            bot.quota_resume_enabled = quota_resume_enabled;
        }
        bot.updated_at = Utc::now().timestamp_millis();

        conn.execute(
            "UPDATE bots SET name = ?1, icon = ?2, color = ?3, instructions = ?4, \
             compactor_model = ?5, compactor_prompt = ?6, auto_compact_tokens = ?7, \
             auto_compact_on_idle = ?8, keep_recent_turns = ?9, updated_at = ?10, \
             description = ?11, context_enabled = ?13, quota_resume_enabled = ?14 WHERE id = ?12",
            params![
                bot.name,
                bot.icon,
                bot.color,
                bot.instructions,
                bot.compactor_model,
                bot.compactor_prompt,
                bot.auto_compact_tokens,
                i64::from(bot.auto_compact_on_idle),
                bot.keep_recent_turns,
                bot.updated_at,
                bot.description,
                bot.id,
                i64::from(bot.context_enabled),
                i64::from(bot.quota_resume_enabled),
            ],
        )?;
        if bot.context_enabled && !was_enabled {
            crate::db_bot_context::resume_context(
                &conn,
                &bot.id,
                bot.session_id.0.as_bytes(),
                2 * crate::bot_context_extract::CHUNK_CHARS,
            )?;
        }
        // Notes queued while the feature was on must not resurface later.
        if !bot.context_enabled {
            conn.execute(
                "DELETE FROM bot_context_notes WHERE bot_id = ?1 AND message_id IS NULL",
                params![bot.id],
            )?;
        }
        Ok(Some(bot))
    }

    /// Delete a bot record by id, returning `true` if a row was removed.
    pub fn delete_bot(&self, id: &str) -> Result<bool, ServerError> {
        let conn = self.lock();
        let changed = conn.execute("DELETE FROM bots WHERE id = ?1", params![id])?;
        Ok(changed > 0)
    }

    /// Insert a new split-tail compaction checkpoint for a bot session.
    pub fn insert_bot_checkpoint(&self, cp: &BotCheckpointRecord) -> Result<(), ServerError> {
        let conn = self.lock();
        conn.execute(
            &format!(
                "INSERT INTO bot_checkpoints ({CHECKPOINT_COLUMNS}) \
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)"
            ),
            params![
                cp.id,
                cp.bot_id,
                cp.session_id.0,
                cp.summary,
                cp.tail_start_message_id,
                cp.divider_message_id,
                cp.compactor_model,
                cp.context_tokens_before,
                i64::from(cp.pending_external_seed),
                cp.created_at,
            ],
        )?;
        Ok(())
    }

    /// Fetch the most recent compaction checkpoint for `session_id`.
    pub fn latest_bot_checkpoint(
        &self,
        session_id: &SessionId,
    ) -> Result<Option<BotCheckpointRecord>, ServerError> {
        let conn = self.lock();
        conn.query_row(
            &format!(
                "SELECT {CHECKPOINT_COLUMNS} FROM bot_checkpoints \
                 WHERE session_id = ?1 ORDER BY created_at DESC, rowid DESC LIMIT 1"
            ),
            params![session_id.0],
            checkpoint_from_row,
        )
        .optional()
        .map_err(Into::into)
    }

    /// Fetch the most recent compaction checkpoint for every session that has one.
    pub fn latest_bot_checkpoints_by_session(
        &self,
    ) -> Result<std::collections::HashMap<SessionId, BotCheckpointRecord>, ServerError> {
        let conn = self.lock();
        let mut stmt = conn.prepare(&format!(
            "SELECT {CHECKPOINT_COLUMNS} FROM bot_checkpoints \
             ORDER BY created_at ASC, rowid ASC"
        ))?;
        let rows = stmt.query_map([], checkpoint_from_row)?;
        let mut out = std::collections::HashMap::new();
        for row in rows {
            let cp = row?;
            out.insert(cp.session_id, cp);
        }
        Ok(out)
    }

    /// Mark a checkpoint's external CLI seed flag as consumed.
    pub fn clear_pending_external_seed(&self, checkpoint_id: &str) -> Result<(), ServerError> {
        let conn = self.lock();
        conn.execute(
            "UPDATE bot_checkpoints SET pending_external_seed = 0 WHERE id = ?1",
            params![checkpoint_id],
        )?;
        Ok(())
    }

    /// Count automations targeting `bot_id`.
    pub fn count_schedules_for_bot(&self, bot_id: &str) -> Result<usize, ServerError> {
        let conn = self.lock();
        let count: i64 = conn.query_row(
            "SELECT COUNT(*) FROM automations WHERE target_bot_id = ?1",
            params![bot_id],
            |row| row.get(0),
        )?;
        Ok(count.max(0) as usize)
    }

    /// Delete all automations targeting `bot_id`, returning how many rows were removed.
    pub fn delete_schedules_for_bot(&self, bot_id: &str) -> Result<usize, ServerError> {
        let conn = self.lock();
        let changed = conn.execute(
            "DELETE FROM automations WHERE target_bot_id = ?1",
            params![bot_id],
        )?;
        Ok(changed)
    }

    /// Count sessions owned by `bot_session_id`.
    pub fn count_managed_sessions_for_bot(
        &self,
        bot_session_id: &SessionId,
    ) -> Result<usize, ServerError> {
        let conn = self.lock();
        let count: i64 = conn.query_row(
            "SELECT COUNT(*) FROM sessions WHERE owner_session_id = ?1",
            params![bot_session_id.0],
            |row| row.get(0),
        )?;
        Ok(count.max(0) as usize)
    }

    /// Return the bot's own session, every session owned by it
    /// (`owner_session_id = bot_session_id`), and every recursive descendant
    /// reachable via `parent_session_id`.
    pub(crate) fn list_bot_session_scope(
        &self,
        bot_session_id: &SessionId,
    ) -> Result<Vec<crate::SessionRecord>, ServerError> {
        let conn = self.lock();
        let mut stmt = conn.prepare(
            "WITH RECURSIVE tree(id, depth, path) AS (
                SELECT id, 0, ',' || id || ',' FROM sessions
                WHERE id = ?1 OR owner_session_id = ?1
                UNION ALL
                SELECT child.id, parent.depth + 1, parent.path || child.id || ','
                FROM sessions child JOIN tree parent ON child.parent_session_id = parent.id
                WHERE instr(parent.path, ',' || child.id || ',') = 0
             )
             SELECT DISTINCT s.id, s.project_id, s.parent_session_id, s.agent, s.title, s.status,
                    s.selected_model, s.model_selected_at, s.last_outcome, s.inference_session_id,
                    s.created_at, s.updated_at, s.status_changed_at, s.pinned_at, s.archived_at,
                    s.ttl_seconds, s.automation_id, s.external_model, s.external_synced_at,
                    s.working_dir, s.last_engine, s.migration_strategy, s.migration_summary_model,
                    s.owner_session_id, s.permission_mode, s.workspace_id, s.last_read_at, s.hidden
             FROM sessions s JOIN tree ON tree.id = s.id",
        )?;
        let rows = stmt.query_map(params![bot_session_id.0], crate::db::session_from_row)?;
        rows.collect::<rusqlite::Result<Vec<_>>>()
            .map_err(Into::into)
    }
}
