//! Guards for automation changes made by native sessions through the built-in
//! `mcp__local-mahcode__*_automation` tools ([`crate::native_mcp`]).
//!
//! Sessions produced by an automation and subagent sessions may not change
//! automations at all, so a prompt-injected run cannot replicate itself. In
//! the `ask` permission mode the user approves the exact change (capability
//! `automation`, never a persistent grant); other modes do not prompt.

use std::path::PathBuf;

use chrono::Utc;
use mahcode_core::PermissionMode;
use mahcode_core::tool::{
    PermissionCapability, PermissionDecision, PermissionRequest, ToolContext, ToolError,
};
use serde_json::{Map, Value};

use crate::AppState;
use crate::automations::{self, AutomationError};
use crate::db::automations::{AutomationRecord, ts};

/// Automation tools that change something (or start a run).
pub(crate) const MUTATIONS: [&str; 4] =
    ["create_automation", "update_automation", "delete_automation", "run_automation"];

fn exec_err(error: AutomationError) -> ToolError {
    match error {
        AutomationError::Internal(message) => ToolError::ExecutionFailed(message),
        other => ToolError::InvalidArguments(other.to_string()),
    }
}

fn require_id(args: &Map<String, Value>) -> Result<String, ToolError> {
    args.get("id")
        .and_then(Value::as_str)
        .map(str::to_string)
        .ok_or_else(|| ToolError::InvalidArguments("`id` is required for this action".into()))
}

fn ttl_text(ttl: Option<i64>) -> String {
    ttl.map_or_else(
        || "keep sessions".to_string(),
        |s| {
            let phrase = crate::automation_describe::duration_phrase(s);
            let phrase = if phrase.starts_with(|c: char| c.is_ascii_digit()) { phrase } else { format!("1 {phrase}") };
            format!("delete each session after {phrase} of inactivity ({s} s)")
        },
    )
}

/// Full approval text for a resulting automation.
fn describe_record(state: &AppState, heading: &str, record: &AutomationRecord, changes: &[&str]) -> String {
    let project = state.db.get_project_by_id(&record.project_id).ok().flatten();
    let project = project.map_or_else(|| record.project_id.clone(), |p| format!("{} ({})", p.name, p.path));
    let description = automations::record_schedule(record)
        .ok()
        .and_then(|s| s.compile().ok())
        .map_or_else(|| record.schedule_json.clone(), |c| c.describe());
    let mut text = format!("{heading}\nName: {}\nProject: {project}\nSchedule: {description}\n", record.name);
    if !changes.is_empty() {
        text.push_str(&format!("Changing: {}\n", changes.join(", ")));
    }
    text.push_str(&format!(
        "Enabled: {}\nNext run: {}\nSession TTL: {}\nModel: {}\nAgent: {}\nOverlap: {} · Catch-up: {}\nPrompt:\n{}",
        if record.enabled { "yes" } else { "no" },
        record.next_run_at.map_or_else(|| "none".to_string(), ts),
        ttl_text(record.session_ttl_seconds),
        record.model.as_deref().unwrap_or("default"),
        record.agent.as_deref().unwrap_or("Code"),
        record.overlap,
        record.catch_up,
        record.prompt,
    ));
    text
}

fn changed_fields(patch: &Map<String, Value>) -> Vec<&str> {
    patch.keys().map(String::as_str).filter(|k| *k != "id").collect()
}

async fn approve(
    ctx: &ToolContext,
    call_id: &str,
    tool_name: &str,
    args: &Map<String, Value>,
    summary: String,
    detail: String,
    project_path: Option<String>,
) -> Result<(), ToolError> {
    let Some(service) = &ctx.permission_service else {
        return Err(ToolError::ExecutionFailed(
            "changing automations requires interactive user approval, which is not available here".into(),
        ));
    };
    let request = PermissionRequest {
        session_id: ctx.session_id,
        prompt_session_id: ctx.permission_prompt_session_id.unwrap_or(ctx.session_id),
        message_id: ctx.message_id,
        call_id: call_id.to_string(),
        workspace_root: ctx.workspace_dir.clone(),
        tool_name: tool_name.to_string(),
        arguments: Value::Object(args.clone()),
        canonical_target: PathBuf::from(summary),
        suggested_directory: project_path.map_or_else(|| ctx.workspace_dir.clone(), PathBuf::from),
        capability: PermissionCapability::Automation,
        protected_path: false,
        detail: Some(detail),
    };
    match service.request_permission(request, ctx.cancellation_flag.clone()).await? {
        PermissionDecision::Deny => Err(ToolError::ExecutionFailed(
            "the user denied this automation change; do not retry unless the user asks".into(),
        )),
        _ if ctx.is_cancelled() => Err(ToolError::Cancelled),
        _ => Ok(()),
    }
}

