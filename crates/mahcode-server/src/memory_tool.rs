//! Native `memory` agent tool: pull-based long-term memory search, listing,
//! recording, and forgetting (gated by `ReflectionSettings.expose_to_agents`).

use mahcode_core::ToolResult;
use mahcode_core::tool::{AsyncTool, BoxFuture, ToolContext, ToolError};
use serde_json::{Value, json};

use crate::AppState;
use crate::db_memories::{
    MemoryFilter, MemoryKind, MemoryPatch, MemoryRecord, MemoryScope, MemorySource, MemoryStatus,
    NewMemory,
};
use crate::error::ServerError;

const DESCRIPTION: &str = "Long-term memory about the user and their projects (preferences, coding style, project facts, past corrections), built from earlier sessions. Search it at the start of non-trivial tasks or before choosing conventions; remember durable preferences the user states explicitly.";

const ACTIONS: [&str; 4] = ["search", "list", "remember", "forget"];
/// What the tool keeps when the built-in `memory_search` / `memory_remember`
/// tools cover the rest.
const MANAGE_ACTIONS: [&str; 2] = ["list", "forget"];
const MANAGE_DESCRIPTION: &str = "List or forget long-term memories about the user and their projects. Search and save them with `mcp__local-mahcode__memory_search` and `mcp__local-mahcode__memory_remember`.";
const MAX_CONTENT_CHARS: usize = 500;

/// Format a memory record into a compact single line for agent consumption.
pub(crate) fn format_memory_line(record: &MemoryRecord) -> String {
    format!(
        "[{}] ({}, {}) {}",
        record.id,
        record.kind.as_str(),
        record.scope.as_str(),
        record.content
    )
}

/// Format a list of memories into compact lines, or a fallback message when empty.
pub(crate) fn format_memory_lines(records: &[MemoryRecord]) -> String {
    if records.is_empty() {
        return "No matching memories found.".to_string();
    }
    records
        .iter()
        .map(format_memory_line)
        .collect::<Vec<_>>()
        .join("\n")
}

/// Shared validation, deduplication, and insertion for agent-authored memories.
/// Returns `(record, deduped)`.
pub(crate) fn remember_memory(
    state: &AppState,
    content: &str,
    kind: MemoryKind,
    scope: MemoryScope,
    project_id: Option<&str>,
) -> Result<(MemoryRecord, bool), ServerError> {
    let trimmed = content.trim();
    if trimmed.is_empty() {
        return Err(ServerError::BadRequest(
            "memory content must be non-empty".into(),
        ));
    }
    if trimmed.chars().count() > MAX_CONTENT_CHARS {
        return Err(ServerError::BadRequest(format!(
            "memory content must be {MAX_CONTENT_CHARS} characters or fewer"
        )));
    }
    let effective_pid = match scope {
        MemoryScope::Global => None,
        MemoryScope::Project => {
            let pid = project_id
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| {
                    ServerError::BadRequest("project scope requires a project_id".into())
                })?;
            Some(pid.to_string())
        }
    };

    let existing = state.db.list_memories(&MemoryFilter {
        scope: Some(scope),
        project_id: effective_pid.clone(),
        include_global: false,
        statuses: vec![MemoryStatus::Active, MemoryStatus::Pinned],
        kind: None,
        limit: 500,
        offset: 0,
    })?;
    let needle = trimmed.to_lowercase();
    if let Some(found) = existing
        .into_iter()
        .find(|m| m.content.trim().to_lowercase() == needle)
    {
        let confirmed = state
            .db
            .confirm_memory(&found.id, None)?
            .unwrap_or(found);
        return Ok((confirmed, true));
    }

    let created = state.db.insert_memory(NewMemory {
        scope,
        project_id: effective_pid,
        kind,
        content: trimmed.to_string(),
        evidence_json: "[]".to_string(),
        confidence: 0.8,
        status: MemoryStatus::Active,
        source: MemorySource::Agent,
    })?;
    Ok((created, false))
}

fn map_server_err(err: ServerError) -> ToolError {
    match err {
        ServerError::BadRequest(msg) => ToolError::InvalidArguments(msg),
        other => ToolError::Internal(other.to_string()),
    }
}

