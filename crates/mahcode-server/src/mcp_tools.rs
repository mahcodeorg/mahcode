//! First-class MCP tools for agent-to-agent session management, search, and transcript navigation.

use std::str::FromStr;
use std::time::Duration;
use chrono::Utc;
use serde_json::Value;
use uuid::Uuid;

use mahcode_core::{SessionId, SessionStatus};
use crate::mcp::{ERR_INTERNAL_ERROR, ERR_INVALID_PARAMS, MethodError, require_str};
use crate::routes::AppState;
use crate::ProjectRecord;

pub fn tools_catalog() -> Vec<Value> {
    vec![
        serde_json::json!({
            "name": "search_sessions",
            "description": "Search and filter mahcode sessions with fuzzy query, directory filter, sorting, subagent/bot filtering, and pagination. Each returned session includes `bot_id` (`string | null`).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "query": { "type": "string", "description": "Fuzzy text search matching title, session ID, or project path." },
                    "directory": { "type": "string", "description": "Filter by workspace directory path." },
                    "project_id": { "type": "string", "description": "Filter by project id." },
                    "workspace_id": { "type": "string", "description": "Filter by workspace id." },
                    "status": { "type": "string", "description": "Filter by status: idle, running, completed, or failed." },
                    "subagents_only": { "type": "boolean", "description": "Filter strictly to child subagent sessions (defaults to false)." },
                    "parent_only": { "type": "boolean", "description": "Filter strictly to top-level/main chat sessions without parent_session_id (defaults to false)." },
                    "parent_session_id": { "type": "string", "description": "Filter to subagents belonging to a specific parent session UUID." },
                    "bots_only": { "type": "boolean", "description": "Filter strictly to Project Bot sessions (defaults to false)." },
                    "include_bots": { "type": "boolean", "description": "Include Project Bot sessions (defaults to true)." },
                    "include_attached": { "type": "boolean", "description": "Include sessions attached to an owner session via owner_session_id (defaults to true)." },
                    "owner_session_id": { "type": "string", "description": "Filter to sessions attached to a specific owner session UUID." },
                    "order_by": { "type": "string", "enum": ["created_at", "updated_at", "title"], "description": "Sort field (defaults to created_at)." },
                    "ascending": { "type": "boolean", "description": "Sort ascending (true) or descending (false, defaults to false)." },
                    "limit": { "type": "number", "description": "Maximum number of sessions to return (defaults to 20, max 100)." },
                    "offset": { "type": "number", "description": "Offset for pagination (defaults to 0)." }
                },
                "required": []
            }
        }),
        serde_json::json!({
            "name": "get_session_logs",
            "description": "Read paginated transcript logs, messages, and tool call executions for a session. Supports case-insensitive fuzzy text search (`query`) with `index` offsets on matching entries, and `around_index` to fetch surrounding context (before & after). Defaults to order: 'desc' (latest messages first) and limit: 20. Thinking blocks are omitted by default to save tokens.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "session_id": { "type": "string", "description": "Session UUID to inspect." },
                    "query": { "type": "string", "description": "Optional search term to filter messages by content, tool calls, or reasoning. Matches include their chronological index." },
                    "around_index": { "type": "number", "description": "Fetch surrounding messages centered at this chronological index (e.g. from a prior search match)." },
                    "context_window": { "type": "number", "description": "Number of surrounding messages before and after when using `around_index` (defaults to 10)." },
                    "role": { "type": "string", "enum": ["user", "assistant", "system", "tool"], "description": "Filter by message role." },
                    "order": { "type": "string", "enum": ["desc", "asc"], "description": "Sort order: 'desc' (newest/latest messages first, default) or 'asc' (oldest first)." },
                    "limit": { "type": "number", "description": "Maximum number of messages/steps to return (defaults to 20, max 100)." },
                    "offset": { "type": "number", "description": "Offset for pagination (defaults to 0)." },
                    "ascending": { "type": "boolean", "description": "Legacy alias for order: true for 'asc', false for 'desc'." },
                    "include_thinking": { "type": "boolean", "description": "Whether to include verbose internal reasoning/thinking blocks (defaults to false to conserve tokens)." }
                },
                "required": ["session_id"]
            }
        }),
        serde_json::json!({
            "name": "create_session",
            "description": "Create a new mahcode session for an agent turn in a specified project directory. Optionally run it in a new or existing workspace (git worktree) via `workspace`.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "directory": { "type": "string", "description": "Workspace root directory for the session (defaults to current working directory)." },
                    "title": { "type": "string", "description": "Optional title for the session." },
                    "model": { "type": "string", "description": "Optional model override (e.g. opencode-go/claude-haiku-5-5, wirellm/main). Append an effort with `#`, e.g. `claude-code/sonnet#medium`; `get_models` lists the ids." },
                    "agent": { "type": "string", "description": "Agent profile to use (defaults to Code)." },
                    "prompt": { "type": "string", "description": "Optional initial task. Delivered as the session's first user message; when you call this from a session, it is labelled as a task from your session in the UI." },
                    "parent_session_id": { "type": "string", "description": "Optional: your own mahcode session id (the 'mahcode session id' from your instructions). Attaches the new session to that session, shown in that session's overview where the user can open it. Defaults hidden to true and ttl_seconds to 86400 (24 hours) unless overridden. The new session stays a normal session you can message, wait for and give a TTL." },
                    "hidden": { "type": "boolean", "description": "When true, hides the session from the main sidebar and workspace/worktree lists (defaults to true when parent_session_id is provided, false otherwise). Pass hidden: false on attached sessions so they stay visible inside their worktree row while still appearing in the parent's Managed Sessions card." },
                    "workspace": {
                        "description": "Where the session runs: \"current\" (default; the project directory as given), \"new\" (a fresh managed git worktree workspace in your project, named after the title, recorded as a child of your own workspace when parent_session_id is given) or {\"id\": \"<workspace id>\"} (an existing workspace of the same project).",
                        "oneOf": [
                            { "type": "string", "enum": ["current", "new"] },
                            { "type": "object", "properties": { "id": { "type": "string" } }, "required": ["id"] }
                        ]
                    },
                    "ttl_seconds": crate::session_ttl::create_session_ttl_schema(),
                    "browser": crate::browser_pin::create_session_browser_schema()
                },
                "required": []
            }
        }),
        serde_json::json!({
            "name": "send_message",
            "description": crate::mcp_send_message::DESCRIPTION,
            "inputSchema": crate::mcp_send_message::input_schema()
        }),
        serde_json::json!({
            "name": "wait_for_session",
            "description": "Block until the session's agent stops working, then return. This is the correct way to wait for a turn: make ONE call with a long timeout (e.g. timeout_seconds=600) instead of polling get_session_status in a loop. The call returns immediately once the session is idle/completed/failed or the agent asks a question (see `question`), with the final status, latest assistant result (`latest_result`), failure message (`error`, populated when `status == \"failed\"`), and agents. Server-side it is event-driven, so a long wait costs nothing. If `timed_out` is true the agent is still working: call wait_for_session again. Timeout defaults to 60s, max 600s.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "session_id": { "type": "string", "description": "Session UUID to wait on." },
                    "timeout_seconds": { "type": "number", "description": "Maximum seconds to wait (defaults to 60, max 600)." },
                    "timeout_ms": { "type": "number", "description": "Maximum milliseconds to wait (defaults to 60000, max 600000)." }
                },
                "required": ["session_id"]
            }
        }),
        serde_json::json!({
            "name": "wait_idle",
            "description": "Alias for wait_for_session. Blocks until the session is idle/completed, asks a question, or the timeout expires (re-call if `timed_out` is true). Use instead of polling get_session_status.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "session_id": { "type": "string", "description": "Session UUID to wait on." },
                    "timeout_seconds": { "type": "number", "description": "Maximum seconds to wait (defaults to 60, max 600)." },
                    "timeout_ms": { "type": "number", "description": "Maximum milliseconds to wait (defaults to 60000, max 600000)." }
                },
                "required": ["session_id"]
            }
        }),
        serde_json::json!({
            "name": "get_session_status",
            "description": "One-shot snapshot of a session's execution status, active subagents, and result summary. Do NOT call this repeatedly to wait for a turn to finish; use wait_for_session (or send_message with wait=true), which blocks until the agent is idle.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "session_id": { "type": "string", "description": "Session UUID to check." }
                },
                "required": ["session_id"]
            }
        }),
        serde_json::json!({
            "name": "get_models",
            "description": "List all configured and discovered models available in mahcode with their providers and status.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "provider": { "type": "string", "description": "Optional provider filter (e.g. 'opencode-go', 'wirellm', 'anthropic')." }
                },
                "required": []
            }
        }),
        serde_json::json!({
            "name": "register_model",
            "description": "Register or configure a model or provider in ~/.config/mahcode/config.toml and trigger immediate model refresh.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "model_id": { "type": "string", "description": "Model ID to register (e.g. 'LocalPC/qwen', 'anthropic/claude-3-7-sonnet')." },
                    "name": { "type": "string", "description": "Display name for the model." },
                    "context_window_tokens": { "type": "number", "description": "Context window in tokens." },
                    "vision": { "type": "boolean", "description": "Override whether the model accepts image input (screenshots). Omit to use catalog metadata / family defaults." },
                    "set_as_default": { "type": "boolean", "description": "Whether to set this model as default_model (defaults to false)." },
                    "provider_name": { "type": "string", "description": "Optional provider name if registering a new provider gateway." },
                    "base_url": { "type": "string", "description": "Provider base URL (required if provider_name is specified)." },
                    "api_key": { "type": "string", "description": "Optional API key for the provider." }
                },
                "required": []
            }
        }),
    ]
}