fn ensure_may_mutate(state: &AppState, ctx: &ToolContext) -> Result<(), ToolError> {
    let session = state.db.get_session(&ctx.session_id).map_err(|e| ToolError::Internal(e.to_string()))?;
    match session {
        Some(s) if s.automation_id.is_some() => Err(ToolError::ExecutionFailed(
            "sessions started by an automation cannot create, change, delete or run automations".into(),
        )),
        Some(s) if s.parent_session_id.is_some() => Err(ToolError::ExecutionFailed(
            "subagent sessions cannot change automations".into(),
        )),
        _ => Ok(()),
    }
}

/// Allow or refuse the call of the mutating automation tool `name` (one of
/// [`MUTATIONS`]) before it reaches the shared handler.
pub(crate) async fn authorize(
    state: &AppState,
    ctx: &ToolContext,
    call_id: &str,
    name: &str,
    args: &Map<String, Value>,
) -> Result<(), ToolError> {
    ensure_may_mutate(state, ctx)?;
    if ctx.permission_mode != PermissionMode::Ask {
        return Ok(());
    }
    let tool_name = format!("{}{name}", crate::native_mcp::PREFIX);
    let now = Utc::now();
    let (summary, detail, path) = match name {
        "create_automation" => {
            let patch = automations::parse_patch(args, true, &[]).map_err(exec_err)?;
            let (record, _) = automations::build_new(state, patch, now).map_err(exec_err)?;
            let detail = describe_record(state, "Create automation", &record, &[]);
            (format!("create automation \"{}\"", record.name), detail, project_path(state, &record))
        }
        "update_automation" => {
            let id = require_id(args)?;
            let patch = automations::parse_patch(args, true, &["id"]).map_err(exec_err)?;
            let existing = automations::get(state, &id).map_err(exec_err)?;
            let (merged, _) = automations::merge(state, &existing, patch, now).map_err(exec_err)?;
            let detail = describe_record(state, "Update automation", &merged, &changed_fields(args));
            (format!("update automation \"{}\"", existing.name), detail, project_path(state, &merged))
        }
        _ => {
            let existing = automations::get(state, &require_id(args)?).map_err(exec_err)?;
            let (verb, heading) = if name == "delete_automation" {
                ("delete", "Delete automation (produced sessions are kept)")
            } else {
                ("run", "Run automation now (starts a new session)")
            };
            let detail = describe_record(state, heading, &existing, &[]);
            (format!("{verb} automation \"{}\"", existing.name), detail, project_path(state, &existing))
        }
    };
    approve(ctx, call_id, &tool_name, args, summary, detail, path).await
}

/// In Ask mode, changing a bot's mailbox is approved like an automation: it
/// lets others send the bot messages. Who may not do it at all is checked by
/// `mailbox::apply_from_tool`.
pub(crate) async fn authorize_mailbox(
    ctx: &ToolContext,
    call_id: &str,
    args: &Map<String, Value>,
) -> Result<(), ToolError> {
    if ctx.permission_mode != PermissionMode::Ask {
        return Ok(());
    }
    let tool_name = format!("{}bot_update", crate::native_mcp::PREFIX);
    let detail = format!("Change the agent mailbox: {}", args["mailbox"]);
    approve(ctx, call_id, &tool_name, args, "change the agent mailbox".into(), detail, None).await
}

fn project_path(state: &AppState, record: &AutomationRecord) -> Option<String> {
    state.db.get_project_by_id(&record.project_id).ok().flatten().map(|p| p.path)
}

#[cfg(test)]
#[path = "automation_approval_tests.rs"]
mod tests;
