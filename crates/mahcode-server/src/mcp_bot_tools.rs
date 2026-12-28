//! Embedded MCP tools for Project Bots, projects, workspaces, and session
//! lifecycle (`list_projects`, `list_workspaces`, `create_workspace`,
//! `delete_workspace`, `stop_session`, `delete_session`, `list_bots`,
//! `bot_get`, `bot_update`, `bot_compact`).

use std::collections::HashMap;
use std::str::FromStr;

use mahcode_core::{SessionId, SessionStatus};
use serde_json::{Map, Value, json};

use crate::AppState;
use crate::db_bots::BotPatch;
use crate::db_workspaces::WorkspaceKind;
use crate::error::ServerError;
use crate::personal::permissions::BotKind;
use crate::mcp::{ERR_INTERNAL_ERROR, ERR_INVALID_PARAMS, MethodError, require_str};
use crate::routes_bots::{
    build_bot_view, normalize_optional_text, validate_auto_compact_tokens, validate_description,
    validate_compactor_model, validate_instructions, validate_keep_recent_turns,
    validate_name,
};
use crate::routes_workspaces::{CreateWorkspaceRequest, create_workspace_core, delete_workspace_core};
use crate::session_delete::delete_idle_session_tree;

fn tool(name: &str, description: &str, properties: Value, required: &[&str]) -> Value {
    json!({
        "name": name,
        "description": description,
        "inputSchema": {
            "type": "object",
            "properties": properties,
            "required": required,
        }
    })
}