pub fn handle_search_sessions(
    state: &AppState,
    arguments: &serde_json::Map<String, Value>,
) -> Result<Value, MethodError> {
    let query = arguments.get("query").and_then(Value::as_str);
    let directory = arguments.get("directory").and_then(Value::as_str);
    let project_id = arguments.get("project_id").and_then(Value::as_str).filter(|s| !s.is_empty());
    let workspace_id = arguments.get("workspace_id").and_then(Value::as_str).filter(|s| !s.is_empty());
    let status_filter = arguments.get("status").and_then(Value::as_str);
    let subagents_only = arguments
        .get("subagents_only")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let parent_only = arguments
        .get("parent_only")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let parent_session_id = arguments.get("parent_session_id").and_then(Value::as_str);
    let bots_only = arguments
        .get("bots_only")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let include_bots = arguments
        .get("include_bots")
        .and_then(Value::as_bool)
        .unwrap_or(true);
    let include_attached = arguments
        .get("include_attached")
        .and_then(Value::as_bool)
        .unwrap_or(true);
    let owner_session_id = arguments.get("owner_session_id").and_then(Value::as_str);
    let order_by = arguments.get("order_by").and_then(Value::as_str);
    let ascending = arguments.get("ascending").and_then(Value::as_bool).unwrap_or(false);
    let limit = arguments
        .get("limit")
        .and_then(Value::as_u64)
        .unwrap_or(20)
        .clamp(1, 100) as usize;
    let offset = arguments
        .get("offset")
        .and_then(Value::as_u64)
        .unwrap_or(0) as usize;

    let bot_by_session: std::collections::HashMap<SessionId, String> = state
        .db
        .list_bots(None)
        .map_err(|e| (ERR_INTERNAL_ERROR, format!("database error: {e}"), None))?
        .into_iter()
        .map(|bot| (bot.session_id, bot.id))
        .collect();

    if bots_only && bot_by_session.is_empty() {
        return Ok(serde_json::json!({
            "sessions": [],
            "count": 0,
            "offset": offset,
            "limit": limit
        }));
    }

    let fetch_limit = if bots_only {
        i64::MAX as usize
    } else {
        (limit + offset) * 4 + 20 + if include_bots { 0 } else { bot_by_session.len() }
    };

    let sessions = state
        .db
        .search_sessions_ordered(query, directory, fetch_limit, 0, order_by, ascending)
        .map_err(|e| (ERR_INTERNAL_ERROR, format!("database error: {e}"), None))?;

    let mut results = Vec::new();
    let mut skipped = 0;
    for mut s in sessions {
        let bot_id = bot_by_session.get(&s.id).cloned();
        if bots_only && bot_id.is_none() {
            continue;
        }
        if !include_bots && bot_id.is_some() {
            continue;
        }
        if let Some(target_project) = project_id
            && s.project_id != target_project
        {
            continue;
        }
        if let Some(target_workspace) = workspace_id
            && s.workspace_id.as_deref() != Some(target_workspace)
        {
            continue;
        }
        if parent_only && s.parent_session_id.is_some() {
            continue;
        }
        if subagents_only && s.parent_session_id.is_none() {
            continue;
        }
        if let Some(target_parent) = parent_session_id {
            let matches_parent = s
                .parent_session_id
                .as_ref()
                .is_some_and(|pid| pid.to_string() == target_parent);
            if !matches_parent {
                continue;
            }
        }
        if !include_attached && s.owner_session_id.is_some() {
            continue;
        }
        if let Some(target_owner) = owner_session_id {
            let matches_owner = s
                .owner_session_id
                .as_ref()
                .is_some_and(|oid| oid.to_string() == target_owner);
            if !matches_owner {
                continue;
            }
        }
        if let Some(expected_status) = status_filter {
            let matches_status = match expected_status {
                "idle" => s.status == SessionStatus::Idle,
                "running" => s.status == SessionStatus::Running,
                "completed" => s.status == SessionStatus::Completed,
                "failed" | "faulted" => s.status == SessionStatus::Faulted,
                _ => false,
            };
            if !matches_status {
                continue;
            }
        }
        if skipped < offset {
            skipped += 1;
            continue;
        }
        crate::session_attention::attach_attention(state, &mut s);
        let mut val = serde_json::to_value(&s)
            .map_err(|e| (ERR_INTERNAL_ERROR, format!("serialization error: {e}"), None))?;
        if let Value::Object(ref mut map) = val {
            map.insert(
                "bot_id".to_string(),
                bot_id.map(Value::String).unwrap_or(Value::Null),
            );
        }
        results.push(val);
        if results.len() == limit {
            break;
        }
    }

    Ok(serde_json::json!({
        "sessions": results,
        "count": results.len(),
        "offset": offset,
        "limit": limit
    }))
}

