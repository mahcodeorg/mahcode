//! HTTP handler and state-cloning implementation for `POST /api/sessions/{id}/fork`.
//!
//! Creates a forked copy of a regular session in the same project and workspace
//! with its transcript, tool calls, compaction checkpoints, watchdog setting,
//! and attachments copied, while keeping the fork detached from any external CLI
//! thread bindings.

use std::collections::HashMap;

use axum::Json;
use axum::extract::{Path as AxumPath, State};
use chrono::{SecondsFormat, Utc};
use mahcode_core::SessionId;
use rusqlite::{Connection, OptionalExtension, params};
use uuid::Uuid;

use crate::AppState;
use crate::bot_fork::copy_dir_recursive;
use crate::db::SessionRecord;
use crate::error::ServerError;
use crate::routes::parse_session_id;

struct SourceSessionRow {
    project_id: String,
    workspace_id: Option<String>,
    working_dir: Option<String>,
    parent_session_id: Option<Uuid>,
    agent: String,
    title: Option<String>,
    selected_model: Option<String>,
    model_selected_at: Option<i64>,
    permission_mode: Option<String>,
    migration_strategy: Option<String>,
    migration_summary_model: Option<String>,
}

struct MessageRow {
    id: String,
    role: String,
    content: String,
    thinking: Option<String>,
    token_usage: Option<String>,
    created_at: i64,
}

struct ToolCallRow {
    message_id: Option<String>,
    tool_name: String,
    arguments: String,
    result: Option<String>,
    is_error: i64,
    duration_ms: Option<i64>,
    created_at: i64,
}

struct CheckpointRow {
    bot_id: Option<String>,
    summary: String,
    tail_start: Option<String>,
    divider: Option<String>,
    compactor_model: String,
    context_tokens_before: Option<i64>,
    context_snapshot: Option<String>,
    created_at: i64,
}

fn fork_title(title: Option<&str>) -> String {
    let base = title
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("Untitled session");
    format!("{base} (fork)")
}

