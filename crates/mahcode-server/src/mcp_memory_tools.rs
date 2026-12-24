//! Inbound MCP tools for long-term memory: `memory_search` and `memory_remember`
//! (gated by `ReflectionSettings.expose_to_agents`).

use std::path::{Path, PathBuf};
use std::str::FromStr;

use mahcode_core::SessionId;
use serde_json::{Map, Value, json};

use crate::AppState;
use crate::db_memories::{MemoryKind, MemoryScope};
use crate::error::ServerError;
use crate::mcp::{ERR_INTERNAL_ERROR, ERR_INVALID_PARAMS, MethodError, require_str};
use crate::memory_settings::ReflectionSettings;
use crate::memory_tool::remember_memory;

fn tool(name: &str, description: &str, properties: Value, required: &[&str]) -> Value {
    json!({
        "name": name,
        "description": description,
        "inputSchema": { "type": "object", "properties": properties, "required": required }
    })
}

/// Catalog entries for `tools/list` (empty when `expose_to_agents` is false).
pub fn tools_catalog(state: &AppState) -> Vec<Value> {
    if !ReflectionSettings::load(&state.db).expose_to_agents {
        return Vec::new();
    }
    vec![
        tool(
            "memory_search",
            "Search mahcode's long-term memory (user preferences, coding style, project facts, past corrections) across global and project scope.",
            json!({
                "query": { "type": "string", "description": "Keywords to search for." },
                "session_id": { "type": "string", "description": "Optional mahcode session id to resolve project scope." },
                "directory": { "type": "string", "description": "Optional working directory path to resolve project scope." },
                "limit": { "type": "integer", "minimum": 1, "maximum": 25, "description": "Max results (default 8, max 25)." }
            }),
            &["query"],
        ),
        tool(
            "memory_remember",
            "Save a durable preference, coding style, project fact, or correction into mahcode's long-term memory.",
            json!({
                "content": { "type": "string", "description": "Memory text (max 500 chars)." },
                "kind": { "type": "string", "enum": ["user_preference", "coding_style", "project_fact", "workflow", "tooling", "correction", "other"], "description": "Memory category (default other)." },
                "scope": { "type": "string", "enum": ["global", "project"], "description": "Visibility scope (defaults to project when resolved, else global)." },
                "session_id": { "type": "string", "description": "Optional mahcode session id to resolve project scope." },
                "directory": { "type": "string", "description": "Optional working directory path to resolve project scope." }
            }),
            &["content"],
        ),
    ]
}

fn normalize_path(raw: &str) -> PathBuf {
    let p = Path::new(raw);
    std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf())
}

fn resolve_project_id(
    state: &AppState,
    session_id: Option<&str>,
    directory: Option<&str>,
) -> Result<Option<String>, MethodError> {
    if let Some(raw) = session_id.map(str::trim).filter(|s| !s.is_empty()) {
        let sid = SessionId::from_str(raw)
            .map_err(|_| (ERR_INVALID_PARAMS, format!("invalid session_id: {raw}"), None))?;
        let session = state
            .db
            .get_session(&sid)
            .map_err(|e| (ERR_INTERNAL_ERROR, e.to_string(), None))?
            .ok_or_else(|| (ERR_INVALID_PARAMS, format!("session not found: {raw}"), None))?;
        return Ok(Some(session.project_id));
    }

    if let Some(dir) = directory.map(str::trim).filter(|s| !s.is_empty()) {
        let dir_path = normalize_path(dir);
        let projects = state
            .db
            .list_projects()
            .map_err(|e| (ERR_INTERNAL_ERROR, e.to_string(), None))?;
        let best = projects
            .into_iter()
            .filter_map(|p| {
                let proj_path = normalize_path(&p.path);
                if dir_path.starts_with(&proj_path) {
                    Some((proj_path.components().count(), p.id))
                } else {
                    None
                }
            })
            .max_by_key(|(depth, _)| *depth)
            .map(|(_, id)| id);
        return Ok(best);
    }

    Ok(None)
}