pub fn handle_get_session_logs(
    state: &AppState,
    arguments: &serde_json::Map<String, Value>,
) -> Result<Value, MethodError> {
    let session_id_str = require_str(arguments, "session_id")?;
    let session_id = SessionId::from_str(session_id_str).map_err(|_| {
        (
            ERR_INVALID_PARAMS,
            format!("invalid session_id: {session_id_str}"),
            None,
        )
    })?;

    if state
        .db
        .get_session(&session_id)
        .map_err(|e| (ERR_INTERNAL_ERROR, e.to_string(), None))?
        .is_none()
    {
        return Err((
            ERR_INVALID_PARAMS,
            format!("session not found: {session_id}"),
            None,
        ));
    }

    let query = arguments
        .get("query")
        .and_then(Value::as_str)
        .map(|q| q.to_lowercase());
    let around_index = arguments.get("around_index").and_then(Value::as_u64).map(|i| i as usize);
    let context_window = arguments
        .get("context_window")
        .and_then(Value::as_u64)
        .unwrap_or(10)
        .clamp(1, 50) as usize;
    let role_filter = arguments.get("role").and_then(Value::as_str);
    let limit = arguments
        .get("limit")
        .and_then(Value::as_u64)
        .unwrap_or(20)
        .clamp(1, 100) as usize;
    let offset = arguments
        .get("offset")
        .and_then(Value::as_u64)
        .unwrap_or(0) as usize;
    let order_desc = match arguments.get("order").and_then(Value::as_str) {
        Some("asc") => false,
        Some("desc") => true,
        _ => match arguments.get("ascending").and_then(Value::as_bool) {
            Some(asc) => !asc,
            None => true, // default to desc: newest/latest first
        },
    };
    let include_thinking = arguments
        .get("include_thinking")
        .and_then(Value::as_bool)
        .unwrap_or(false);

    let raw_messages = state
        .db
        .list_messages(&session_id)
        .map_err(|e| (ERR_INTERNAL_ERROR, format!("database error: {e}"), None))?;
    let total_unfiltered = raw_messages.len();

    // Attach stable chronological index (0 .. total_unfiltered-1)
    let indexed_messages: Vec<(usize, crate::db::MessageRecord)> = raw_messages
        .into_iter()
        .enumerate()
        .collect();

    let mut filtered = Vec::new();

    if let Some(target_idx) = around_index {
        let start_idx = target_idx.saturating_sub(context_window);
        let end_idx = (target_idx + context_window + 1).min(total_unfiltered);
        for &(idx, ref m) in &indexed_messages {
            if idx >= start_idx && idx < end_idx {
                filtered.push((idx, m.clone()));
            }
        }
    } else {
        for (idx, m) in indexed_messages {
            if let Some(role) = role_filter {
                let role_matches = match role {
                    "user" => m.role == mahcode_core::Role::User,
                    "assistant" => m.role == mahcode_core::Role::Assistant,
                    "system" => m.role == mahcode_core::Role::System,
                    "tool" => m.role == mahcode_core::Role::Tool,
                    _ => false,
                };
                if !role_matches {
                    continue;
                }
            }

            if let Some(ref q) = query {
                let in_content = m.content.to_lowercase().contains(q);
                let in_thinking = m
                    .thinking
                    .as_deref()
                    .is_some_and(|t| t.to_lowercase().contains(q));
                let in_tools = serde_json::to_string(&m.tool_calls)
                    .unwrap_or_default()
                    .to_lowercase()
                    .contains(q);
                if !in_content && !in_thinking && !in_tools {
                    continue;
                }
            }

            filtered.push((idx, m));
        }
    }

    let match_count = filtered.len();

    if order_desc {
        filtered.reverse();
    }

    let paged: Vec<Value> = filtered
        .into_iter()
        .skip(offset)
        .take(limit)
        .map(|(idx, mut m)| {
            if !include_thinking {
                m.thinking = None;
            }
            let mut val = serde_json::to_value(m).unwrap_or(Value::Null);
            if let Value::Object(ref mut map) = val {
                map.insert("index".to_string(), Value::from(idx as u64));
            }
            val
        })
        .collect();

    Ok(serde_json::json!({
        "session_id": session_id,
        "total_messages": total_unfiltered,
        "match_count": match_count,
        "offset": offset,
        "limit": limit,
        "messages": paged
    }))
}