/// Clone a regular session's persisted state into a new session ID inside one
/// SQLite transaction.
fn clone_session_conn(
    conn: &Connection,
    src_id: &SessionId,
    dst_id: &SessionId,
) -> Result<(), ServerError> {
    let tx = conn.unchecked_transaction()?;
    let src = tx
        .query_row(
            "SELECT project_id, workspace_id, working_dir, parent_session_id, agent, title, \
             selected_model, model_selected_at, permission_mode, migration_strategy, \
             migration_summary_model \
             FROM sessions WHERE id = ?1",
            params![src_id.0],
            |row| {
                Ok(SourceSessionRow {
                    project_id: row.get(0)?,
                    workspace_id: row.get(1)?,
                    working_dir: row.get(2)?,
                    parent_session_id: row.get(3)?,
                    agent: row.get(4)?,
                    title: row.get(5)?,
                    selected_model: row.get(6)?,
                    model_selected_at: row.get(7)?,
                    permission_mode: row.get(8)?,
                    migration_strategy: row.get(9)?,
                    migration_summary_model: row.get(10)?,
                })
            },
        )
        .optional()?
        .ok_or_else(|| ServerError::NotFoundSession(src_id.to_string()))?;

    let now_utc = Utc::now();
    let now_micros = now_utc.timestamp_micros();
    let now_rfc3339 = now_utc.to_rfc3339_opts(SecondsFormat::Millis, true);
    let new_title = fork_title(src.title.as_deref());

    // Insert the forked session row. Leave inference_session_id, last_engine,
    // external_model, external_synced_at, last_outcome, status_changed_at,
    // automation_id, owner_session_id, and ttl_seconds as NULL. Never copy
    // session_engine_bindings.
    tx.execute(
        "INSERT INTO sessions \
         (id, project_id, workspace_id, working_dir, parent_session_id, agent, title, status, \
          selected_model, model_selected_at, permission_mode, migration_strategy, \
          migration_summary_model, created_at, updated_at, pinned_at, archived_at, hidden, \
          last_read_at, inference_session_id, last_engine, external_model, external_synced_at, \
          last_outcome, status_changed_at, automation_id, owner_session_id, ttl_seconds) \
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 'idle', ?8, ?9, ?10, ?11, ?12, ?13, ?13, \
                 NULL, NULL, 0, ?14, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL)",
        params![
            dst_id.0,
            src.project_id,
            src.workspace_id,
            src.working_dir,
            src.parent_session_id,
            src.agent,
            new_title,
            src.selected_model,
            src.model_selected_at,
            src.permission_mode,
            src.migration_strategy,
            src.migration_summary_model,
            now_micros,
            now_rfc3339,
        ],
    )?;

    // Copy session_watchdog row if present.
    let watchdog: Option<(i64, i64)> = tx
        .query_row(
            "SELECT enabled, updated_at FROM session_watchdog WHERE session_id = ?1",
            params![src_id.0],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()?;
    if let Some((enabled, updated_at)) = watchdog {
        tx.execute(
            "INSERT OR REPLACE INTO session_watchdog (session_id, enabled, updated_at) \
             VALUES (?1, ?2, ?3)",
            params![dst_id.0, enabled, updated_at],
        )?;
    }

    // Copy messages in chronological order with new UUIDs and rewritten attachment URLs.
    let src_attach_prefix = format!("/api/sessions/{src_id}/attachments/");
    let dst_attach_prefix = format!("/api/sessions/{dst_id}/attachments/");
    let mut msg_map: HashMap<String, String> = HashMap::new();
    let messages: Vec<MessageRow> = {
        let mut stmt = tx.prepare(
            "SELECT id, role, content, thinking, token_usage, created_at \
             FROM messages WHERE session_id = ?1 ORDER BY created_at ASC, rowid ASC",
        )?;
        let rows = stmt.query_map(params![src_id.0], |row| {
            Ok(MessageRow {
                id: row.get(0)?,
                role: row.get(1)?,
                content: row.get(2)?,
                thinking: row.get(3)?,
                token_usage: row.get(4)?,
                created_at: row.get(5)?,
            })
        })?;
        rows.collect::<rusqlite::Result<Vec<_>>>()?
    };
    for msg in messages {
        let new_id = Uuid::new_v4().to_string();
        let rewritten_content = msg.content.replace(&src_attach_prefix, &dst_attach_prefix);
        tx.execute(
            "INSERT INTO messages (id, session_id, role, content, thinking, token_usage, created_at) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                new_id,
                dst_id.0,
                msg.role,
                rewritten_content,
                msg.thinking,
                msg.token_usage,
                msg.created_at,
            ],
        )?;
        msg_map.insert(msg.id, new_id);
    }

    // Copy tool calls with new unique IDs and remapped message_id.
    let tool_calls: Vec<ToolCallRow> = {
        let mut stmt = tx.prepare(
            "SELECT message_id, tool_name, arguments, result, is_error, duration_ms, created_at \
             FROM tool_calls WHERE session_id = ?1 ORDER BY created_at ASC, rowid ASC",
        )?;
        let rows = stmt.query_map(params![src_id.0], |row| {
            Ok(ToolCallRow {
                message_id: row.get(0)?,
                tool_name: row.get(1)?,
                arguments: row.get(2)?,
                result: row.get(3)?,
                is_error: row.get(4)?,
                duration_ms: row.get(5)?,
                created_at: row.get(6)?,
            })
        })?;
        rows.collect::<rusqlite::Result<Vec<_>>>()?
    };
    for tc in tool_calls {
        let new_msg_id = tc.message_id.and_then(|id| msg_map.get(&id).cloned());
        tx.execute(
            "INSERT INTO tool_calls \
             (id, session_id, message_id, tool_name, arguments, result, is_error, duration_ms, created_at) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
            params![
                Uuid::new_v4().to_string(),
                dst_id.0,
                new_msg_id,
                tc.tool_name,
                tc.arguments,
                tc.result,
                tc.is_error,
                tc.duration_ms,
                tc.created_at,
            ],
        )?;
    }

    // Copy compaction checkpoints if any exist; latest gets pending_external_seed = 1.
    let checkpoints: Vec<CheckpointRow> = {
        let mut stmt = tx.prepare(
            "SELECT bot_id, summary, tail_start_message_id, divider_message_id, compactor_model, \
             context_tokens_before, context_snapshot, created_at \
             FROM bot_checkpoints WHERE session_id = ?1 ORDER BY created_at ASC, rowid ASC",
        )?;
        let rows = stmt.query_map(params![src_id.0], |row| {
            Ok(CheckpointRow {
                bot_id: row.get(0)?,
                summary: row.get(1)?,
                tail_start: row.get(2)?,
                divider: row.get(3)?,
                compactor_model: row.get(4)?,
                context_tokens_before: row.get(5)?,
                context_snapshot: row.get(6)?,
                created_at: row.get(7)?,
            })
        })?;
        rows.collect::<rusqlite::Result<Vec<_>>>()?
    };
    let cp_count = checkpoints.len();
    for (idx, cp) in checkpoints.into_iter().enumerate() {
        let pending_seed = i64::from(idx + 1 == cp_count);
        let new_tail = cp.tail_start.and_then(|id| msg_map.get(&id).cloned());
        let new_divider = cp.divider.and_then(|id| msg_map.get(&id).cloned());
        tx.execute(
            "INSERT INTO bot_checkpoints \
             (id, bot_id, session_id, summary, tail_start_message_id, divider_message_id, \
              compactor_model, context_tokens_before, pending_external_seed, created_at, context_snapshot) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
            params![
                Uuid::new_v4().to_string(),
                cp.bot_id,
                dst_id.0,
                cp.summary,
                new_tail,
                new_divider,
                cp.compactor_model,
                cp.context_tokens_before,
                pending_seed,
                cp.created_at,
                cp.context_snapshot,
            ],
        )?;
    }

    if let Some(ws_id) = src.workspace_id.as_deref() {
        tx.execute(
            "UPDATE workspaces SET last_activity_at = ?1 WHERE id = ?2",
            params![now_rfc3339, ws_id],
        )?;
    }

    tx.commit()?;
    Ok(())
}