/// Catalog entries for `tools/list`.
pub fn tools_catalog() -> Vec<Value> {
    vec![
        tool(
            "list_projects",
            "List all registered projects with workspace and active session counts.",
            json!({}),
            &[],
        ),
        tool(
            "list_workspaces",
            "List workspaces (git worktrees). Filter optionally by project_id; archived workspaces are omitted unless include_archived is true.",
            json!({
                "project_id": { "type": "string", "description": "Optional project id filter." },
                "include_archived": { "type": "boolean", "description": "Include archived workspaces (defaults to false)." },
            }),
            &[],
        ),
        tool(
            "create_workspace",
            "Create a managed git worktree workspace inside a project.",
            json!({
                "project_id": { "type": "string", "description": "Project id." },
                "name": { "type": "string", "description": "Workspace name." },
                "base_branch": { "type": "string", "description": "Optional base git ref/branch." },
                "note": { "type": "string", "description": "Optional workspace note." },
            }),
            &["project_id", "name"],
        ),
        tool(
            "delete_workspace",
            "Delete a non-primary idle managed workspace. Refuses primary workspaces and workspaces with running sessions.",
            json!({
                "workspace_id": { "type": "string", "description": "Workspace id." },
                "delete_sessions": { "type": "boolean", "description": "Also delete idle sessions in the workspace (defaults to false)." },
            }),
            &["workspace_id"],
        ),
        tool(
            "stop_session",
            "Stop/cancel a running session and its subagents, discard queued messages, and set the stop latch.",
            json!({
                "session_id": { "type": "string", "description": "Session UUID to stop." },
            }),
            &["session_id"],
        ),
        tool(
            "delete_session",
            "Safely delete an idle or completed session tree. Refuses while the session or any descendant is running.",
            json!({
                "session_id": { "type": "string", "description": "Session UUID to delete." },
            }),
            &["session_id"],
        ),
        tool(
            "list_bots",
            "Directory of bots: id, name, description, kind, project, session_id (what send_message takes) and status. A project bot without a description has instructions_excerpt, the start of its instructions. Use bot_get for a bot's instructions, counts and latest checkpoint. Filter optionally by project_id.",
            json!({
                "project_id": { "type": "string", "description": "Optional project id filter." },
            }),
            &[],
        ),
        tool(
            "bot_get",
            "Get a Project Bot's settings, live status/counts, and latest compaction checkpoint. Defaults to the caller session's bot when neither bot_id nor session_id is provided.",
            json!({
                "bot_id": { "type": "string", "description": "Optional bot id." },
                "session_id": { "type": "string", "description": "Optional backing session UUID." },
            }),
            &[],
        ),
        tool(
            "bot_update",
            "Update a Project Bot's settings (name, description, instructions, compactor_model, compactor_prompt, auto_compact_tokens, auto_compact_on_idle, keep_recent_turns, context_enabled, quota_resume_enabled, mailbox). Defaults to the caller session's bot when bot_id is omitted.",
            json!({
                "bot_id": { "type": "string", "description": "Optional bot id (defaults to caller's bot)." },
                "name": { "type": "string", "description": "Display name (1..=48 chars)." },
                "description": { "type": "string", "description": "Short human-facing line saying what the bot is for (max 160 chars; empty clears). Not part of the bot's prompt." },
                "instructions": { "type": "string", "description": "Bot charter/instructions." },
                "compactor_model": { "type": ["string", "null"], "description": "Native model override for compaction; null resets to default." },
                "compactor_prompt": { "type": ["string", "null"], "description": "Custom compaction prompt; null resets to default." },
                "auto_compact_tokens": { "type": ["integer", "null"], "description": "Auto-compaction threshold in tokens (0 or null disables)." },
                "auto_compact_on_idle": { "type": "boolean", "description": "Automatically compact once after 1 hour of inactivity when new messages exist since the last checkpoint." },
                "keep_recent_turns": { "type": "integer", "minimum": 1, "maximum": 20, "description": "Number of recent complete turns preserved verbatim during compaction (1..=20)." },
                "context_enabled": { "type": "boolean", "description": "Maintain a Bot Context page of current facts and give it to the bot." },
                "quota_resume_enabled": { "type": "boolean", "description": "Automatically schedule a one-time follow-up after the 5h CLI quota resets when usage reaches 90% while the bot is running or waiting on active/failed work." },
                "mailbox": { "type": ["object", "null"], "description": "Agent mailbox: a Git-tracked file whose new entries by others are sent to the bot. {enabled, file, branch, instructions}, omitted keys keep their value; null removes it." },
            }),
            &[],
        ),
        tool(
            "bot_compact",
            "Trigger a non-destructive split-tail compaction for a Project Bot. Defaults to the caller session's bot when bot_id is omitted.",
            json!({
                "bot_id": { "type": "string", "description": "Optional bot id (defaults to caller's bot)." },
            }),
            &[],
        ),
        tool(
            "avatar_animate",
            "Play an animation clip on a bot's 3D avatar. Defaults to the caller session's bot when bot_id is omitted.",
            json!({
                "animation": {
                    "type": "string",
                    "enum": crate::avatar3d::ANIMATIONS.iter().map(|(id, _)| *id).collect::<Vec<_>>(),
                    "description": "Animation clip id to play.",
                },
                "bot_id": { "type": "string", "description": "Optional bot id (defaults to caller's bot)." },
                "loop": { "type": "boolean", "description": "Loop the animation until another one plays (defaults to false)." },
            }),
            &["animation"],
        ),
    ]
    .into_iter()
    .chain(crate::mcp_bot_context_tools::tools_catalog())
    .collect()
}

