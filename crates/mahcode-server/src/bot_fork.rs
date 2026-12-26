//! HTTP handler and state-cloning implementation for `POST /api/bots/{id}/fork`.
//!
//! Forks either a project bot (same project) or a personal bot (fresh personal
//! folder/project) and copies the full session transcript, tool calls,
//! compaction checkpoints, Bot Context state, attachments, and auxiliary bot
//! settings while keeping the fork decoupled from external CLI bindings,
//! schedules, mailboxes, and managed worker sessions.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use axum::Json;
use axum::extract::{Path as AxumPath, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use chrono::Utc;
use rusqlite::{Connection, OptionalExtension, params};
use serde_json::Value;
use uuid::Uuid;

use crate::AppState;
use crate::db::ProjectRecord;
use crate::db_bots::BotRecord;
use crate::error::ServerError;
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

/// Copy all files and subdirectories recursively from `src` to `dst`.
pub(crate) fn copy_dir_recursive(src: &Path, dst: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(dst)?;
    for entry in std::fs::read_dir(src)? {
        let entry = entry?;
        let file_type = entry.file_type()?;
        let dst_path = dst.join(entry.file_name());
        if file_type.is_dir() {
            copy_dir_recursive(&entry.path(), &dst_path)?;
        } else {
            std::fs::copy(entry.path(), dst_path)?;
        }
    }
    Ok(())
}

/// Rewrite any `id` field inside a serialized `ContextItem` JSON blob when it
/// matches an entry in `item_map`.
fn remap_item_json(raw: Option<String>, item_map: &HashMap<String, String>) -> Option<String> {
    let text = raw?;
    let Ok(mut val) = serde_json::from_str::<Value>(&text) else {
        return Some(text);
    };
    if let Some(obj) = val.as_object_mut()
        && let Some(old_id) = obj.get("id").and_then(Value::as_str)
        && let Some(new_id) = item_map.get(old_id)
    {
        obj.insert("id".to_string(), Value::String(new_id.clone()));
        return serde_json::to_string(&val).ok();
    }
    Some(text)
}

struct SessionMetaRow {
    permission_mode: Option<String>,
    migration_strategy: Option<String>,
    migration_summary_model: Option<String>,
    last_read_at: Option<String>,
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
    summary: String,
    tail_start: Option<String>,
    divider: Option<String>,
    compactor_model: String,
    context_tokens_before: Option<i64>,
    context_snapshot: Option<String>,
    created_at: i64,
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

    // 1. Session metadata (keep inference_session_id = NULL, last_engine = NULL,
    // and never copy session_engine_bindings).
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
             inference_session_id = NULL, last_engine = NULL WHERE id = ?6",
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

    // 2. Messages (chronological order, new UUIDs, rewrite attachment URLs).
    let src_attach_prefix = format!("/api/sessions/{}/attachments/", src_bot.session_id);
    let dst_attach_prefix = format!("/api/sessions/{}/attachments/", dst_bot.session_id);
    let mut msg_map: HashMap<String, String> = HashMap::new();
    let messages: Vec<MessageRow> = {
        let mut stmt = tx.prepare(
            "SELECT id, role, content, thinking, token_usage, created_at \
             FROM messages WHERE session_id = ?1 ORDER BY created_at ASC, rowid ASC",
        )?;
        let rows = stmt.query_map(params![src_sid], |row| {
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
                dst_sid,
                msg.role,
                rewritten_content,
                msg.thinking,
                msg.token_usage,
                msg.created_at
            ],
        )?;
        msg_map.insert(msg.id, new_id);
    }

    // 3. Tool calls (new unique IDs, remapped message_id).
    let tool_calls: Vec<ToolCallRow> = {
        let mut stmt = tx.prepare(
            "SELECT message_id, tool_name, arguments, result, is_error, duration_ms, created_at \
             FROM tool_calls WHERE session_id = ?1 ORDER BY created_at ASC, rowid ASC",
        )?;
        let rows = stmt.query_map(params![src_sid], |row| {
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
                dst_sid,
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

    // 4. Compaction checkpoints (latest gets pending_external_seed = 1, older get 0).
    let checkpoints: Vec<CheckpointRow> = {
        let mut stmt = tx.prepare(
            "SELECT summary, tail_start_message_id, divider_message_id, compactor_model, \
             context_tokens_before, context_snapshot, created_at \
             FROM bot_checkpoints WHERE session_id = ?1 ORDER BY created_at ASC, rowid ASC",
        )?;
        let rows = stmt.query_map(params![src_sid], |row| {
            Ok(CheckpointRow {
                summary: row.get(0)?,
                tail_start: row.get(1)?,
                divider: row.get(2)?,
                compactor_model: row.get(3)?,
                context_tokens_before: row.get(4)?,
                context_snapshot: row.get(5)?,
                created_at: row.get(6)?,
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
                dst_bot.id,
                dst_sid,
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

    // 5. Bot Context items, changes, state, and notes.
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
        let new_source_msg = item.source_msg_id.and_then(|id| msg_map.get(&id).cloned());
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
    for chg in changes {
        let new_item_id = item_map.get(&chg.item_id).cloned().unwrap_or(chg.item_id);
        let new_before = remap_item_json(chg.before_json, &item_map);
        let new_after = remap_item_json(chg.after_json, &item_map);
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
        let new_bookmark = st.bookmark_msg_id.and_then(|id| msg_map.get(&id).cloned());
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
                st.limit_cycle,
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
        let new_msg_id = old_msg_id.and_then(|id| msg_map.get(&id).cloned());
        tx.execute(
            "INSERT INTO bot_context_notes (bot_id, line, message_id, created_at) \
             VALUES (?1, ?2, ?3, ?4)",
            params![dst_bot.id, line, new_msg_id, created_at],
        )?;
    }

    // 6. Auxiliary bot settings.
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
            return err_resp(
                StatusCode::INTERNAL_SERVER_ERROR,
                "internal_error",
                err.to_string(),
            );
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
                return err_resp(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "internal_error",
                    err.to_string(),
                );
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
                return err_resp(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "internal_error",
                    err.to_string(),
                );
            }
        }
    };

    let response = create_bot_in(&state, &project, create_req, personal_setup);
    if response.status() != StatusCode::CREATED {
        if src_bot.kind == BotKind::Personal {
            let _ = state.db.delete_project(&project.id);
        }
        if let Some(folder) = created_folder {
            let _ = std::fs::remove_dir(&folder);
        }
        return response;
    }

    // Extract the exact bot id from create_bot_in's response body.
    let dst_bot_id = {
        let (_, body) = response.into_parts();
        let bytes = axum::body::to_bytes(body, usize::MAX)
            .await
            .unwrap_or_default();
        serde_json::from_slice::<Value>(&bytes)
            .ok()
            .and_then(|v| v.get("id").and_then(Value::as_str).map(ToOwned::to_owned))
    };
    let dst_bot = dst_bot_id.as_deref().and_then(|bid| state.db.get_bot(bid).ok().flatten());

    let Some(dst_bot) = dst_bot else {
        if src_bot.kind == BotKind::Personal {
            let _ = state.db.delete_project(&project.id);
        }
        if let Some(folder) = created_folder {
            let _ = std::fs::remove_dir(&folder);
        }
        return err_resp(
            StatusCode::INTERNAL_SERVER_ERROR,
            "internal_error",
            "failed to locate forked bot",
        );
    };

    let clone_result = {
        let conn = state.db.lock();
        clone_bot_state_conn(&conn, &src_bot, &dst_bot, selected_model.as_deref())
    }
    .and_then(|()| {
        let section = match req.bot.utility {
            Some(chosen) => chosen,
            None => state.db.bot_section(&src_bot.id)?,
        };
        state.db.set_bot_section(&dst_bot.id, section)
    });
    if let Err(err) = clone_result {
        let _ = state.db.delete_bot(&dst_bot.id);
        let _ = state.db.delete_session(&dst_bot.session_id);
        if src_bot.kind == BotKind::Personal {
            let _ = state.db.delete_project(&project.id);
        }
        if let Some(folder) = created_folder {
            let _ = std::fs::remove_dir(&folder);
        }
        return err_resp(
            StatusCode::INTERNAL_SERVER_ERROR,
            "internal_error",
            err.to_string(),
        );
    }

    if let Some(owner) = belongs_to.as_deref()
        && !owner.is_empty()
        && dst_bot.kind == BotKind::Personal
        && let Err(err) = state.db.set_bot_owner(&dst_bot.id, owner)
    {
        tracing::warn!(%err, bot_id = %dst_bot.id, "could not save forked bot owner");
    }

    // Copy attachments on disk if present.
    let src_attachments = state.transcript_mgr.attachments_dir(&src_bot.session_id);
    if src_attachments.is_dir() {
        let dst_attachments = state.transcript_mgr.attachments_dir(&dst_bot.session_id);
        if let Err(err) = copy_dir_recursive(&src_attachments, &dst_attachments) {
            tracing::warn!(
                src = %src_attachments.display(),
                dst = %dst_attachments.display(),
                %err,
                "failed to copy attachments while forking bot"
            );
        }
    }

    let stats_map = state.db.session_message_stats().unwrap_or_default();
    let view = build_bot_view(&state, dst_bot, &stats_map);
    (StatusCode::CREATED, Json(view)).into_response()
}