/// `POST /api/sessions/{id}/fork` — create a forked copy of a non-bot session.
pub async fn fork_session(
    State(state): State<AppState>,
    AxumPath(id): AxumPath<String>,
) -> Result<Json<SessionRecord>, ServerError> {
    let src_id = parse_session_id(&id)?;
    if state.db.get_session(&src_id)?.is_none() {
        return Err(ServerError::NotFoundSession(id));
    }
    if state.db.get_bot_by_session_id(&src_id)?.is_some() {
        return Err(ServerError::BadRequest(
            "use POST /api/bots/{id}/fork to fork a bot".into(),
        ));
    }

    let dst_id = SessionId::new();
    {
        let conn = state.db.lock();
        clone_session_conn(&conn, &src_id, &dst_id)?;
    }
    state.db.carry_section(&src_id, &dst_id)?;

    let src_attachments = state.transcript_mgr.attachments_dir(&src_id);
    if src_attachments.is_dir() {
        let dst_attachments = state.transcript_mgr.attachments_dir(&dst_id);
        if let Err(err) = copy_dir_recursive(&src_attachments, &dst_attachments) {
            tracing::warn!(
                src = %src_attachments.display(),
                dst = %dst_attachments.display(),
                %err,
                "failed to copy attachments while forking session"
            );
        }
    }

    let _ = state
        .event_bus
        .publish(mahcode_core::SystemEvent::SessionCreated {
            session_id: dst_id,
        });

    let record = state
        .db
        .get_session(&dst_id)?
        .ok_or_else(|| ServerError::NotFoundSession(dst_id.to_string()))?;
    Ok(Json(record))
}