pub async fn handle_create_session(
    state: &AppState,
    arguments: &serde_json::Map<String, Value>,
) -> Result<Value, MethodError> {
    handle_create_session_in(state, arguments, &crate::daemon::default_data_dir()).await
}

/// [`handle_create_session`] with an explicit data directory for managed worktrees.
pub(crate) async fn handle_create_session_in(
    state: &AppState,
    arguments: &serde_json::Map<String, Value>,
    data_dir: &std::path::Path,
) -> Result<Value, MethodError> {
    let workspace_target = mahcode_agent::subagent_workspace::parse_target(arguments.get("workspace"))
        .map_err(|e| (ERR_INVALID_PARAMS, e.to_string(), None))?;
    let mut owner_project_path = None;
    let owner_session_id = match arguments.get("parent_session_id") {
        None | Some(Value::Null) => None,
        Some(value) => {
            let raw = value.as_str().ok_or_else(|| {
                (
                    ERR_INVALID_PARAMS,
                    "parent_session_id must be a UUID string".to_string(),
                    None,
                )
            })?;
            let uuid = Uuid::parse_str(raw.trim()).map_err(|_| {
                (
                    ERR_INVALID_PARAMS,
                    "invalid parent_session_id UUID".to_string(),
                    None,
                )
            })?;
            let owner_id = SessionId(uuid);
            match state.db.get_session(&owner_id) {
                Ok(Some(owner)) => {
                    owner_project_path = state
                        .db
                        .get_project_by_id(&owner.project_id)
                        .ok()
                        .flatten()
                        .map(|p| p.path);
                    Some(owner_id)
                }
                Ok(None) => {
                    return Err((
                        ERR_INVALID_PARAMS,
                        "parent session not found".to_string(),
                        None,
                    ));
                }
                Err(e) => return Err((ERR_INTERNAL_ERROR, format!("database error: {e}"), None)),
            }
        }
    };
    let hidden = match arguments.get("hidden") {
        None | Some(Value::Null) => owner_session_id.is_some(),
        Some(value) => value.as_bool().ok_or_else(|| {
            (
                ERR_INVALID_PARAMS,
                "hidden must be a boolean".to_string(),
                None,
            )
        })?,
    };
    let ttl_seconds = match arguments.get("ttl_seconds") {
        None if owner_session_id.is_some() => Some(crate::session_ttl::DEFAULT_ATTACHED_TTL_SECONDS),
        None | Some(Value::Null) => None,
        Some(value) => crate::session_ttl::parse_ttl(Some(value))
            .map_err(|e| (ERR_INVALID_PARAMS, e, None))?,
    };
    let validated_browser = match arguments.get("browser") {
        None | Some(Value::Null) => None,
        Some(value) => {
            let pin = crate::browser_pin::parse_browser_arg(value)?;
            let validated = crate::browser_pin::validate_pin(&pin)
                .await
                .map_err(|e| (ERR_INVALID_PARAMS, e.to_string(), None))?;
            Some(validated)
        }
    };
    let dir_arg = arguments.get("directory").and_then(Value::as_str);
    let directory = match dir_arg {
        Some(d) if !d.trim().is_empty() => {
            let path = std::path::PathBuf::from(d);
            std::fs::canonicalize(&path)
                .map(|p| p.to_string_lossy().into_owned())
                .unwrap_or_else(|_| d.to_string())
        }
        // Without a directory, an attached session targets its owner's project.
        _ if owner_project_path.is_some() => {
            owner_project_path.clone().unwrap_or_default()
        }
        _ => std::env::current_dir()
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_else(|_| "/tmp".to_string()),
    };

    let project = match state.db.get_project_by_path(&directory) {
        Ok(Some(p)) => p,
        Ok(None) => {
            let p = ProjectRecord {
                id: Uuid::new_v4().to_string(),
                path: directory.clone(),
                name: std::path::Path::new(&directory)
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or(&directory)
                    .to_string(),
                created_at: Utc::now(),
            };
            let _ = state.db.insert_project(&p);
            p
        }
        Err(e) => return Err((ERR_INTERNAL_ERROR, format!("database error: {e}"), None)),
    };

    let title = arguments.get("title").and_then(Value::as_str).map(str::to_string);
    let workspace = match workspace_target {
        None => None,
        Some(target) => Some(
            crate::workspace_launch::resolve_requested_workspace(
                state,
                data_dir,
                target,
                &project,
                owner_session_id.as_ref(),
                title.as_deref(),
            )
            .await
            .map_err(|e| (ERR_INVALID_PARAMS, e, None))?,
        ),
    };

    let agent = arguments
        .get("agent")
        .and_then(Value::as_str)
        .unwrap_or("Code");
    let mut record = crate::session_launch::create_session_in_project(
        state,
        crate::session_launch::NewSession {
            project: &project,
            agent,
            title,
            model: arguments.get("model").and_then(Value::as_str).map(str::to_string),
            ttl_seconds,
            automation_id: None,
            owner_session_id,
            hidden,
        },
    )
    .map_err(|e| (ERR_INTERNAL_ERROR, format!("failed to create session: {e}"), None))?;

    if let Some(ws) = &workspace {
        crate::workspace_launch::place_session(state, &record.id, ws)
            .map_err(|e| (ERR_INTERNAL_ERROR, format!("failed to place session: {e}"), None))?;
        if let Ok(Some(updated)) = state.db.get_session(&record.id) {
            record = updated;
        }
    }

    let mut out = serde_json::to_value(&record).unwrap_or_default();
    if let Some(ws) = &workspace
        && let Some(obj) = out.as_object_mut()
    {
        obj.insert("workspace_id".into(), Value::String(ws.id.clone()));
        obj.insert("workspace".into(), serde_json::to_value(ws).unwrap_or_default());
    }
    if let Some(validated) = validated_browser {
        crate::browser_pin::apply_pin(record.id, &validated);
        if let Some(obj) = out.as_object_mut() {
            obj.insert("browser_pin".into(), serde_json::to_value(&validated.pin).unwrap_or_default());
            obj.insert("browser".into(), validated.browser);
        }
    }

    Ok(out)
}