/// Dispatch a bot/workspace/session-lifecycle tool call; `None` if unhandled.
pub async fn call(
    state: &AppState,
    name: &str,
    arguments: &Map<String, Value>,
    caller: Option<SessionId>,
) -> Option<Result<Value, MethodError>> {
    let result = match name {
        "list_projects" => handle_list_projects(state),
        "list_workspaces" => handle_list_workspaces(state, arguments),
        "create_workspace" => handle_create_workspace(state, arguments).await,
        "delete_workspace" => handle_delete_workspace(state, arguments).await,
        "stop_session" => handle_stop_session(state, arguments).await,
        "delete_session" => handle_delete_session(state, arguments).await,
        "list_bots" => handle_list_bots(state, arguments),
        "bot_get" => handle_bot_get(state, arguments, caller),
        "bot_update" => handle_bot_update(state, arguments, caller).await,
        "bot_compact" => handle_bot_compact(state, arguments, caller).await,
        "avatar_animate" => handle_avatar_animate(state, arguments, caller),
        "bot_context_get" | "bot_context_save" => resolve_target_bot(state, arguments, caller)
            .and_then(|bot| crate::mcp_bot_context_tools::call(state, name, arguments, &bot)),
        // Only ever the caller's own: no argument names another bot.
        "bot_context_search" => resolve_target_bot(state, &Map::new(), caller)
            .and_then(|bot| crate::mcp_bot_context_tools::call(state, name, arguments, &bot)),
        _ => return None,
    };
    Some(result)
}

fn db_err(error: ServerError) -> MethodError {
    (ERR_INTERNAL_ERROR, format!("database error: {error}"), None)
}

fn invalid(code: &str, message: impl Into<String>) -> MethodError {
    (ERR_INVALID_PARAMS, message.into(), Some(json!({ "error": code })))
}

fn parse_session_id(raw: &str) -> Result<SessionId, MethodError> {
    SessionId::from_str(raw)
        .map_err(|_| (ERR_INVALID_PARAMS, format!("invalid session_id: {raw}"), None))
}

fn handle_list_projects(state: &AppState) -> Result<Value, MethodError> {
    let projects = state.db.list_projects().map_err(db_err)?;
    let sessions = state.db.list_sessions(None).map_err(db_err)?;
    let mut out = Vec::with_capacity(projects.len());
    for project in projects {
        let workspace_count = state
            .db
            .list_workspaces(&project.id, false, false)
            .map(|ws| ws.len())
            .unwrap_or(0);
        let active_session_count = sessions
            .iter()
            .filter(|s| s.project_id == project.id && s.status == SessionStatus::Running)
            .count();
        out.push(json!({
            "id": project.id,
            "name": project.name,
            "path": project.path,
            "workspace_count": workspace_count,
            "active_session_count": active_session_count,
        }));
    }
    let count = out.len();
    Ok(json!({ "projects": out, "count": count }))
}

fn handle_list_workspaces(
    state: &AppState,
    arguments: &Map<String, Value>,
) -> Result<Value, MethodError> {
    let project_filter = arguments
        .get("project_id")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty());
    let include_archived = arguments
        .get("include_archived")
        .and_then(Value::as_bool)
        .unwrap_or(false);

    let project_ids: Vec<String> = match project_filter {
        Some(pid) => vec![pid.to_string()],
        None => state
            .db
            .list_projects()
            .map_err(db_err)?
            .into_iter()
            .map(|p| p.id)
            .collect(),
    };

    let mut out = Vec::new();
    for pid in project_ids {
        let _ = state.db.ensure_primary_workspace(&pid);
        let rows = state
            .db
            .list_workspaces(&pid, false, include_archived)
            .map_err(db_err)?;
        for ws in rows {
            let branch = state
                .db
                .workspace_owned_branch(&ws.id)
                .ok()
                .flatten()
                .or_else(|| ws.base_ref.clone());
            let session_count = state
                .db
                .workspace_session_states(&ws.id)
                .map(|rows| rows.len())
                .unwrap_or(0);
            out.push(json!({
                "id": ws.id,
                "project_id": ws.project_id,
                "name": ws.name,
                "branch": branch,
                "path": ws.path,
                "is_primary": ws.kind == WorkspaceKind::Primary,
                "parent_workspace_id": ws.parent_workspace_id,
                "note": ws.note,
                "archived": ws.archived_at.is_some(),
                "session_count": session_count,
            }));
        }
    }
    let count = out.len();
    Ok(json!({ "workspaces": out, "count": count }))
}

