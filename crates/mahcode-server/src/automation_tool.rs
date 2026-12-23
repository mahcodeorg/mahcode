//! Native `automations` agent tool: list/get/preview freely; create, update,
//! delete and run only after the user approves the exact change through the
//! permission prompt (capability `automation`, never a persistent grant).
//! Sessions produced by an automation may not change automations at all,
//! so a prompt-injected run cannot replicate itself.

use std::path::PathBuf;

use chrono::Utc;
use mahcode_core::tool::{
    AsyncTool, BoxFuture, PermissionCapability, PermissionDecision, PermissionRequest, ToolContext,
    ToolError,
};
use mahcode_core::ToolResult;
use serde_json::{Map, Value, json};

use crate::AppState;
use crate::automations::{self, AutomationError, AutomationPatch};
use crate::db::automations::{AutomationRecord, ts};

const DESCRIPTION: &str = "Manage automations: scheduled prompts that start a new full-featured session in a project, or, with target_bot_id, message a Project Bot. \
Actions: list (optional project_id), get (id; includes recent runs), preview (schedule; validates and shows the next runs), \
create (name, prompt, schedule; project_id defaults to the current project; optional target_bot_id, enabled, model, agent, session_ttl_seconds, overlap, catch_up), \
update (id + fields to change), delete (id), run (id; run now). create/update/delete/run ask the user to approve. \
Load the `automations` skill for schedule examples.";

const ACTIONS: [&str; 7] = ["list", "get", "preview", "create", "update", "delete", "run"];

/// The `automations` tool bound to the daemon state.
pub(crate) struct AutomationsTool {
    state: AppState,
}

impl AutomationsTool {
    pub(crate) fn new(state: AppState) -> Self {
        Self { state }
    }
}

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
    patch.keys().map(String::as_str).filter(|k| !matches!(*k, "action" | "id")).collect()
}

impl AutomationsTool {
    async fn approve(&self, ctx: &ToolContext, call_id: &str, params: &Value, summary: String, detail: String, project_path: Option<String>) -> Result<(), ToolError> {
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
            tool_name: self.name().to_string(),
            arguments: params.clone(),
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

    fn ensure_may_mutate(&self, ctx: &ToolContext) -> Result<(), ToolError> {
        let session = self.state.db.get_session(&ctx.session_id).map_err(|e| ToolError::Internal(e.to_string()))?;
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

    async fn run(&self, ctx: &ToolContext, call_id: &str, params: Value) -> Result<Value, ToolError> {
        let mut args = params.as_object().cloned().ok_or_else(|| ToolError::InvalidArguments("arguments must be an object".into()))?;
        let action = args.remove("action").and_then(|a| a.as_str().map(str::to_string)).unwrap_or_default();
        if !ACTIONS.contains(&action.as_str()) {
            return Err(ToolError::InvalidArguments(format!("action must be one of {}", ACTIONS.join(", "))));
        }
        let state = &self.state;
        let now = Utc::now();
        match action.as_str() {
            "list" => {
                let project = args.get("project_id").and_then(Value::as_str).filter(|p| !p.is_empty());
                let records = state.db.list_automations(project).map_err(|e| ToolError::Internal(e.to_string()))?;
                return Ok(json!({ "automations": records.iter().map(|r| automations::view(state, r)).collect::<Vec<_>>() }));
            }
            "get" => {
                let record = automations::get(state, &require_id(&args)?).map_err(exec_err)?;
                return Ok(automations::view_with_runs(state, &record, 10));
            }
            "preview" => return Ok(automations::preview(args.get("schedule"), now)),
            _ => {}
        }
        self.ensure_may_mutate(ctx)?;
        match action.as_str() {
            "create" => {
                if !args.contains_key("project_id") {
                    let session = state.db.get_session(&ctx.session_id).ok().flatten();
                    let project = session.map(|s| s.project_id).ok_or_else(|| ToolError::InvalidArguments("project_id is required".into()))?;
                    args.insert("project_id".into(), Value::String(project));
                }
                let patch = automations::parse_patch(&args, true, &[]).map_err(exec_err)?;
                let (record, _) = automations::build_new(state, patch.clone(), now).map_err(exec_err)?;
                let detail = describe_record(state, "Create automation", &record, &[]);
                self.approve(ctx, call_id, &params, format!("create automation \"{}\"", record.name), detail, project_path(state, &record)).await?;
                let created = automations::create(state, patch, Utc::now()).map_err(exec_err)?;
                Ok(automations::view(state, &created))
            }
            "update" => {
                let id = require_id(&args)?;
                let patch: AutomationPatch = automations::parse_patch(&args, true, &["id"]).map_err(exec_err)?;
                let existing = automations::get(state, &id).map_err(exec_err)?;
                let (merged, _) = automations::merge(state, &existing, patch.clone(), now).map_err(exec_err)?;
                let detail = describe_record(state, "Update automation", &merged, &changed_fields(&args));
                self.approve(ctx, call_id, &params, format!("update automation \"{}\"", existing.name), detail, project_path(state, &merged)).await?;
                let updated = automations::update(state, &id, patch, Utc::now()).map_err(exec_err)?;
                Ok(automations::view(state, &updated))
            }
            "delete" => {
                let existing = automations::get(state, &require_id(&args)?).map_err(exec_err)?;
                let detail = describe_record(state, "Delete automation (produced sessions are kept)", &existing, &[]);
                self.approve(ctx, call_id, &params, format!("delete automation \"{}\"", existing.name), detail, project_path(state, &existing)).await?;
                automations::delete(state, &existing.id).map_err(exec_err)?;
                Ok(json!({ "deleted": true, "id": existing.id, "name": existing.name }))
            }
            _ => {
                let existing = automations::get(state, &require_id(&args)?).map_err(exec_err)?;
                let detail = describe_record(state, "Run automation now (starts a new session)", &existing, &[]);
                self.approve(ctx, call_id, &params, format!("run automation \"{}\"", existing.name), detail, project_path(state, &existing)).await?;
                let run = crate::automation_runner::run_now(state, &existing.id, Utc::now()).map_err(exec_err)?;
                Ok(json!({ "run": automations::run_view(&run) }))
            }
        }
    }
}

fn project_path(state: &AppState, record: &AutomationRecord) -> Option<String> {
    state.db.get_project_by_id(&record.project_id).ok().flatten().map(|p| p.path)
}

impl AsyncTool for AutomationsTool {
    fn name(&self) -> &str {
        "automations"
    }

    fn description(&self) -> &str {
        DESCRIPTION
    }

    fn parameters_schema(&self) -> Value {
        let mut properties = crate::mcp_automation_tools::input_properties();
        properties["action"] = json!({ "type": "string", "enum": ACTIONS, "description": "Operation to perform." });
        properties["id"] = json!({ "type": "string", "description": "Automation id (get/update/delete/run)." });
        properties["project_id"] = json!({ "type": "string", "description": "Project id: list filter, or create target (defaults to the current project)." });
        json!({ "type": "object", "properties": properties, "required": ["action"] })
    }

    fn execute<'a>(&'a self, ctx: &'a ToolContext, call_id: &'a str, params: Value) -> BoxFuture<'a, Result<ToolResult, ToolError>> {
        Box::pin(async move {
            let value = self.run(ctx, call_id, params).await?;
            Ok(ToolResult {
                call_id: call_id.to_string(),
                output: serde_json::to_string_pretty(&value).unwrap_or_else(|_| value.to_string()),
                is_error: false,
                images: Vec::new(),
            })
        })
    }
}

#[cfg(test)]
#[path = "automation_tool_tests.rs"]
mod tests;
