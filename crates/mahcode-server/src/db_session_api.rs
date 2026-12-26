//! Session queries and API-specific persistence helpers.

use super::*;

impl Database {
    /// Insert a message, or replace the content, thinking and token usage of
    /// an existing row with the same id (streamed external-engine turns write
    /// the row early so their tool calls can reference it).
    pub fn upsert_message_body(&self, message: &Message) -> Result<(), ServerError> {
        let conn = self.lock();
        let token_usage: Option<String> = message
            .token_usage
            .as_ref()
            .map(serde_json::to_string)
            .transpose()?;
        conn.execute(
            "INSERT INTO messages (id, session_id, role, content, thinking, token_usage, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
             ON CONFLICT(id) DO UPDATE SET
                content = excluded.content,
                thinking = excluded.thinking,
                token_usage = COALESCE(excluded.token_usage, messages.token_usage)",
            params![
                message.id.0,
                message.session_id.0,
                role_to_string(message.role),
                message.content,
                message.thinking,
                token_usage,
                message.created_at.timestamp_micros(),
            ],
        )?;
        Ok(())
    }

    /// Ensure `message_id`'s `created_at` is strictly later than every other
    /// message in `session_id` (`max(now, max_other + 1µs)`).
    ///
    /// Leaves the timestamp untouched when it already sorts after all other
    /// messages. Used when a queued or deferred message was persisted before
    /// the preceding turn finished flushing its assistant reply.
    pub fn bump_message_after_latest(
        &self,
        session_id: &SessionId,
        message_id: &MessageId,
    ) -> Result<Option<DateTime<Utc>>, ServerError> {
        let conn = self.lock();
        let current: Option<i64> = conn
            .query_row(
                "SELECT created_at FROM messages WHERE session_id = ?1 AND id = ?2",
                params![session_id.0, message_id.0],
                |row| row.get(0),
            )
            .optional()?;
        let Some(current_ts) = current else {
            return Ok(None);
        };
        let max_other: Option<i64> = conn.query_row(
            "SELECT MAX(created_at) FROM messages WHERE session_id = ?1 AND id != ?2",
            params![session_id.0, message_id.0],
            |row| row.get(0),
        )?;
        let Some(max_ts) = max_other else {
            return timestamp_to_datetime(current_ts).map(Some).map_err(Into::into);
        };
        if current_ts > max_ts {
            return timestamp_to_datetime(current_ts).map(Some).map_err(Into::into);
        }
        let target = Utc::now().timestamp_micros().max(max_ts.saturating_add(1));
        conn.execute(
            "UPDATE messages SET created_at = ?1 WHERE session_id = ?2 AND id = ?3",
            params![target, session_id.0, message_id.0],
        )?;
        timestamp_to_datetime(target).map(Some).map_err(Into::into)
    }

    /// Replace the persisted `token_usage` of an existing message.
    pub fn update_message_token_usage(
        &self,
        id: &MessageId,
        usage: &TokenUsage,
    ) -> Result<(), ServerError> {
        let token_usage = serde_json::to_string(usage)?;
        let conn = self.lock();
        conn.execute(
            "UPDATE messages SET token_usage = ?1 WHERE id = ?2",
            params![token_usage, id.0],
        )?;
        Ok(())
    }

    /// Look up a session by its id.
    pub fn get_session(&self, id: &SessionId) -> Result<Option<SessionRecord>, ServerError> {
        let conn = self.lock();
        match conn.query_row(
            "SELECT id, project_id, parent_session_id, agent, title, status, selected_model, model_selected_at, last_outcome, inference_session_id, created_at, updated_at, status_changed_at, pinned_at, archived_at, ttl_seconds, automation_id, external_model, external_synced_at, working_dir, last_engine, migration_strategy, migration_summary_model, owner_session_id, permission_mode, workspace_id, last_read_at, hidden, quota_blocked_json
             FROM sessions WHERE id = ?1",
            params![id.0],
            session_from_row,
        ) {
            Ok(session) => Ok(Some(session)),
            Err(Error::QueryReturnedNoRows) => Ok(None),
            Err(err) => Err(err.into()),
        }
    }