fn workspace_err(
    status: axum::http::StatusCode,
    code: &str,
    msg: Option<String>,
) -> MethodError {
    let rpc_code = if status.is_server_error() {
        ERR_INTERNAL_ERROR
    } else {
        ERR_INVALID_PARAMS
    };
    (
        rpc_code,
        msg.unwrap_or_else(|| code.to_string()),
        Some(json!({ "error": code })),
    )
}

async fn handle_create_workspace(
    state: &AppState,
    arguments: &Map<String, Value>,
) -> Result<Value, MethodError> {
    let project_id = require_str(arguments, "project_id")?;
    let name = require_str(arguments, "name")?;
    let base_branch = arguments
        .get("base_branch")
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
        .map(str::to_string);
    let note = arguments
        .get("note")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();

    let req = CreateWorkspaceRequest {
        name: Some(name.to_string()),
        branch: None,
        base_ref: base_branch,
        existing_branch: false,
        note,
        parent_workspace_id: None,
    };
    let ws = create_workspace_core(state, project_id, req)
        .await
        .map_err(|(status, code, msg)| workspace_err(status, code, msg))?;
    Ok(json!({ "workspace": ws }))
}

async fn handle_delete_workspace(
    state: &AppState,
    arguments: &Map<String, Value>,
) -> Result<Value, MethodError> {
    let workspace_id = require_str(arguments, "workspace_id")?;
    let delete_sessions = arguments
        .get("delete_sessions")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    delete_workspace_core(state, workspace_id, false, delete_sessions)
        .await
        .map_err(|(status, code, msg)| workspace_err(status, code, msg))?;
    Ok(json!({ "deleted": true, "workspace_id": workspace_id }))
}

async fn handle_stop_session(
    state: &AppState,
    arguments: &Map<String, Value>,
) -> Result<Value, MethodError> {
    let session_id = parse_session_id(require_str(arguments, "session_id")?)?;
    let outcome = match crate::session_stop::stop_session(state, session_id).await {
        Ok(outcome) => outcome,
        Err(ServerError::NotFoundSession(_)) => {
            return Err(invalid("session_not_found", format!("session not found: {session_id}")));
        }
        Err(error) => return Err(db_err(error)),
    };
    Ok(json!({
        "stopped": outcome.cancelled(),
        "session_id": session_id,
        "sessions": outcome.sessions,
    }))
}

async fn handle_delete_session(
    state: &AppState,
    arguments: &Map<String, Value>,
) -> Result<Value, MethodError> {
    let session_id = parse_session_id(require_str(arguments, "session_id")?)?;
    let maybe_bot = state.db.get_bot_by_session_id(&session_id).map_err(db_err)?;
    let deleted = match delete_idle_session_tree(state, session_id).await {
        Ok(ids) => ids,
        Err(ServerError::NotFoundSession(_)) => {
            return Err(invalid("session_not_found", format!("session not found: {session_id}")));
        }
        Err(ServerError::RunningSession(_)) => {
            return Err(invalid(
                "session_running",
                "cannot delete a session while it or a subagent is running",
            ));
        }
        Err(error) => return Err(db_err(error)),
    };
    if let Some(bot) = maybe_bot {
        if let Err(err) = state.db.delete_schedules_for_bot(&bot.id) {
            tracing::warn!(bot_id = %bot.id, error = %err, "failed to delete bot-targeted schedules");
        }
        let _ = state.db.delete_bot(&bot.id);
    }
    Ok(json!({
        "deleted": true,
        "session_id": session_id,
        "deleted_session_ids": deleted,
    }))
}