pub async fn wait_session_until_idle(
    state: &AppState,
    session_id: SessionId,
    timeout_ms: u64,
) -> Result<Value, MethodError> {
    let deadline = tokio::time::Instant::now() + Duration::from_millis(timeout_ms);
    let mut events = state.event_bus.subscribe();
    let poll_interval = Duration::from_millis(250);

    loop {
        let report = match crate::routes_session_api::status_snapshot(state, session_id) {
            Ok(rep) => rep,
            Err(e) => return Err((ERR_INTERNAL_ERROR, e.to_string(), None)),
        };

        if !report.processing || report.question.is_some() {
            return Ok(serde_json::json!({
                "session_id": session_id,
                "status": report.status,
                "processing": report.processing,
                "timed_out": false,
                "latest_result": report.result,
                "error": report.error,
                "question": report.question,
                "agents": report.agents,
            }));
        }

        let now = tokio::time::Instant::now();
        if now >= deadline {
            return Ok(serde_json::json!({
                "session_id": session_id,
                "status": report.status,
                "processing": report.processing,
                "timed_out": true,
                "latest_result": report.result,
                "error": report.error,
                "question": report.question,
                "agents": report.agents,
            }));
        }

        let wait_for = (deadline - now).min(poll_interval);
        match tokio::time::timeout(wait_for, events.recv()).await {
            Ok(Ok(_)) | Ok(Err(tokio::sync::broadcast::error::RecvError::Lagged(_))) => {}
            Ok(Err(tokio::sync::broadcast::error::RecvError::Closed)) | Err(_) => {}
        }
    }
}