    /// List sessions, oldest first. Sessions created in the same second keep
    /// their insertion order. When `project_id` is `Some`, only sessions
    /// belonging to that project are returned.
    pub fn list_sessions(
        &self,
        project_id: Option<&str>,
    ) -> Result<Vec<SessionRecord>, ServerError> {
        let conn = self.lock();
        let rows: Vec<SessionRecord> = match project_id {
            Some(pid) => {
                let mut stmt = conn.prepare(
                    "SELECT id, project_id, parent_session_id, agent, title, status, selected_model, model_selected_at, last_outcome, inference_session_id, created_at, updated_at, status_changed_at, pinned_at, archived_at, ttl_seconds, automation_id, external_model, external_synced_at, working_dir, last_engine, migration_strategy, migration_summary_model, owner_session_id, permission_mode, workspace_id, last_read_at, hidden, quota_blocked_json
                     FROM sessions WHERE project_id = ?1 ORDER BY created_at ASC, rowid ASC",
                )?;
                stmt.query_map(params![pid], session_from_row)?
                    .collect::<rusqlite::Result<Vec<_>>>()?
            }
            None => {
                let mut stmt = conn.prepare(
                    "SELECT id, project_id, parent_session_id, agent, title, status, selected_model, model_selected_at, last_outcome, inference_session_id, created_at, updated_at, status_changed_at, pinned_at, archived_at, ttl_seconds, automation_id, external_model, external_synced_at, working_dir, last_engine, migration_strategy, migration_summary_model, owner_session_id, permission_mode, workspace_id, last_read_at, hidden, quota_blocked_json
                     FROM sessions ORDER BY created_at ASC, rowid ASC",
                )?;
                stmt.query_map(params![], session_from_row)?
                    .collect::<rusqlite::Result<Vec<_>>>()?
            }
        };
        Ok(rows)
    }

    pub fn search_sessions(
        &self,
        search: Option<&str>,
        directory: Option<&str>,
        limit: usize,
        offset: usize,
    ) -> Result<Vec<SessionRecord>, ServerError> {
        self.search_sessions_ordered(search, directory, limit, offset, None, true)
    }

    pub fn search_sessions_ordered(
        &self,
        search: Option<&str>,
        directory: Option<&str>,
        limit: usize,
        offset: usize,
        order_by: Option<&str>,
        ascending: bool,
    ) -> Result<Vec<SessionRecord>, ServerError> {
        let conn = self.lock();
        let order_clause = match order_by {
            Some("updated_at") => {
                if ascending {
                    "ORDER BY s.updated_at ASC, s.rowid ASC"
                } else {
                    "ORDER BY s.updated_at DESC, s.rowid DESC"
                }
            }
            Some("title") => {
                if ascending {
                    "ORDER BY s.title ASC, s.rowid ASC"
                } else {
                    "ORDER BY s.title DESC, s.rowid DESC"
                }
            }
            _ => {
                if ascending {
                    "ORDER BY s.created_at ASC, s.rowid ASC"
                } else {
                    "ORDER BY s.created_at DESC, s.rowid DESC"
                }
            }
        };

        let sql = format!(
            "SELECT s.id, s.project_id, s.parent_session_id, s.agent, s.title, s.status,
                    s.selected_model, s.model_selected_at, s.last_outcome, s.inference_session_id,
                    s.created_at, s.updated_at, s.status_changed_at, s.pinned_at, s.archived_at, s.ttl_seconds, s.automation_id,
                    s.external_model, s.external_synced_at, s.working_dir, s.last_engine, s.migration_strategy, s.migration_summary_model, s.owner_session_id, s.permission_mode, s.workspace_id, s.last_read_at, s.hidden, s.quota_blocked_json
             FROM sessions s JOIN projects p ON p.id = s.project_id
             WHERE (?1 IS NULL OR instr(lower(s.id), ?1) > 0 OR instr(lower(coalesce(s.title, '')), ?1) > 0 OR instr(lower(p.path), ?1) > 0)
               AND (?2 IS NULL OR instr(lower(p.path), ?2) > 0)
             {order_clause} LIMIT ?3 OFFSET ?4"
        );
        let mut statement = conn.prepare(&sql)?;
        let rows = statement.query_map(
            params![search, directory, limit as i64, offset as i64],
            session_from_row,
        )?;
        rows.collect::<rusqlite::Result<Vec<_>>>()
            .map_err(Into::into)
    }