fn resolve_target_bot(
    state: &AppState,
    arguments: &Map<String, Value>,
    caller: Option<SessionId>,
) -> Result<crate::db_bots::BotRecord, MethodError> {
    if let Some(bot_id) = arguments.get("bot_id").and_then(Value::as_str).filter(|s| !s.is_empty()) {
        return state
            .db
            .get_bot(bot_id)
            .map_err(db_err)?
            .ok_or_else(|| invalid("bot_not_found", format!("bot not found: {bot_id}")));
    }
    let session_id = match arguments.get("session_id").and_then(Value::as_str).filter(|s| !s.is_empty()) {
        Some(raw) => parse_session_id(raw)?,
        None => caller.ok_or_else(|| {
            invalid("missing_bot", "provide bot_id or session_id (no caller session available)")
        })?,
    };
    state
        .db
        .get_bot_by_session_id(&session_id)
        .map_err(db_err)?
        .ok_or_else(|| invalid("bot_not_found", format!("no bot found for session: {session_id}")))
}

/// Longest description in the directory, in characters (the limit on saving).
const DIRECTORY_DESCRIPTION_CHARS: usize = 160;

fn shorten(text: &str) -> String {
    if text.chars().count() <= DIRECTORY_DESCRIPTION_CHARS {
        return text.to_string();
    }
    let kept: String = text.chars().take(DIRECTORY_DESCRIPTION_CHARS - 1).collect();
    format!("{kept}…")
}

/// Characters of its instructions that stand in for a missing description.
const DIRECTORY_EXCERPT_CHARS: usize = 200;

/// The start of `instructions` on one line, cut at a word end where one is near
/// enough; `None` when there is nothing to show.
fn excerpt(instructions: &str) -> Option<String> {
    let text = instructions.split_whitespace().collect::<Vec<_>>().join(" ");
    let Some((end, next)) = text.char_indices().nth(DIRECTORY_EXCERPT_CHARS) else {
        return (!text.is_empty()).then_some(text);
    };
    let mut kept = &text[..end];
    // A very long word is cut in the middle rather than losing half the excerpt.
    if next != ' '
        && let Some((head, _)) = kept.rsplit_once(' ')
        && head.chars().count() >= DIRECTORY_EXCERPT_CHARS / 2
    {
        kept = head;
    }
    Some(format!("{}…", kept.trim_end()))
}

/// A compact directory for finding a colleague; `bot_get` has the rest.
fn handle_list_bots(
    state: &AppState,
    arguments: &Map<String, Value>,
) -> Result<Value, MethodError> {
    let project_id = arguments
        .get("project_id")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty());
    let projects: HashMap<String, String> = state
        .db
        .list_projects()
        .map_err(db_err)?
        .into_iter()
        .map(|p| (p.id, p.name))
        .collect();
    let bots: Vec<Value> = state
        .db
        .list_bots(project_id)
        .map_err(db_err)?
        .into_iter()
        .map(|bot| {
            let status = state
                .db
                .get_session(&bot.session_id)
                .ok()
                .flatten()
                .map_or(SessionStatus::Idle, |s| s.status);
            let mut row = json!({
                "id": bot.id,
                "name": bot.name,
                "description": shorten(&bot.description),
                "kind": bot.kind,
                "project_id": bot.project_id,
                "project_name": projects.get(&bot.project_id),
                "session_id": bot.session_id,
                "status": status,
            });
            // Never for a personal bot: its instructions are its owner's.
            if bot.kind == BotKind::Project
                && bot.description.trim().is_empty()
                && let Some(text) = excerpt(&bot.instructions)
            {
                row["description"] = json!("");
                row["instructions_excerpt"] = json!(text);
            }
            row
        })
        .collect();
    let count = bots.len();
    Ok(json!({ "bots": bots, "count": count }))
}

fn handle_bot_get(
    state: &AppState,
    arguments: &Map<String, Value>,
    caller: Option<SessionId>,
) -> Result<Value, MethodError> {
    let bot = resolve_target_bot(state, arguments, caller)?;
    let stats_map = state.db.session_message_stats().unwrap_or_default();
    let mailbox = state.db.mailbox_of_bot(&bot.id).map_err(db_err)?;
    let view = build_bot_view(state, bot, &stats_map);
    let mut out =
        serde_json::to_value(view).map_err(|e| (ERR_INTERNAL_ERROR, e.to_string(), None))?;
    if let Some(mailbox) = mailbox {
        out["mailbox"] = json!(crate::mailbox::view(&mailbox));
    }
    Ok(out)
}

