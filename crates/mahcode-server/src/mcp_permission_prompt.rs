//! Embedded MCP `permission_prompt` tool for Claude Code `--permission-prompt-tool`.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::time::Duration;

use mahcode_core::tool::{
    PermissionCapability, PermissionDecision, PermissionRequest, ToolPermissionService,
};
use mahcode_core::{MessageId, SessionId};
use serde_json::{Map, Value, json};
use uuid::Uuid;

use crate::AppState;
use crate::mcp::{ERR_INVALID_PARAMS, MethodError};

/// Maximum time to wait for a human permission decision before denying.
pub const PERMISSION_PROMPT_TIMEOUT: Duration = Duration::from_secs(600);

/// Tool definition registered in MCP `tools/list`.
pub(crate) fn tools_catalog() -> Vec<Value> {
    vec![json!({
        "name": "permission_prompt",
        "description": "Broker tool-permission requests from an external engine to mahcode's PermissionCoordinator.",
        "inputSchema": {
            "type": "object",
            "properties": {
                "tool_name": { "type": "string" },
                "input": { "type": "object" },
                "tool_use_id": { "type": "string" }
            },
            "required": ["tool_name", "input"]
        }
    })]
}

/// Handle `permission_prompt` using `AppState`'s coordinator and session metadata.
pub(crate) async fn handle_permission_prompt(
    state: &AppState,
    session_id: Option<SessionId>,
    arguments: &Map<String, Value>,
) -> Result<Value, MethodError> {
    let Some(sid) = session_id else {
        return Ok(deny_payload("missing session attribution for permission_prompt"));
    };
    let (prompt_session_id, workspace_root) = resolve_session_context(state, sid);
    handle_permission_prompt_with_service(
        state.permission_service.as_ref(),
        sid,
        prompt_session_id,
        workspace_root,
        arguments,
        PERMISSION_PROMPT_TIMEOUT,
    )
    .await
}

/// Core `permission_prompt` broker parameterized by service and timeout for testing.
pub(crate) async fn handle_permission_prompt_with_service(
    service: &dyn ToolPermissionService,
    session_id: SessionId,
    prompt_session_id: SessionId,
    workspace_root: PathBuf,
    arguments: &Map<String, Value>,
    timeout: Duration,
) -> Result<Value, MethodError> {
    let tool_name = arguments
        .get("tool_name")
        .and_then(Value::as_str)
        .ok_or_else(|| {
            (
                ERR_INVALID_PARAMS,
                "permission_prompt requires `tool_name`".to_string(),
                None,
            )
        })?;
    let input = arguments
        .get("input")
        .cloned()
        .unwrap_or_else(|| json!({}));
    let call_id = arguments
        .get("tool_use_id")
        .and_then(Value::as_str)
        .map_or_else(|| Uuid::new_v4().to_string(), str::to_string);

    let request = build_permission_request(
        session_id,
        prompt_session_id,
        workspace_root,
        tool_name,
        &input,
        call_id,
    );

    let cancel_flag = Arc::new(AtomicBool::new(false));
    match tokio::time::timeout(timeout, service.request_permission(request, cancel_flag)).await {
        Ok(Ok(PermissionDecision::AllowOnce | PermissionDecision::AllowDirectory)) => Ok(json!({
            "behavior": "allow",
            "updatedInput": input,
        })),
        Ok(Ok(PermissionDecision::Deny)) => Ok(deny_payload("Permission denied by user")),
        Ok(Err(err)) => Ok(deny_payload(&err.to_string())),
        Err(_) => Ok(deny_payload(
            "Permission prompt timed out after 10 minutes",
        )),
    }
}

fn deny_payload(message: &str) -> Value {
    json!({
        "behavior": "deny",
        "message": message,
    })
}

fn resolve_session_context(state: &AppState, session_id: SessionId) -> (SessionId, PathBuf) {
    let Ok(Some(session)) = state.db.get_session(&session_id) else {
        return (session_id, PathBuf::from("."));
    };
    let prompt_sid = session.parent_session_id.unwrap_or(session_id);
    let workspace_root = session
        .working_dir
        .map(PathBuf::from)
        .or_else(|| {
            state
                .db
                .get_project_by_id(&session.project_id)
                .ok()
                .flatten()
                .map(|p| PathBuf::from(p.path))
        })
        .unwrap_or_else(|| PathBuf::from("."));
    (prompt_sid, workspace_root)
}

fn build_permission_request(
    session_id: SessionId,
    prompt_session_id: SessionId,
    workspace_root: PathBuf,
    tool_name: &str,
    input: &Value,
    call_id: String,
) -> PermissionRequest {
    let lower = tool_name.to_ascii_lowercase();
    let is_shell = matches!(lower.as_str(), "bash" | "shell")
        || (input.get("command").is_some()
            && input.get("file_path").is_none()
            && input.get("path").is_none());

    if is_shell {
        let command = input
            .get("command")
            .and_then(Value::as_str)
            .map_or_else(|| input.to_string(), str::to_string);
        return PermissionRequest {
            session_id,
            prompt_session_id,
            message_id: MessageId::new(),
            call_id,
            workspace_root: workspace_root.clone(),
            tool_name: tool_name.to_string(),
            arguments: input.clone(),
            canonical_target: workspace_root.clone(),
            suggested_directory: workspace_root,
            capability: PermissionCapability::Shell,
            protected_path: false,
            detail: Some(command),
        };
    }

    let capability = if matches!(lower.as_str(), "read" | "glob" | "grep" | "ls") {
        PermissionCapability::Read
    } else {
        PermissionCapability::Write
    };
    let target = input
        .get("file_path")
        .or_else(|| input.get("path"))
        .and_then(Value::as_str)
        .map(PathBuf::from)
        .unwrap_or_else(|| workspace_root.clone());
    let suggested_directory = target
        .parent()
        .map_or_else(|| workspace_root.clone(), Path::to_path_buf);

    PermissionRequest {
        session_id,
        prompt_session_id,
        message_id: MessageId::new(),
        call_id,
        workspace_root,
        tool_name: tool_name.to_string(),
        arguments: input.clone(),
        canonical_target: target,
        suggested_directory,
        capability,
        protected_path: false,
        detail: None,
    }
}