    pub(crate) fn list_session_tree(
        &self,
        root: &SessionId,
    ) -> Result<Vec<SessionRecord>, ServerError> {
        let conn = self.lock();
        let mut statement = conn.prepare(
            "WITH RECURSIVE tree(id, depth, path) AS (
                SELECT id, 0, ',' || id || ',' FROM sessions WHERE id = ?1
                UNION ALL
                SELECT child.id, parent.depth + 1, parent.path || child.id || ','
                FROM sessions child JOIN tree parent ON child.parent_session_id = parent.id
                WHERE instr(parent.path, ',' || child.id || ',') = 0
             )
             SELECT s.id, s.project_id, s.parent_session_id, s.agent, s.title, s.status,
                    s.selected_model, s.model_selected_at, s.last_outcome, s.inference_session_id,
                    s.created_at, s.updated_at, s.status_changed_at, s.pinned_at, s.archived_at, s.ttl_seconds, s.automation_id,
                    s.external_model, s.external_synced_at, s.working_dir, s.last_engine, s.migration_strategy, s.migration_summary_model, s.owner_session_id, s.permission_mode, s.workspace_id, s.last_read_at, s.hidden, s.quota_blocked_json
             FROM sessions s JOIN tree ON tree.id = s.id ORDER BY tree.depth, s.id",
        )?;
        let rows = statement.query_map(params![root.0], session_from_row)?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }

    pub fn session_activity_summary(
        &self,
        id: &SessionId,
    ) -> Result<SessionActivitySummary, ServerError> {
        let conn = self.lock();
        let (has_user_message, last_user_at, latest_result): (bool, Option<i64>, Option<String>) =
            conn.query_row(
                "SELECT
                    EXISTS(SELECT 1 FROM messages WHERE session_id = ?1 AND role = 'user'),
                    (SELECT created_at FROM messages WHERE session_id = ?1 AND role = 'user' ORDER BY created_at DESC, rowid DESC LIMIT 1),
                    (SELECT content FROM messages WHERE session_id = ?1 AND role = 'assistant'
                     AND trim(content) != ''
                     AND EXISTS(SELECT 1 FROM messages WHERE session_id = ?1 AND role = 'user')
                     AND rowid > COALESCE((SELECT rowid FROM messages WHERE session_id = ?1 AND role = 'user' ORDER BY created_at DESC, rowid DESC LIMIT 1), 0)
                     ORDER BY created_at DESC, rowid DESC LIMIT 1)",
                params![id.0],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )?;
        Ok(SessionActivitySummary {
            has_user_message,
            last_user_at: last_user_at.map(timestamp_to_datetime).transpose()?,
            latest_result,
        })
    }

    pub(crate) fn check_api_message_request(
        &self,
        session_id: &SessionId,
        message_id: MessageId,
        content: &str,
    ) -> Result<bool, ServerError> {
        let conn = self.lock();
        let request: Option<(Vec<u8>, String, String)> = conn
            .query_row(
                "SELECT session_id, 'user', content FROM api_message_requests WHERE message_id = ?1",
                params![message_id.0],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )
            .optional()?;
        let request = match request {
            Some(request) => Some(request),
            None => conn
                .query_row(
                    "SELECT session_id, role, content FROM messages WHERE id = ?1",
                    params![message_id.0],
                    |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
                )
                .optional()?,
        };
        let Some((owner, role, existing_content)) = request else {
            return Ok(false);
        };
        if owner.as_slice() == session_id.0.as_bytes()
            && role == "user"
            && existing_content == content
        {
            Ok(true)
        } else {
            Err(ServerError::IdempotencyConflict(message_id.to_string()))
        }
    }

    pub(crate) fn reserve_api_message_request(
        &self,
        session_id: &SessionId,
        message_id: MessageId,
        content: &str,
    ) -> Result<bool, ServerError> {
        let mut conn = self.lock();
        let tx = conn.transaction()?;
        let existing_message: Option<(Vec<u8>, String, String)> = tx
            .query_row(
                "SELECT session_id, role, content FROM messages WHERE id = ?1",
                params![message_id.0],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )
            .optional()?;
        if let Some((owner, role, existing_content)) = existing_message {
            if owner.as_slice() == session_id.0.as_bytes()
                && role == "user"
                && existing_content == content
            {
                tx.commit()?;
                return Ok(false);
            }
            return Err(ServerError::IdempotencyConflict(message_id.to_string()));
        }
        let changed = tx.execute(
            "INSERT OR IGNORE INTO api_message_requests(message_id, session_id, content, created_at)
             VALUES (?1, ?2, ?3, ?4)",
            params![message_id.0, session_id.0, content, Utc::now().timestamp_micros()],
        )?;
        if changed == 1 {
            tx.commit()?;
            return Ok(true);
        }
        let (owner, existing_content): (Vec<u8>, String) = tx.query_row(
            "SELECT session_id, content FROM api_message_requests WHERE message_id = ?1",
            params![message_id.0],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )?;
        if owner.as_slice() == session_id.0.as_bytes() && existing_content == content {
            tx.commit()?;
            Ok(false)
        } else {
            Err(ServerError::IdempotencyConflict(message_id.to_string()))
        }
    }

    /// Store an inherited/default model without marking it as a user selection.
    pub(crate) fn update_session_inherited_model(
        &self,
        id: &SessionId,
        model: &str,
    ) -> Result<(), ServerError> {
        let conn = self.lock();
        let changed = conn.execute(
            "UPDATE sessions SET selected_model = ?1, updated_at = ?2 WHERE id = ?3",
            params![model, Utc::now().timestamp_micros(), id.0],
        )?;
        if changed == 0 {
            return Err(ServerError::NotFoundSession(id.to_string()));
        }
        Ok(())
    }

    /// Set or clear the per-session working directory override (e.g. a git worktree).
    pub(crate) fn update_session_working_dir(
        &self,
        id: &SessionId,
        working_dir: Option<&str>,
    ) -> Result<(), ServerError> {
        let conn = self.lock();
        let changed = conn.execute(
            "UPDATE sessions SET working_dir = ?1, updated_at = ?2 WHERE id = ?3",
            params![working_dir, Utc::now().timestamp_micros(), id.0],
        )?;
        if changed == 0 {
            return Err(ServerError::NotFoundSession(id.to_string()));
        }
        Ok(())
    }

    /// Record the engine key (`antigravity`, `claude_code`, `codex`, `native`)
    /// that most recently ran a turn on this session.
    pub(crate) fn set_last_engine(
        &self,
        id: &SessionId,
        engine: &str,
    ) -> Result<(), ServerError> {
        let conn = self.lock();
        let changed = conn.execute(
            "UPDATE sessions SET last_engine = ?1 WHERE id = ?2",
            params![engine, id.0],
        )?;
        if changed == 0 {
            return Err(ServerError::NotFoundSession(id.to_string()));
        }
        Ok(())
    }

    /// Persist or clear the session's remembered cross-engine migration strategy.
    pub fn set_migration_strategy(
        &self,
        id: &SessionId,
        strategy: Option<mahcode_core::MigrationStrategy>,
    ) -> Result<(), ServerError> {
        let conn = self.lock();
        let value = strategy.map(mahcode_core::MigrationStrategy::as_str);
        let changed = conn.execute(
            "UPDATE sessions SET migration_strategy = ?1 WHERE id = ?2",
            params![value, id.0],
        )?;
        if changed == 0 {
            return Err(ServerError::NotFoundSession(id.to_string()));
        }
        Ok(())
    }

    /// Persist or clear the session's summarizing model override.
    pub fn set_migration_summary_model(
        &self,
        id: &SessionId,
        model: Option<&str>,
    ) -> Result<(), ServerError> {
        let conn = self.lock();
        let changed = conn.execute(
            "UPDATE sessions SET migration_summary_model = ?1 WHERE id = ?2",
            params![model, id.0],
        )?;
        if changed == 0 {
            return Err(ServerError::NotFoundSession(id.to_string()));
        }
        Ok(())
    }

    /// Attach or detach a session from an owning session for UI grouping.
    pub fn set_session_owner(
        &self,
        id: &SessionId,
        owner: Option<&SessionId>,
    ) -> Result<(), ServerError> {
        let conn = self.lock();
        let changed = conn.execute(
            "UPDATE sessions SET owner_session_id = ?1 WHERE id = ?2",
            params![owner.map(|o| o.0), id.0],
        )?;
        if changed == 0 {
            return Err(ServerError::NotFoundSession(id.to_string()));
        }
        Ok(())
    }

    /// Set whether a session is hidden from the main sidebar and workspace lists.
    pub fn set_session_hidden(
        &self,
        id: &SessionId,
        hidden: bool,
    ) -> Result<(), ServerError> {
        let conn = self.lock();
        let changed = conn.execute(
            "UPDATE sessions SET hidden = ?1 WHERE id = ?2",
            params![i64::from(hidden), id.0],
        )?;
        if changed == 0 {
            return Err(ServerError::NotFoundSession(id.to_string()));
        }
        Ok(())
    }

    /// Persist or clear the session's active `quota_blocked` metadata.
    pub fn set_session_quota_blocked(
        &self,
        id: &SessionId,
        info: Option<&crate::quota_block::QuotaBlockInfo>,
    ) -> Result<(), ServerError> {
        let json = info.map(serde_json::to_string).transpose()?;
        self.lock().execute(
            "UPDATE sessions SET quota_blocked_json = ?1 WHERE id = ?2",
            params![json, id.0],
        )?;
        Ok(())
    }

    /// List all sessions that currently have an active `quota_blocked` record.
    pub fn list_quota_blocked_sessions(
        &self,
    ) -> Result<Vec<(SessionId, crate::quota_block::QuotaBlockInfo)>, ServerError> {
        let conn = self.lock();
        let mut stmt = conn.prepare(
            "SELECT id, quota_blocked_json FROM sessions WHERE quota_blocked_json IS NOT NULL",
        )?;
        let rows = stmt.query_map([], |row| {
            Ok((row.get::<_, Uuid>(0)?, row.get::<_, String>(1)?))
        })?;
        let mut out = Vec::new();
        for row in rows {
            let (id, raw) = row?;
            if let Ok(info) = serde_json::from_str::<crate::quota_block::QuotaBlockInfo>(&raw) {
                out.push((SessionId(id), info));
            }
        }
        Ok(out)
    }

    /// Return the most recent unanswered interactive question for a session.
    pub fn pending_question_call(
        &self,
        session_id: &SessionId,
    ) -> Result<Option<ToolCallRecord>, ServerError> {
        let conn = self.lock();
        conn.query_row(
            "SELECT id, session_id, message_id, tool_name, arguments, result, is_error, duration_ms, created_at
             FROM tool_calls WHERE session_id = ?1 AND tool_name = 'question' AND result IS NULL
             ORDER BY created_at DESC, rowid DESC LIMIT 1",
            params![session_id.0],
            tool_call_from_row,
        )
        .optional()
        .map_err(Into::into)
    }

    /// Return `true` if the session has at least one persisted message.
    pub(crate) fn session_has_messages(&self, id: &SessionId) -> Result<bool, ServerError> {
        let conn = self.lock();
        let exists: i64 = conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM messages WHERE session_id = ?1)",
            params![id.0],
            |row| row.get(0),
        )?;
        Ok(exists != 0)
    }

    /// Return `true` if any session currently references `working_dir`.
    pub(crate) fn any_session_uses_working_dir(&self, working_dir: &str) -> Result<bool, ServerError> {
        let conn = self.lock();
        let exists: i64 = conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM sessions WHERE working_dir = ?1)",
            params![working_dir],
            |row| row.get(0),
        )?;
        Ok(exists != 0)
    }

    pub fn finish_session_run(
        &self,
        id: &SessionId,
        status: SessionStatus,
        outcome: &str,
    ) -> Result<(), ServerError> {
        self.finish_session_run_with_error(id, status, outcome, None)
    }

    pub fn finish_session_run_with_error(
        &self,
        id: &SessionId,
        status: SessionStatus,
        outcome: &str,
        error: Option<&str>,
    ) -> Result<(), ServerError> {
        let conn = self.lock();
        let changed = conn.execute(
            "UPDATE sessions SET status = ?1, last_outcome = ?2, last_error = ?3, updated_at = ?4, status_changed_at = ?4 WHERE id = ?5",
            params![
                status_to_string(status),
                outcome,
                error,
                Utc::now().timestamp_micros(),
                id.0
            ],
        )?;
        if changed == 0 {
            return Err(ServerError::NotFoundSession(id.to_string()));
        }
        Ok(())
    }

    /// Update a session's status without advancing `status_changed_at`, so
    /// background operations such as compaction or summarization do not mark
    /// the session unread.
    pub fn update_session_status_preserving_read(
        &self,
        id: &SessionId,
        status: SessionStatus,
    ) -> Result<(), ServerError> {
        let conn = self.lock();
        let changed = conn.execute(
            "UPDATE sessions SET status = ?1, updated_at = ?2,
                last_outcome = CASE WHEN ?1 = 'running' THEN NULL ELSE last_outcome END,
                last_error = CASE WHEN ?1 = 'running' THEN NULL ELSE last_error END
             WHERE id = ?3",
            params![
                status_to_string(status),
                Utc::now().timestamp_micros(),
                id.0
            ],
        )?;
        if changed == 0 {
            return Err(ServerError::NotFoundSession(id.to_string()));
        }
        Ok(())
    }

    /// Finish a background run (such as compaction or summarization) without
    /// advancing `status_changed_at`, preserving the session's read state.
    pub fn finish_session_run_preserving_read(
        &self,
        id: &SessionId,
        status: SessionStatus,
        outcome: &str,
    ) -> Result<(), ServerError> {
        let conn = self.lock();
        let changed = conn.execute(
            "UPDATE sessions SET status = ?1, last_outcome = ?2, last_error = NULL, updated_at = ?3 WHERE id = ?4",
            params![
                status_to_string(status),
                outcome,
                Utc::now().timestamp_micros(),
                id.0
            ],
        )?;
        if changed == 0 {
            return Err(ServerError::NotFoundSession(id.to_string()));
        }
        Ok(())
    }

    /// Failure message recorded for the session's most recent failed run, if any.
    pub fn get_session_last_error(&self, id: &SessionId) -> Result<Option<String>, ServerError> {
        let conn = self.lock();
        let error: Option<Option<String>> = conn
            .query_row(
                "SELECT last_error FROM sessions WHERE id = ?1",
                params![id.0],
                |row| row.get(0),
            )
            .optional()?;
        Ok(error.flatten())
    }

    /// Apply optional pin/archive toggles and return the resulting
    /// `(pinned_at, archived_at)`. `Some(true)` keeps an existing timestamp
    /// or stamps `now`; `Some(false)` clears it; `None` leaves it unchanged.
    pub fn update_session_flags(
        &self,
        id: &SessionId,
        pinned: Option<bool>,
        archived: Option<bool>,
    ) -> Result<SessionFlagTimestamps, ServerError> {
        let conn = self.lock();
        let changed = conn.execute(
            "UPDATE sessions SET
                pinned_at = CASE WHEN ?1 IS NULL THEN pinned_at
                                 WHEN ?1 THEN coalesce(pinned_at, ?3) ELSE NULL END,
                archived_at = CASE WHEN ?2 IS NULL THEN archived_at
                                   WHEN ?2 THEN coalesce(archived_at, ?3) ELSE NULL END
             WHERE id = ?4",
            params![pinned, archived, Utc::now().timestamp_micros(), id.0],
        )?;
        if changed == 0 {
            return Err(ServerError::NotFoundSession(id.to_string()));
        }
        let (pinned_at, archived_at): (Option<i64>, Option<i64>) = conn.query_row(
            "SELECT pinned_at, archived_at FROM sessions WHERE id = ?1",
            params![id.0],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )?;
        Ok(SessionFlagTimestamps {
            pinned_at: pinned_at.map(timestamp_to_datetime).transpose()?,
            archived_at: archived_at.map(timestamp_to_datetime).transpose()?,
        })
    }

    /// Delete a session row regardless of status; children, messages, and
    /// tool calls cascade. Callers must stop any active runner first.
    pub(crate) fn delete_session_unchecked(&self, id: &SessionId) -> Result<(), ServerError> {
        let changed = self
            .lock()
            .execute("DELETE FROM sessions WHERE id = ?1", params![id.0])?;
        if changed == 0 {
            return Err(ServerError::NotFoundSession(id.to_string()));
        }
        Ok(())
    }

    /// Atomically flush a session's prior conversation history and external
    /// engine bindings, rotate `inference_session_id`, and seed the handoff
    /// messages in place while preserving `id` and `selected_model`.
    pub(crate) fn replace_session_for_handoff(
        &self,
        id: &SessionId,
        new_inference_session_id: &str,
        user_seed: &Message,
        assistant_seed: &Message,
    ) -> Result<(), ServerError> {
        let mut conn = self.lock();
        let tx = conn.transaction()?;

        let existing_title: Option<String> = tx
            .query_row(
                "SELECT title FROM sessions WHERE id = ?1",
                params![id.0],
                |row| row.get(0),
            )
            .optional()?
            .ok_or_else(|| ServerError::NotFoundSession(id.to_string()))?;

        // `dispatch_external::existing_conversation` falls back to UUID titles
        // as legacy external conversation ids; clear those so the next turn
        // starts a fresh external session.
        let clear_uuid_title = existing_title
            .as_deref()
            .is_some_and(|t| uuid::Uuid::parse_str(t).is_ok());

        for table in [
            "messages",
            "tool_calls",
            "overseer_runs",
            "api_message_requests",
            "session_engine_bindings",
        ] {
            let sql = format!("DELETE FROM {table} WHERE session_id = ?1");
            tx.execute(&sql, params![id.0])?;
        }

        let now = Utc::now().timestamp_micros();
        if clear_uuid_title {
            tx.execute(
                "UPDATE sessions
                 SET inference_session_id = ?1,
                     external_model = NULL,
                     external_synced_at = NULL,
                     last_outcome = NULL,
                     last_error = NULL,
                     title = NULL,
                     updated_at = ?2
                 WHERE id = ?3",
                params![new_inference_session_id, now, id.0],
            )?;
        } else {
            tx.execute(
                "UPDATE sessions
                 SET inference_session_id = ?1,
                     external_model = NULL,
                     external_synced_at = NULL,
                     last_outcome = NULL,
                     last_error = NULL,
                     updated_at = ?2
                 WHERE id = ?3",
                params![new_inference_session_id, now, id.0],
            )?;
        }

        for message in [user_seed, assistant_seed] {
            let token_usage: Option<String> = message
                .token_usage
                .as_ref()
                .map(serde_json::to_string)
                .transpose()?;
            tx.execute(
                "INSERT INTO messages (id, session_id, role, content, thinking, token_usage, created_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                params![
                    message.id.0,
                    message.session_id.0,
                    role_to_string(message.role),
                    message.content,
                    message.thinking,
                    token_usage,
                    message.created_at.timestamp_micros(),
                ],
            )?;
        }

        tx.commit()?;
        Ok(())
    }
}

/// Pin/archive timestamps after a metadata update.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SessionFlagTimestamps {
    pub pinned_at: Option<DateTime<Utc>>,
    pub archived_at: Option<DateTime<Utc>>,
}