pub async fn handle_wait_for_session(
    state: &AppState,
    arguments: &serde_json::Map<String, Value>,
) -> Result<Value, MethodError> {
    let session_id_str = require_str(arguments, "session_id")?;
    let session_id = SessionId::from_str(session_id_str).map_err(|_| {
        (
            ERR_INVALID_PARAMS,
            format!("invalid session_id: {session_id_str}"),
            None,
        )
    })?;

    if state
        .db
        .get_session(&session_id)
        .map_err(|e| (ERR_INTERNAL_ERROR, e.to_string(), None))?
        .is_none()
    {
        return Err((
            ERR_INVALID_PARAMS,
            format!("session not found: {session_id}"),
            None,
        ));
    }

    let timeout_ms = arguments
        .get("timeout_ms")
        .and_then(Value::as_u64)
        .or_else(|| {
            arguments
                .get("timeout_seconds")
                .or_else(|| arguments.get("timeout"))
                .and_then(Value::as_u64)
                .map(|s| s.saturating_mul(1000))
        })
        .unwrap_or(60_000)
        .min(600_000);

    wait_session_until_idle(state, session_id, timeout_ms).await
}

pub fn handle_get_session_status(
    state: &AppState,
    arguments: &serde_json::Map<String, Value>,
) -> Result<Value, MethodError> {
    let session_id_str = require_str(arguments, "session_id")?;
    let session_id = SessionId::from_str(session_id_str).map_err(|_| {
        (
            ERR_INVALID_PARAMS,
            format!("invalid session_id: {session_id_str}"),
            None,
        )
    })?;

    let session = state
        .db
        .get_session(&session_id)
        .map_err(|e| (ERR_INTERNAL_ERROR, e.to_string(), None))?
        .ok_or_else(|| {
            (
                ERR_INVALID_PARAMS,
                format!("session not found: {session_id}"),
                None,
            )
        })?;

    let tree = state
        .db
        .list_session_tree(&session_id)
        .unwrap_or_else(|_| vec![session.clone()]);

    let activity = state
        .db
        .session_activity_summary(&session_id)
        .map_err(|e| (ERR_INTERNAL_ERROR, e.to_string(), None))?;

    let subagents: Vec<_> = tree
        .iter()
        .skip(1)
        .map(|s| {
            serde_json::json!({
                "id": s.id,
                "agent": s.agent,
                "title": s.title,
                "status": s.status,
                "last_outcome": s.last_outcome
            })
        })
        .collect();

    let last_error = if session.status == SessionStatus::Faulted
        || session.last_outcome.as_deref() == Some("failed")
    {
        state
            .db
            .get_session_last_error(&session_id)
            .map_err(|e| (ERR_INTERNAL_ERROR, e.to_string(), None))?
    } else {
        None
    };

    Ok(serde_json::json!({
        "session": session,
        "status": session.status,
        "has_running_subagents": tree.iter().skip(1).any(|s| s.status == SessionStatus::Running),
        "subagent_count": subagents.len(),
        "subagents": subagents,
        "latest_result": activity.latest_result,
        "error": last_error,
        "ttl_seconds": session.ttl_seconds,
        "expires_at": crate::session_ttl::expires_at(state, &session_id, session.ttl_seconds)
    }))
}