/// Native `memory` tool bound to daemon state.
pub(crate) struct MemoryTool {
    state: AppState,
    manage_only: bool,
}

impl MemoryTool {
    pub(crate) fn new(state: AppState) -> Self {
        Self { state, manage_only: false }
    }

    /// Only the `list` and `forget` actions.
    pub(crate) fn manage_only(state: AppState) -> Self {
        Self { state, manage_only: true }
    }

    fn actions(&self) -> &'static [&'static str] {
        if self.manage_only { &MANAGE_ACTIONS } else { &ACTIONS }
    }

    fn session_context(&self, ctx: &ToolContext) -> Result<(Option<String>, bool), ToolError> {
        let session = self
            .state
            .db
            .get_session(&ctx.session_id)
            .map_err(|e| ToolError::Internal(e.to_string()))?;
        Ok(match session {
            Some(s) => (Some(s.project_id), s.automation_id.is_some()),
            None => (None, false),
        })
    }

    fn execute_sync(&self, ctx: &ToolContext, call_id: &str, params: Value) -> Result<ToolResult, ToolError> {
        let args = params
            .as_object()
            .ok_or_else(|| ToolError::InvalidArguments("arguments must be an object".into()))?;
        let action = args
            .get("action")
            .and_then(Value::as_str)
            .unwrap_or_default();
        if !self.actions().contains(&action) {
            return Err(ToolError::InvalidArguments(format!(
                "action must be one of {}",
                self.actions().join(", ")
            )));
        }

        let (project_id, is_automation) = self.session_context(ctx)?;
        match action {
            "search" => {
                let query = args
                    .get("query")
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .ok_or_else(|| {
                        ToolError::InvalidArguments("`query` is required for search".into())
                    })?;
                let limit = args
                    .get("limit")
                    .and_then(Value::as_u64)
                    .unwrap_or(8)
                    .clamp(1, 25) as u32;
                let mut records = self
                    .state
                    .db
                    .search_memories(query, project_id.as_deref(), limit)
                    .map_err(map_server_err)?;
                crate::privacy::tools::retain_memories(&self.state, ctx.session_id, &mut records);
                Ok(ToolResult {
                    call_id: call_id.to_string(),
                    output: format_memory_lines(&records),
                    is_error: false,
                    images: Vec::new(),
                })
            }
            "list" => {
                let kind = args
                    .get("kind")
                    .and_then(Value::as_str)
                    .filter(|s| !s.is_empty())
                    .map(MemoryKind::parse)
                    .transpose()
                    .map_err(map_server_err)?;
                let limit = args
                    .get("limit")
                    .and_then(Value::as_u64)
                    .unwrap_or(20)
                    .clamp(1, 50) as u32;
                let filter = MemoryFilter {
                    scope: if project_id.is_none() {
                        Some(MemoryScope::Global)
                    } else {
                        None
                    },
                    project_id,
                    include_global: true,
                    statuses: vec![MemoryStatus::Active, MemoryStatus::Pinned],
                    kind,
                    limit,
                    offset: 0,
                };
                let mut records = self
                    .state
                    .db
                    .list_memories(&filter)
                    .map_err(map_server_err)?;
                crate::privacy::tools::retain_memories(&self.state, ctx.session_id, &mut records);
                Ok(ToolResult {
                    call_id: call_id.to_string(),
                    output: format_memory_lines(&records),
                    is_error: false,
                    images: Vec::new(),
                })
            }
            "remember" => {
                if is_automation {
                    return Err(ToolError::ExecutionFailed(
                        "sessions started by an automation cannot remember or forget memories"
                            .into(),
                    ));
                }
                let content = args
                    .get("content")
                    .and_then(Value::as_str)
                    .ok_or_else(|| {
                        ToolError::InvalidArguments("`content` is required for remember".into())
                    })?;
                let kind_raw = args
                    .get("kind")
                    .and_then(Value::as_str)
                    .ok_or_else(|| {
                        ToolError::InvalidArguments("`kind` is required for remember".into())
                    })?;
                let kind = MemoryKind::parse(kind_raw).map_err(map_server_err)?;
                let scope_raw = args
                    .get("scope")
                    .and_then(Value::as_str)
                    .unwrap_or("project");
                let scope = MemoryScope::parse(scope_raw).map_err(map_server_err)?;
                let (record, deduped) =
                    remember_memory(&self.state, content, kind, scope, project_id.as_deref())
                        .map_err(map_server_err)?;
                if !deduped {
                    crate::privacy::tools::note_memory(&self.state, Some(ctx.session_id), &record.id);
                }
                let verb = if deduped {
                    "Confirmed existing memory"
                } else {
                    "Saved memory"
                };
                Ok(ToolResult {
                    call_id: call_id.to_string(),
                    output: format!(
                        "{verb}: {}",
                        format_memory_line(&record)
                    ),
                    is_error: false,
                    images: Vec::new(),
                })
            }
            "forget" => {
                if is_automation {
                    return Err(ToolError::ExecutionFailed(
                        "sessions started by an automation cannot remember or forget memories"
                            .into(),
                    ));
                }
                let id = args
                    .get("id")
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .ok_or_else(|| {
                        ToolError::InvalidArguments("`id` is required for forget".into())
                    })?;
                let existing = self
                    .state
                    .db
                    .get_memory(id)
                    .map_err(map_server_err)?;
                let visible = existing.as_ref().is_some_and(|m| {
                    m.scope == MemoryScope::Global
                        || (m.scope == MemoryScope::Project
                            && project_id.is_some()
                            && m.project_id.as_deref() == project_id.as_deref())
                });
                if !visible {
                    return Err(ToolError::ExecutionFailed(format!(
                        "memory not found: {id}"
                    )));
                }
                self.state
                    .db
                    .update_memory(
                        id,
                        MemoryPatch {
                            status: Some(MemoryStatus::Rejected),
                            ..Default::default()
                        },
                    )
                    .map_err(map_server_err)?;
                Ok(ToolResult {
                    call_id: call_id.to_string(),
                    output: format!("Forgot memory [{id}] (marked rejected)"),
                    is_error: false,
                    images: Vec::new(),
                })
            }
            _ => unreachable!(),
        }
    }
}