fn parse_double_opt_str(arguments: &Map<String, Value>, key: &str) -> Result<Option<Option<String>>, MethodError> {
    match arguments.get(key) {
        None => Ok(None),
        Some(Value::Null) => Ok(Some(None)),
        Some(Value::String(s)) => Ok(Some(normalize_optional_text(Some(s.clone())))),
        Some(_) => Err(invalid("invalid_param", format!("{key} must be a string or null"))),
    }
}

async fn handle_bot_update(
    state: &AppState,
    arguments: &Map<String, Value>,
    caller: Option<SessionId>,
) -> Result<Value, MethodError> {
    let bot = resolve_target_bot(state, arguments, caller)?;
    let name = match arguments.get("name") {
        None => None,
        Some(Value::String(raw)) => Some(validate_name(raw).map_err(|(c, m)| invalid(c, m))?),
        Some(_) => return Err(invalid("invalid_name", "name must be a string")),
    };
    let description = match arguments.get("description") {
        None => None,
        Some(Value::String(raw)) => {
            Some(validate_description(raw).map_err(|(c, m)| invalid(c, m))?)
        }
        Some(_) => return Err(invalid("invalid_description", "description must be a string")),
    };
    let instructions = match arguments.get("instructions") {
        None => None,
        Some(Value::String(raw)) => {
            Some(validate_instructions(raw).map_err(|(c, m)| invalid(c, m))?)
        }
        Some(_) => return Err(invalid("invalid_instructions", "instructions must be a string")),
    };
    let compactor_model = parse_double_opt_str(arguments, "compactor_model")?;
    if let Some(Some(model)) = &compactor_model
        && Some(model) != bot.compactor_model.as_ref()
    {
        validate_compactor_model(Some(model)).map_err(|(c, m)| invalid(c, m))?;
    }
    let compactor_prompt = parse_double_opt_str(arguments, "compactor_prompt")?;
    let auto_compact_tokens = match arguments.get("auto_compact_tokens") {
        None => None,
        Some(Value::Null) => Some(None),
        Some(Value::Number(n)) => {
            let v = n
                .as_i64()
                .ok_or_else(|| invalid("invalid_auto_compact_tokens", "must be an integer"))?;
            Some(validate_auto_compact_tokens(v).map_err(|(c, m)| invalid(c, m))?)
        }
        Some(_) => {
            return Err(invalid(
                "invalid_auto_compact_tokens",
                "auto_compact_tokens must be an integer or null",
            ));
        }
    };
    let auto_compact_on_idle = match arguments.get("auto_compact_on_idle") {
        None => None,
        Some(Value::Bool(v)) => Some(*v),
        Some(_) => {
            return Err(invalid(
                "invalid_auto_compact_on_idle",
                "auto_compact_on_idle must be a boolean",
            ));
        }
    };
    let keep_recent_turns = match arguments.get("keep_recent_turns") {
        None => None,
        Some(Value::Number(n)) => {
            let v = n
                .as_i64()
                .ok_or_else(|| invalid("invalid_keep_recent_turns", "must be an integer"))?;
            Some(validate_keep_recent_turns(v).map_err(|(c, m)| invalid(c, m))?)
        }
        Some(_) => {
            return Err(invalid(
                "invalid_keep_recent_turns",
                "keep_recent_turns must be an integer",
            ));
        }
    };

    let context_enabled = match arguments.get("context_enabled") {
        None => None,
        Some(Value::Bool(v)) => Some(*v),
        Some(_) => {
            return Err(invalid("invalid_context_enabled", "context_enabled must be a boolean"));
        }
    };

    let quota_resume_enabled = match arguments.get("quota_resume_enabled") {
        None => None,
        Some(Value::Bool(v)) => Some(*v),
        Some(_) => {
            return Err(invalid(
                "invalid_quota_resume_enabled",
                "quota_resume_enabled must be a boolean",
            ));
        }
    };

    if let Some(mailbox) = arguments.get("mailbox") {
        crate::mailbox::apply_from_tool(state, &bot, mailbox, caller)
            .await
            .map_err(|(code, message)| invalid(code, message))?;
    }

    let patch = BotPatch {
        name: name.clone(),
        description,
        icon: None,
        color: None,
        instructions,
        compactor_model,
        compactor_prompt,
        auto_compact_tokens,
        auto_compact_on_idle,
        keep_recent_turns,
        context_enabled,
        quota_resume_enabled,
        // Only the person changes a bot's switches, in the app.
        permissions: None,
    };
    let updated = state
        .db
        .update_bot(&bot.id, &patch)
        .map_err(db_err)?
        .ok_or_else(|| invalid("bot_not_found", format!("bot not found: {}", bot.id)))?;
    if let Some(new_name) = name {
        let _ = state.db.update_session_title(&updated.session_id, Some(new_name));
    }
    let stats_map = state.db.session_message_stats().unwrap_or_default();
    let mailbox = state.db.mailbox_of_bot(&updated.id).map_err(db_err)?;
    let view = build_bot_view(state, updated, &stats_map);
    let mut out =
        serde_json::to_value(view).map_err(|e| (ERR_INTERNAL_ERROR, e.to_string(), None))?;
    if let Some(mailbox) = mailbox {
        out["mailbox"] = json!(crate::mailbox::view(&mailbox));
    }
    Ok(out)
}