pub fn handle_get_models(
    state: &AppState,
    arguments: &serde_json::Map<String, Value>,
) -> Result<Value, MethodError> {
    let provider_filter = arguments.get("provider").and_then(Value::as_str);

    let discovered_models = state
        .discovered_models
        .read()
        .expect("discovered model catalog lock poisoned")
        .clone();

    let mut models = Vec::new();

    for (id, model) in &state.models {
        if crate::dispatch_external::is_external_model_unavailable(id) {
            continue;
        }
        let provider = id
            .split_once('/')
            .map_or("", |(p, _)| p)
            .to_string();

        if let Some(pf) = provider_filter {
            if !provider.eq_ignore_ascii_case(pf) {
                continue;
            }
        }

        models.push(serde_json::json!({
            "id": id,
            "provider": provider,
            "name": model.name.clone().unwrap_or_else(|| id.clone()),
            "status": "configured",
            "is_default": state.default_model.as_deref() == Some(id.as_str()),
            "context_window_tokens": state.model_context_window(id).and_then(|t| u64::try_from(t).ok()),
            "vision": state.model_supports_images(id)
        }));
    }

    for (id, model) in discovered_models {
        if state.models.contains_key(&id)
            || crate::dispatch_external::is_external_model_unavailable(&id)
        {
            continue;
        }
        let provider = id
            .split_once('/')
            .map_or("", |(p, _)| p)
            .to_string();

        if let Some(pf) = provider_filter {
            if !provider.eq_ignore_ascii_case(pf) {
                continue;
            }
        }

        models.push(serde_json::json!({
            "id": id,
            "provider": provider,
            "name": model.name.clone(),
            "status": "discovered",
            "is_default": state.default_model.as_deref() == Some(id.as_str()),
            "context_window_tokens": state.model_context_window(&id).and_then(|t| u64::try_from(t).ok()),
            "vision": state.model_supports_images(&id)
        }));
    }

    Ok(serde_json::json!({
        "models": models,
        "count": models.len(),
        "default_model": state.default_model
    }))
}