impl AsyncTool for MemoryTool {
    fn name(&self) -> &str {
        "memory"
    }

    fn description(&self) -> &str {
        if self.manage_only { MANAGE_DESCRIPTION } else { DESCRIPTION }
    }

    fn parameters_schema(&self) -> Value {
        let mut schema = json!({
            "type": "object",
            "properties": {
                "action": {
                    "type": "string",
                    "enum": self.actions(),
                    "description": "Operation to perform: search, list, remember, or forget."
                },
                "query": {
                    "type": "string",
                    "description": "Search keywords (required for search)."
                },
                "limit": {
                    "type": "integer",
                    "description": "Max results (search: default 8, max 25; list: default 20, max 50)."
                },
                "kind": {
                    "type": "string",
                    "enum": ["user_preference", "coding_style", "project_fact", "workflow", "tooling", "correction", "other"],
                    "description": "Memory category (required for remember, optional filter for list)."
                },
                "content": {
                    "type": "string",
                    "description": "Memory text, max 500 chars (required for remember)."
                },
                "scope": {
                    "type": "string",
                    "enum": ["global", "project"],
                    "description": "Visibility scope for remember (defaults to project)."
                },
                "id": {
                    "type": "string",
                    "description": "Memory id (required for forget)."
                }
            },
            "required": ["action"]
        });
        if self.manage_only {
            schema["properties"] = json!({
                "action": { "type": "string", "enum": MANAGE_ACTIONS, "description": "Operation to perform." },
                "kind": schema["properties"]["kind"].take(),
                "limit": { "type": "integer", "description": "Max results for list (default 20, max 50)." },
                "id": { "type": "string", "description": "Memory id (required for forget)." }
            });
        }
        schema
    }

    fn execute<'a>(
        &'a self,
        ctx: &'a ToolContext,
        call_id: &'a str,
        params: Value,
    ) -> BoxFuture<'a, Result<ToolResult, ToolError>> {
        let out = self.execute_sync(ctx, call_id, params);
        Box::pin(async move { out })
    }
}

#[cfg(test)]
#[path = "memory_tool_tests.rs"]
mod tests;
