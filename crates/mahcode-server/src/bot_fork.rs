//! HTTP handler and state-cloning implementation for `POST /api/bots/{id}/fork`.
//!
//! Forks either a project bot (same project) or a personal bot (fresh personal
//! folder/project) and copies the full session transcript, tool calls,
//! compaction checkpoints, Bot Context state, attachments, and auxiliary bot
//! settings while keeping the fork decoupled from external CLI bindings,
//! schedules, mailboxes, and managed worker sessions.

use std::collections::HashMap;
use std::path::PathBuf;

use axum::Json;
use axum::extract::{Path as AxumPath, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use chrono::Utc;
use mahcode_core::SystemEvent;
use rusqlite::{Connection, OptionalExtension, params};
use serde_json::Value;
use uuid::Uuid;

use crate::AppState;
use crate::db::ProjectRecord;
use crate::db_bots::BotRecord;
use crate::error::ServerError;
use crate::fork_copy::{CopiedIds, copy_files, copy_history};
use crate::personal::routes::CreatePersonalBotRequest;
use crate::personal::{BotKind, BotPermissions};
use crate::routes_bots::{
    CreateBotRequest, build_bot_view, create_bot_in, err_resp, validate_badge_field,
    validate_description, validate_instructions, validate_name,
};

/// Request body for `POST /api/bots/{id}/fork`.
///
/// Accepts the same fields as [`CreatePersonalBotRequest`]; omitted optional
/// fields fall back to the source bot's persisted values.
pub type ForkBotRequest = CreatePersonalBotRequest;

/// Point the ids inside a serialized `ContextItem` at the fork's rows.
fn remap_item_json(
    raw: Option<String>,
    item_map: &HashMap<String, String>,
    ids: &CopiedIds,
) -> Option<String> {
    let text = raw?;
    let Ok(mut val) = serde_json::from_str::<Value>(&text) else {
        return Some(text);
    };
    let Some(obj) = val.as_object_mut() else {
        return Some(text);
    };
    if let Some(new_id) = obj.get("id").and_then(Value::as_str).and_then(|id| item_map.get(id)) {
        obj.insert("id".to_string(), Value::String(new_id.clone()));
    }
    if let Some(old) = obj.get("source_message_id").and_then(Value::as_str)
        && let Some(new_id) = ids.message(Some(old.to_string()))
    {
        obj.insert("source_message_id".to_string(), Value::String(new_id));
    }
    serde_json::to_string(&val).ok()
}

struct SessionMetaRow {
    permission_mode: Option<String>,
    migration_strategy: Option<String>,
    migration_summary_model: Option<String>,
    last_read_at: Option<String>,
}

struct ContextItemRow {
    id: String,
    section: String,
    text: String,
    status: String,
    pinned: i64,
    edited_by: String,
    source_msg_id: Option<String>,
    source_quote: Option<String>,
    created_at: i64,
    updated_at: i64,
    confirmed_at: Option<i64>,
}

struct ContextChangeRow {
    item_id: String,
    action: String,
    actor: String,
    trigger_kind: String,
    before_json: Option<String>,
    after_json: Option<String>,
    quote: Option<String>,
    created_at: i64,
    undone: i64,
}

struct ContextStateRow {
    bookmark_msg_id: Option<String>,
    bookmark_at: Option<i64>,
    version: i64,
    updated_at: Option<i64>,
    built: i64,
    limit_cycle: Option<String>,
}

/// Copy session metadata, transcript rows, tool calls, compaction checkpoints,
/// Bot Context tables, and auxiliary bot settings inside one SQLite transaction.
fn clone_bot_state_conn(
    conn: &Connection,
    src_bot: &BotRecord,
    dst_bot: &BotRecord,
    selected_model: Option<&str>,
) -> Result<(), ServerError> {
    let tx = conn.unchecked_transaction()?;
    let src_sid = src_bot.session_id.0;
    let dst_sid = dst_bot.session_id.0;

    // 1. Session metadata. The fork keeps its own fresh inference identity and
    // no engine linkage: never copy session_engine_bindings.
    let src_meta: Option<SessionMetaRow> = tx
        .query_row(
            "SELECT permission_mode, migration_strategy, migration_summary_model, last_read_at \
             FROM sessions WHERE id = ?1",
            params![src_sid],
            |row| {
                Ok(SessionMetaRow {
                    permission_mode: row.get(0)?,
                    migration_strategy: row.get(1)?,
                    migration_summary_model: row.get(2)?,
                    last_read_at: row.get(3)?,
                })
            },
        )
        .optional()?;
    if let Some(meta) = src_meta {
        tx.execute(
            "UPDATE sessions SET permission_mode = ?1, migration_strategy = ?2, \
             migration_summary_model = ?3, last_read_at = ?4, selected_model = ?5, \
             last_engine = NULL WHERE id = ?6",
            params![
                meta.permission_mode,
                meta.migration_strategy,
                meta.migration_summary_model,
                meta.last_read_at,
                selected_model,
                dst_sid,
            ],
        )?;
    }

    // Copy session_watchdog row if present.
    let watchdog: Option<(i64, i64)> = tx
        .query_row(
            "SELECT enabled, updated_at FROM session_watchdog WHERE session_id = ?1",
            params![src_sid],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()?;
    if let Some((enabled, updated_at)) = watchdog {
        tx.execute(
            "INSERT OR REPLACE INTO session_watchdog (session_id, enabled, updated_at) \
             VALUES (?1, ?2, ?3)",
            params![dst_sid, enabled, updated_at],
        )?;
    }

    // 2. Messages, tool calls and compaction checkpoints.
    let ids = copy_history(&tx, &src_bot.session_id, &dst_bot.session_id, Some(&dst_bot.id))?;

    // 3. Bot Context items, changes, state, and notes.
    let mut item_map: HashMap<String, String> = HashMap::new();
    let items: Vec<ContextItemRow> = {
        let mut stmt = tx.prepare(
            "SELECT id, section, text, status, pinned, edited_by, source_message_id, \
             source_quote, created_at, updated_at, confirmed_at \
             FROM bot_context_items WHERE bot_id = ?1 ORDER BY created_at ASC, rowid ASC",
        )?;
        let rows = stmt.query_map(params![src_bot.id], |row| {
            Ok(ContextItemRow {
                id: row.get(0)?,
                section: row.get(1)?,
                text: row.get(2)?,
                status: row.get(3)?,
                pinned: row.get(4)?,
                edited_by: row.get(5)?,
                source_msg_id: row.get(6)?,
                source_quote: row.get(7)?,
                created_at: row.get(8)?,
                updated_at: row.get(9)?,
                confirmed_at: row.get(10)?,
            })
        })?;
        rows.collect::<rusqlite::Result<Vec<_>>>()?
    };
    for item in items {
        let new_id = Uuid::new_v4().to_string();
        let new_source_msg = ids.message(item.source_msg_id);
        tx.execute(
            "INSERT INTO bot_context_items \
             (id, bot_id, section, text, status, pinned, edited_by, source_message_id, \
              source_quote, created_at, updated_at, confirmed_at) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
            params![
                new_id,
                dst_bot.id,
                item.section,
                item.text,
                item.status,
                item.pinned,
                item.edited_by,
                new_source_msg,
                item.source_quote,
                item.created_at,
                item.updated_at,
                item.confirmed_at,
            ],
        )?;
        item_map.insert(item.id, new_id);
    }

    let changes: Vec<ContextChangeRow> = {
        let mut stmt = tx.prepare(
            "SELECT item_id, action, actor, trigger_kind, before_json, after_json, quote, \
             created_at, undone FROM bot_context_changes WHERE bot_id = ?1 \
             ORDER BY created_at ASC, rowid ASC",
        )?;
        let rows = stmt.query_map(params![src_bot.id], |row| {
            Ok(ContextChangeRow {
                item_id: row.get(0)?,
                action: row.get(1)?,
                actor: row.get(2)?,
                trigger_kind: row.get(3)?,
                before_json: row.get(4)?,
                after_json: row.get(5)?,
                quote: row.get(6)?,
                created_at: row.get(7)?,
                undone: row.get(8)?,
            })
        })?;
        rows.collect::<rusqlite::Result<Vec<_>>>()?
    };
    // A deleted item lives on in the log only and can be brought back by undo:
    // it needs a new id too, or the fork's undo would write the source's row.
    for chg in &changes {
        item_map
            .entry(chg.item_id.clone())
            .or_insert_with(|| Uuid::new_v4().to_string());
    }
    for chg in changes {
        let new_item_id = item_map.get(&chg.item_id).cloned().unwrap_or(chg.item_id);
        let new_before = remap_item_json(chg.before_json, &item_map, &ids);
        let new_after = remap_item_json(chg.after_json, &item_map, &ids);
        tx.execute(
            "INSERT INTO bot_context_changes \
             (id, bot_id, item_id, action, actor, trigger_kind, before_json, after_json, quote, created_at, undone) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
            params![
                Uuid::new_v4().to_string(),
                dst_bot.id,
                new_item_id,
                chg.action,
                chg.actor,
                chg.trigger_kind,
                new_before,
                new_after,
                chg.quote,
                chg.created_at,
                chg.undone,
            ],
        )?;
    }

    let ctx_state: Option<ContextStateRow> = tx
        .query_row(
            "SELECT bookmark_message_id, bookmark_at, version, updated_at, built, limit_cycle \
             FROM bot_context_state WHERE bot_id = ?1",
            params![src_bot.id],
            |row| {
                Ok(ContextStateRow {
                    bookmark_msg_id: row.get(0)?,
                    bookmark_at: row.get(1)?,
                    version: row.get(2)?,
                    updated_at: row.get(3)?,
                    built: row.get(4)?,
                    limit_cycle: row.get(5)?,
                })
            },
        )
        .optional()?;
    if let Some(st) = ctx_state {
        let new_bookmark = ids.message(st.bookmark_msg_id);
        tx.execute(
            "INSERT INTO bot_context_state \
             (bot_id, bookmark_message_id, bookmark_at, version, updated_at, \
              last_attempt_at, last_error, built, failed_at, limit_cycle) \
             VALUES (?1, ?2, ?3, ?4, ?5, NULL, NULL, ?6, NULL, ?7)",
            params![
                dst_bot.id,
                new_bookmark,
                st.bookmark_at,
                st.version,
                st.updated_at,
                st.built,
                ids.checkpoint(st.limit_cycle),
            ],
        )?;
    }

    let notes: Vec<(String, Option<String>, i64)> = {
        let mut stmt = tx.prepare(
            "SELECT line, message_id, created_at FROM bot_context_notes \
             WHERE bot_id = ?1 ORDER BY seq ASC",
        )?;
        let rows = stmt.query_map(params![src_bot.id], |row| {
            Ok((row.get(0)?, row.get(1)?, row.get(2)?))
        })?;
        rows.collect::<rusqlite::Result<Vec<_>>>()?
    };
    for (line, old_msg_id, created_at) in notes {
        let new_msg_id = ids.message(old_msg_id);
        tx.execute(
            "INSERT INTO bot_context_notes (bot_id, line, message_id, created_at) \
             VALUES (?1, ?2, ?3, ?4)",
            params![dst_bot.id, line, new_msg_id, created_at],
        )?;
    }

    // 4. Auxiliary bot settings.
    if src_bot.kind == BotKind::Project {
        let telegram: Option<(i64, i64, String)> = tx
            .query_row(
                "SELECT enabled, important, emoji FROM bot_telegram WHERE bot_id = ?1",
                params![src_bot.id],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )
            .optional()?;
        if let Some((enabled, important, emoji)) = telegram {
            tx.execute(
                "INSERT OR REPLACE INTO bot_telegram (bot_id, enabled, important, emoji) \
                 VALUES (?1, ?2, ?3, ?4)",
                params![dst_bot.id, enabled, important, emoji],
            )?;
        }
    } else {
        let is_private: Option<bool> = tx
            .query_row(
                "SELECT private FROM bot_privacy WHERE bot_id = ?1",
                params![src_bot.id],
                |row| row.get(0),
            )
            .optional()?;
        if let Some(private) = is_private {
            tx.execute(
                "INSERT OR REPLACE INTO bot_privacy (bot_id, private, project_id, session_id, name) \
                 VALUES (?1, ?2, ?3, ?4, ?5)",
                params![
                    dst_bot.id,
                    private,
                    dst_bot.project_id,
                    dst_bot.session_id.to_string(),
                    dst_bot.name,
                ],
            )?;
        }
    }

    tx.commit()?;
    Ok(())
}

/// Resolve the personal folder for a forked personal bot.
fn resolve_personal_folder(
    req_folder: Option<&str>,
    name: &str,
) -> Result<(PathBuf, bool), (&'static str, String)> {
    let chosen = req_folder.map(str::trim).filter(|f| !f.is_empty());
    match chosen {
        Some(raw) => crate::personal::routes::existing_folder(raw)
            .map(|p| (p, false))
            .map_err(|msg| ("invalid_folder", msg)),
        None => {
            let Some(root) = crate::personal::home::default_root() else {
                return Err(("invalid_folder", "no home directory; choose a folder".into()));
            };
            crate::personal::home::create_new(&root, name)
                .map(|p| (p, true))
                .map_err(|err| ("invalid_folder", err.to_string()))
        }
    }
}

fn build_create_request(
    src_bot: &BotRecord,
    src_model: Option<&str>,
    req: &CreateBotRequest,
) -> CreateBotRequest {
    CreateBotRequest {
        name: req.name.clone(),
        description: req
            .description
            .clone()
            .or_else(|| Some(src_bot.description.clone())),
        icon: req.icon.clone().or_else(|| Some(src_bot.icon.clone())),
        color: req.color.clone().or_else(|| Some(src_bot.color.clone())),
        instructions: req
            .instructions
            .clone()
            .or_else(|| Some(src_bot.instructions.clone())),
        model: req
            .model
            .clone()
            .or_else(|| src_model.map(ToOwned::to_owned)),
        compactor_model: req
            .compactor_model
            .clone()
            .or_else(|| src_bot.compactor_model.clone()),
        compactor_prompt: req
            .compactor_prompt
            .clone()
            .or_else(|| src_bot.compactor_prompt.clone()),
        auto_compact_tokens: req.auto_compact_tokens.or(src_bot.auto_compact_tokens),
        auto_compact_on_idle: req
            .auto_compact_on_idle
            .or(Some(src_bot.auto_compact_on_idle)),
        keep_recent_turns: req.keep_recent_turns.or(Some(src_bot.keep_recent_turns)),
        context_enabled: req.context_enabled.or(Some(src_bot.context_enabled)),
        quota_resume_enabled: req
            .quota_resume_enabled
            .or(Some(src_bot.quota_resume_enabled)),
        // Absent: copied from the source bot with the rest of its state.
        utility: req.utility,
    }
}

/// The answer for a fork that failed inside the server; the cause is logged.
fn fork_failed(cause: &dyn std::fmt::Display) -> Response {
    tracing::error!(%cause, "failed to fork a bot");
    err_resp(
        StatusCode::INTERNAL_SERVER_ERROR,
        "fork_failed",
        "The bot could not be forked. Nothing was created. The server log has the details.",
    )
}

/// Remove a half-made fork: the bot, its session and everything filled into them.
fn discard_bot(state: &AppState, bot: &BotRecord) {
    if let Err(err) = state.transcript_mgr.delete_sessions(&[bot.session_id]) {
        tracing::warn!(%err, "could not remove the files of a failed fork");
    }
    {
        let conn = state.db.lock();
        for table in ["bot_telegram", "bot_privacy"] {
            let sql = format!("DELETE FROM {table} WHERE bot_id = ?1");
            if let Err(err) = conn.execute(&sql, params![bot.id]) {
                tracing::warn!(%err, table, "could not clean up a failed fork");
            }
        }
    }
    if let Err(err) = state
        .db
        .delete_bot(&bot.id)
        .and_then(|_| state.db.delete_session(&bot.session_id))
    {
        tracing::warn!(%err, "could not remove a failed fork");
    }
    let _ = state.event_bus.publish(SystemEvent::SessionDeleted {
        session_id: bot.session_id,
    });
}

/// `POST /api/bots/{id}/fork`
pub async fn fork_bot(
    State(state): State<AppState>,
    AxumPath(id): AxumPath<String>,
    Json(req): Json<ForkBotRequest>,
) -> Response {
    let src_bot = match state.db.get_bot(&id) {
        Ok(Some(bot)) => bot,
        Ok(None) => return err_resp(StatusCode::NOT_FOUND, "bot_not_found", "bot not found"),
        Err(err) => {
            return fork_failed(&err);
        }
    };

    let name = match validate_name(&req.bot.name) {
        Ok(v) => v,
        Err((code, msg)) => return err_resp(StatusCode::UNPROCESSABLE_ENTITY, code, msg),
    };
    if let Some(desc) = req.bot.description.as_deref()
        && let Err((code, msg)) = validate_description(desc)
    {
        return err_resp(StatusCode::UNPROCESSABLE_ENTITY, code, msg);
    }
    if let Some(icon) = req.bot.icon.as_deref()
        && let Err((code, msg)) = validate_badge_field(icon, "icon", "invalid_icon")
    {
        return err_resp(StatusCode::UNPROCESSABLE_ENTITY, code, msg);
    }
    if let Some(color) = req.bot.color.as_deref()
        && let Err((code, msg)) = validate_badge_field(color, "color", "invalid_color")
    {
        return err_resp(StatusCode::UNPROCESSABLE_ENTITY, code, msg);
    }
    if let Some(instructions) = req.bot.instructions.as_deref()
        && let Err((code, msg)) = validate_instructions(instructions)
    {
        return err_resp(StatusCode::UNPROCESSABLE_ENTITY, code, msg);
    }

    let belongs_to = if src_bot.kind == BotKind::Personal {
        match req.belongs_to.as_deref() {
            Some(raw) => match crate::personal::messages::validate_owner(raw) {
                Ok(valid) => Some(valid),
                Err(msg) => {
                    return err_resp(StatusCode::UNPROCESSABLE_ENTITY, "invalid_belongs_to", msg);
                }
            },
            None => state.db.bot_owner(&src_bot.id).ok(),
        }
    } else {
        None
    };

    let src_session = state.db.get_session(&src_bot.session_id).ok().flatten();
    let src_model = src_session
        .as_ref()
        .and_then(|s| s.selected_model.as_deref());
    let create_req = build_create_request(&src_bot, src_model, &req.bot);
    let selected_model = create_req.model.clone();

    let (project, created_folder, personal_setup): (
        ProjectRecord,
        Option<PathBuf>,
        Option<(BotPermissions, bool)>,
    ) = if src_bot.kind == BotKind::Personal {
        let (folder, created) = match resolve_personal_folder(req.folder.as_deref(), &name) {
            Ok(v) => v,
            Err((code, msg)) => return err_resp(StatusCode::UNPROCESSABLE_ENTITY, code, msg),
        };
        let path = folder.to_string_lossy().into_owned();
        if matches!(state.db.find_project_by_directory(&path), Ok(Some(_))) {
            if created {
                let _ = std::fs::remove_dir(&folder);
            }
            return err_resp(
                StatusCode::CONFLICT,
                "folder_in_use",
                "that folder is already a project or another bot's folder",
            );
        }
        let proj = ProjectRecord {
            id: Uuid::new_v4().to_string(),
            path,
            name: name.clone(),
            created_at: Utc::now(),
        };
        match state.db.insert_personal_project(&proj) {
            Ok(()) => {}
            Err(ServerError::DuplicatePath(_)) => {
                if created {
                    let _ = std::fs::remove_dir(&folder);
                }
                return err_resp(
                    StatusCode::CONFLICT,
                    "folder_in_use",
                    "that folder is already another bot's folder",
                );
            }
            Err(err) => {
                if created {
                    let _ = std::fs::remove_dir(&folder);
                }
                return fork_failed(&err);
            }
        }
        crate::personal::lock::git::register(&folder);
        let permissions = req
            .permissions
            .or(src_bot.permissions)
            .unwrap_or_else(BotPermissions::new_bot);
        (proj, created.then_some(folder), Some((permissions, created)))
    } else {
        match state.db.get_project_by_id(&src_bot.project_id) {
            Ok(Some(p)) => (p, None, None),
            Ok(None) => {
                return err_resp(
                    StatusCode::NOT_FOUND,
                    "project_not_found",
                    "source project not found",
                );
            }
            Err(err) => {
                return fork_failed(&err);
            }
        }
    };

    let response = create_bot_in(&state, &project, create_req, personal_setup);
    let status = response.status();
    let body = axum::body::to_bytes(response.into_body(), usize::MAX)
        .await
        .unwrap_or_default();
    let is_personal = src_bot.kind == BotKind::Personal;
    let discard_folder = || {
        if is_personal {
            let _ = state.db.delete_project(&project.id);
        }
        if let Some(folder) = created_folder.as_deref() {
            let _ = std::fs::remove_dir(folder);
        }
    };
    let created: Value = serde_json::from_slice(&body).unwrap_or_default();
    if status != StatusCode::CREATED {
        discard_folder();
        if status.is_server_error() {
            return fork_failed(&created);
        }
        return (status, Json(created)).into_response();
    }

    let dst_bot = created
        .get("id")
        .and_then(Value::as_str)
        .and_then(|bid| state.db.get_bot(bid).ok().flatten());
    let Some(dst_bot) = dst_bot else {
        discard_folder();
        return fork_failed(&"the new bot was not found");
    };

    let filled = copy_files(&state.transcript_mgr, &src_bot.session_id, &dst_bot.session_id)
        .map_err(ServerError::from)
        .and_then(|()| {
            let conn = state.db.lock();
            clone_bot_state_conn(&conn, &src_bot, &dst_bot, selected_model.as_deref())
        })
        .and_then(|()| {
            let section = match req.bot.utility {
                Some(chosen) => chosen,
                None => state.db.bot_section(&src_bot.id)?,
            };
            state.db.set_bot_section(&dst_bot.id, section)
        });
    if let Err(err) = filled {
        discard_bot(&state, &dst_bot);
        discard_folder();
        return fork_failed(&err);
    }

    if let Some(owner) = belongs_to.as_deref()
        && !owner.is_empty()
        && dst_bot.kind == BotKind::Personal
        && let Err(err) = state.db.set_bot_owner(&dst_bot.id, owner)
    {
        tracing::warn!(%err, bot_id = %dst_bot.id, "could not save forked bot owner");
    }

    let stats_map = state.db.session_message_stats().unwrap_or_default();
    let view = build_bot_view(&state, dst_bot, &stats_map);
    (StatusCode::CREATED, Json(view)).into_response()
}