pub fn handle_register_model(
    state: &AppState,
    arguments: &serde_json::Map<String, Value>,
) -> Result<Value, MethodError> {
    let config_path = std::env::home_dir()
        .map(|h| h.join(".config/mahcode/config.toml"))
        .ok_or_else(|| (ERR_INTERNAL_ERROR, "could not determine home directory".into(), None))?;

    if let Some(parent) = config_path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }

    let mut content = std::fs::read_to_string(&config_path).unwrap_or_default();
    let mut updated = false;

    // 1. Register provider if specified
    if let Some(provider_name) = arguments.get("provider_name").and_then(Value::as_str) {
        let base_url = arguments
            .get("base_url")
            .and_then(Value::as_str)
            .ok_or_else(|| {
                (
                    ERR_INVALID_PARAMS,
                    "`base_url` is required when `provider_name` is provided".into(),
                    None,
                )
            })?;
        let api_key = arguments.get("api_key").and_then(Value::as_str);

        let section_header = format!("[providers.{provider_name}]");
        if !content.contains(&section_header) {
            let mut entry = format!(
                "\n[providers.{provider_name}]\nbase_url = \"{base_url}\"\nautoDiscover = true\n"
            );
            if let Some(key) = api_key {
                let trimmed = key.trim();
                if !trimmed.is_empty() {
                    entry.push_str(&format!("api_key = \"{trimmed}\"\n"));
                }
            }
            content.push_str(&entry);
            updated = true;
        }
    }

    // 2. Register model if specified
    if let Some(model_id) = arguments.get("model_id").and_then(Value::as_str) {
        let model_section = format!("[models.\"{model_id}\"]");
        if !content.contains(&model_section) {
            let mut entry = format!("\n{model_section}\n");
            if let Some(name) = arguments.get("name").and_then(Value::as_str) {
                entry.push_str(&format!("name = \"{name}\"\n"));
            }
            if let Some(tokens) = arguments.get("context_window_tokens").and_then(Value::as_u64) {
                entry.push_str(&format!("context_window_tokens = {tokens}\n"));
            }
            if let Some(vision) = arguments.get("vision").and_then(Value::as_bool) {
                entry.push_str(&format!("vision = {vision}\n"));
            }
            content.push_str(&entry);
            updated = true;
        }
    }

    // 3. Set as default if requested
    if arguments.get("set_as_default").and_then(Value::as_bool).unwrap_or(false) {
        if let Some(model_id) = arguments.get("model_id").and_then(Value::as_str) {
            if let Some(idx) = content.find("default_model =") {
                let end_of_line = content[idx..].find('\n').map_or(content.len(), |i| idx + i);
                content.replace_range(idx..end_of_line, &format!("default_model = \"{model_id}\""));
            } else {
                content = format!("default_model = \"{model_id}\"\n{content}");
            }
            updated = true;
        }
    }

    if updated {
        std::fs::write(&config_path, content)
            .map_err(|e| (ERR_INTERNAL_ERROR, format!("failed to write config.toml: {e}"), None))?;
    }

    // Trigger background discovery refresh
    let refresh_state = state.clone();
    tokio::spawn(async move {
        let discovered = crate::model_cache::run_discovery().await;
        let path = crate::model_cache::model_catalog_cache_path();
        crate::model_cache::apply_and_persist_discovered_models(
            &refresh_state.discovered_models,
            &path,
            discovered,
        );
    });

    Ok(serde_json::json!({
        "success": true,
        "config_updated": updated,
        "config_path": config_path.to_string_lossy()
    }))
}