fn map_err(err: ServerError) -> MethodError {
    match err {
        ServerError::BadRequest(msg) => (ERR_INVALID_PARAMS, msg, None),
        other => (ERR_INTERNAL_ERROR, other.to_string(), None),
    }
}

fn handle_search(state: &AppState, args: &Map<String, Value>) -> Result<Value, MethodError> {
    let query = require_str(args, "query")?.trim();
    if query.is_empty() {
        return Err((ERR_INVALID_PARAMS, "`query` must be non-empty".into(), None));
    }
    let session_id = args.get("session_id").and_then(Value::as_str);
    let directory = args.get("directory").and_then(Value::as_str);
    let project_id = resolve_project_id(state, session_id, directory)?;
    let limit = args
        .get("limit")
        .and_then(Value::as_u64)
        .unwrap_or(8)
        .clamp(1, 25) as u32;
    // A restricted bot without access to mahcode gets its own notes only (the
    // guard sets `scope` and `session_id`); for everyone else `scope` is not a
    // search filter. Over-fetch so shared ones cannot crowd them out.
    let project_only = args.get("scope").and_then(Value::as_str) == Some("project")
        && args
            .get("session_id")
            .and_then(Value::as_str)
            .and_then(|raw| SessionId::from_str(raw).ok())
            .and_then(|id| crate::personal::policy_for(&state.db, id))
            .is_some_and(|p| !p.allows(crate::personal::permissions::Permission::Mahcode));
    let fetch = if project_only { 500 } else { limit };
    let mut records = state
        .db
        .search_memories(query, project_id.as_deref(), fetch)
        .map_err(map_err)?;
    if project_only {
        records.retain(|m| m.scope == MemoryScope::Project);
        records.truncate(limit as usize);
    }
    // Compact on purpose: external agents pay for every token of this result.
    let memories: Vec<Value> = records
        .iter()
        .map(|m| {
            json!({
                "id": m.id,
                "kind": m.kind,
                "scope": m.scope,
                "content": m.content,
            })
        })
        .collect();
    Ok(json!({ "memories": memories }))
}

fn handle_remember(state: &AppState, args: &Map<String, Value>) -> Result<Value, MethodError> {
    let content = require_str(args, "content")?;
    let session_id = args.get("session_id").and_then(Value::as_str);
    let directory = args.get("directory").and_then(Value::as_str);
    let project_id = resolve_project_id(state, session_id, directory)?;

    let kind = match args.get("kind").and_then(Value::as_str).filter(|s| !s.is_empty()) {
        Some(raw) => MemoryKind::parse(raw).map_err(map_err)?,
        None => MemoryKind::Other,
    };
    let scope = match args.get("scope").and_then(Value::as_str).filter(|s| !s.is_empty()) {
        Some(raw) => MemoryScope::parse(raw).map_err(map_err)?,
        None if project_id.is_some() => MemoryScope::Project,
        None => MemoryScope::Global,
    };

    let (record, deduped) =
        remember_memory(state, content, kind, scope, project_id.as_deref()).map_err(map_err)?;
    Ok(json!({
        "memory": record,
        "deduped": deduped,
    }))
}

/// Dispatch a memory MCP tool call; `None` when `name` is not ours.
pub fn call(
    state: &AppState,
    name: &str,
    arguments: &Map<String, Value>,
) -> Option<Result<Value, MethodError>> {
    if !matches!(name, "memory_search" | "memory_remember") {
        return None;
    }
    if !ReflectionSettings::load(&state.db).expose_to_agents {
        return Some(Err((
            ERR_INVALID_PARAMS,
            "memory tools are disabled by settings".into(),
            None,
        )));
    }
    Some(match name {
        "memory_search" => handle_search(state, arguments),
        "memory_remember" => handle_remember(state, arguments),
        _ => unreachable!(),
    })
}

#[cfg(test)]
#[path = "mcp_memory_tools_tests.rs"]
mod tests;
