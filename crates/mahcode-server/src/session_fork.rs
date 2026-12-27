//! HTTP handler and state-cloning implementation for `POST /api/sessions/{id}/fork`.
//!
//! Creates a forked copy of a regular session in the same project and workspace
//! with its transcript, tool calls, compaction checkpoints, watchdog setting,
//! and attachments copied, while keeping the fork detached from any external CLI
//! thread bindings.

use axum::Json;
use axum::extract::{Path as AxumPath, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use chrono::{SecondsFormat, Utc};
use mahcode_core::SessionId;
use rusqlite::{Connection, OptionalExtension, params};

use crate::AppState;
use crate::db::SessionRecord;
use crate::error::ServerError;
use crate::fork_copy::{copy_files, copy_history};
use crate::routes::parse_session_id;
use crate::routes_bots::err_resp;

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
    let (title, workspace_id): (Option<String>, Option<String>) = tx
        .query_row(
            "SELECT title, workspace_id FROM sessions WHERE id = ?1",
            params![src_id.0],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()?
        .ok_or_else(|| ServerError::NotFoundSession(src_id.to_string()))?;

    let now_utc = Utc::now();
    let now_rfc3339 = now_utc.to_rfc3339_opts(SecondsFormat::Millis, true);

    // The columns left out stay NULL: engine linkage, the last run's outcome
    // and quota block, pin, archive, TTL, automation and owner. A restriction
    // by a bot stays with the copy.
    tx.execute(
        "INSERT INTO sessions \
         (id, project_id, workspace_id, working_dir, parent_session_id, agent, title, status, \
          selected_model, model_selected_at, permission_mode, migration_strategy, \
          migration_summary_model, restricted_by_bot_id, inference_session_id, created_at, \
          updated_at, last_read_at, hidden) \
         SELECT ?1, project_id, workspace_id, working_dir, parent_session_id, agent, ?2, 'idle', \
          selected_model, model_selected_at, permission_mode, migration_strategy, \
          migration_summary_model, restricted_by_bot_id, ?3, ?4, ?4, ?5, 0 \
         FROM sessions WHERE id = ?6",
        params![
            dst_id.0,
            fork_title(title.as_deref()),
            mahcode_core::inference_session_id(),
            now_utc.timestamp_micros(),
            now_rfc3339,
            src_id.0,
        ],
    )?;

    tx.execute(
        "INSERT INTO session_watchdog (session_id, enabled, updated_at) \
         SELECT ?1, enabled, updated_at FROM session_watchdog WHERE session_id = ?2",
        params![dst_id.0, src_id.0],
    )?;

    copy_history(&tx, src_id, dst_id, None)?;

    if let Some(ws_id) = workspace_id {
        tx.execute(
            "UPDATE workspaces SET last_activity_at = ?1 WHERE id = ?2",
            params![now_rfc3339, ws_id],
        )?;
    }

    tx.commit()?;
    Ok(())
}

/// Fill the new session `dst_id` from `src_id`: files, rows, utility section.
fn fill_fork(state: &AppState, src_id: &SessionId, dst_id: &SessionId) -> Result<(), ServerError> {
    copy_files(&state.transcript_mgr, src_id, dst_id)?;
    {
        let conn = state.db.lock();
        clone_session_conn(&conn, src_id, dst_id)?;
    }
    state.db.carry_section(src_id, dst_id)
}

/// `POST /api/sessions/{id}/fork` — create a forked copy of a non-bot session.
pub async fn fork_session(State(state): State<AppState>, AxumPath(id): AxumPath<String>) -> Response {
    match fork(&state, id) {
        Ok(record) => Json(record).into_response(),
        Err(err @ (ServerError::NotFoundSession(_) | ServerError::BadRequest(_))) => {
            err.into_response()
        }
        Err(err) => {
            tracing::error!(%err, "failed to fork a session");
            err_resp(
                StatusCode::INTERNAL_SERVER_ERROR,
                "fork_failed",
                "The chat could not be forked. Nothing was created. The server log has the details.",
            )
        }
    }
}

fn fork(state: &AppState, id: String) -> Result<SessionRecord, ServerError> {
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
    if let Err(err) = fill_fork(state, &src_id, &dst_id) {
        if let Err(cleanup) = state.transcript_mgr.delete_sessions(&[dst_id]) {
            tracing::warn!(%cleanup, "could not remove the files of a failed fork");
        }
        // Absent when the rows were never committed.
        let _ = state.db.delete_session(&dst_id);
        return Err(err);
    }

    let _ = state
        .event_bus
        .publish(mahcode_core::SystemEvent::SessionCreated {
            session_id: dst_id,
        });

    state
        .db
        .get_session(&dst_id)?
        .ok_or_else(|| ServerError::NotFoundSession(dst_id.to_string()))
}