async fn handle_bot_compact(
    state: &AppState,
    arguments: &Map<String, Value>,
    caller: Option<SessionId>,
) -> Result<Value, MethodError> {
    let bot = resolve_target_bot(state, arguments, caller)?;
    let outcome = crate::bot_compactor::compact_bot_session(state, &bot.id)
        .await
        .map_err(|err| match err {
            ServerError::NotFoundBot(_) => invalid("bot_not_found", format!("bot not found: {}", bot.id)),
            ServerError::RunningSession(_) => invalid(
                "bot_running",
                "cannot compact a bot while its session is running",
            ),
            ServerError::BadRequest(msg) | ServerError::UtilityModel(msg) => {
                invalid("compaction_failed", msg)
            }
            other => db_err(other),
        })?;
    serde_json::to_value(outcome).map_err(|e| (ERR_INTERNAL_ERROR, e.to_string(), None))
}

fn handle_avatar_animate(
    state: &AppState,
    arguments: &Map<String, Value>,
    caller: Option<SessionId>,
) -> Result<Value, MethodError> {
    let animation = require_str(arguments, "animation")?;
    let r#loop = match arguments.get("loop") {
        None => false,
        Some(Value::Bool(v)) => *v,
        Some(_) => return Err(invalid("invalid_param", "loop must be a boolean")),
    };
    if crate::avatar3d::animation_file(animation).is_none() {
        let valid = crate::avatar3d::ANIMATIONS
            .iter()
            .map(|(id, _)| *id)
            .collect::<Vec<_>>()
            .join(", ");
        return Err(invalid(
            "invalid_animation",
            format!("unknown animation `{animation}`; valid animations: {valid}"),
        ));
    }
    let bot = resolve_target_bot(state, arguments, caller)?;
    if crate::avatar3d::model_id_of_icon(&bot.icon).is_none() {
        return Err(invalid(
            "no_3d_avatar",
            format!("bot `{}` does not have a 3D avatar (icon must start with `3d:`)", bot.id),
        ));
    }
    let _ = state.event_bus.publish(mahcode_core::SystemEvent::BotAvatarAnimate {
        bot_id: bot.id.clone(),
        animation: animation.to_string(),
        r#loop,
    });
    Ok(json!({
        "ok": true,
        "bot_id": bot.id,
        "animation": animation,
        "loop": r#loop,
    }))
}
