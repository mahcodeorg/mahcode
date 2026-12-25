//! mahcode's own MCP tools, built into native (API provider) sessions.
//!
//! The same catalog and handlers as `POST /api/mcp`, run in process with the
//! invoking session as caller, under the names an imported `local-mahcode`
//! server would have had (`mcp__local-mahcode__<tool>`). No subprocess, no
//! HTTP and no shared lock: a waiting call never blocks another one, and a
//! cancelled turn drops it.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use mahcode_core::tool::{AsyncTool, BoxFuture, ToolContext, ToolError, ToolRegistry};
use mahcode_core::{PermissionMode, SessionId, ToolResult};
use serde_json::{Map, Value, json};

use crate::AppState;
use crate::mcp::{ERR_INTERNAL_ERROR, MethodError};
use crate::mcp_client::McpServerStatus;

#[path = "native_mcp_brief.rs"]
mod brief;

/// Server name the tools are exposed under.
pub(crate) const SERVER: &str = "local-mahcode";
/// Prefix of every built-in tool name.
pub(crate) const PREFIX: &str = "mcp__local-mahcode__";

/// Catalog entries that make no sense for a model: the permission broker of
/// external engines and the operator debugging tools.
fn excluded(name: &str) -> bool {
    name == "permission_prompt" || name.starts_with("debug_")
}

struct NativeTool {
    state: AppState,
    name: String,
    remote: String,
    description: String,
    parameters: Value,
}

/// The built-in tools, per the current settings (memory may be switched off).
pub(crate) fn tools(state: &AppState) -> Vec<Arc<dyn AsyncTool>> {
    tools_for(state, None)
}

/// [`tools`] as `caller` sees them (see `bot_catalog`).
fn tools_for(state: &AppState, caller: Option<SessionId>) -> Vec<Arc<dyn AsyncTool>> {
    let bot = crate::bot_wait::bot_caller(state, caller).is_some();
    let policy = caller.and_then(|id| crate::personal::policy_for(&state.db, id));
    let catalog = crate::mcp::handle_tools_list(state);
    let mut entries = catalog["tools"].as_array().cloned().unwrap_or_default();
    if policy.is_some() {
        crate::telegram::tool::adapt_for_personal(&mut entries);
    }
    crate::personal::messages::tool::add_to(state, caller, &mut entries);
    crate::personal::skills::tool::add_to(state, caller, &mut entries);
    entries
        .into_iter()
        .filter_map(|entry| {
            let remote = entry["name"].as_str().filter(|n| !excluded(n))?.to_string();
            if bot && crate::bot_catalog::hidden(&remote)
                || remote == crate::telegram::tool::NAME
                    && !crate::telegram::tool::listed_for(state, caller)
                || policy.as_ref().is_some_and(|p| !crate::personal::guard::offers(p, &remote))
            {
                return None;
            }
            let mut parameters = entry["inputSchema"].clone();
            let mut description = entry["description"].as_str().unwrap_or_default().to_string();
            brief::shorten(&remote, &mut description, &mut parameters);
            if bot {
                crate::bot_catalog::adapt(&remote, &mut description, &mut parameters);
            }
            if remote == "create_automation" {
                optional_project(&mut parameters);
            }
            Some(Arc::new(NativeTool {
                state: state.clone(),
                name: format!("{PREFIX}{remote}"),
                description,
                parameters,
                remote,
            }) as Arc<dyn AsyncTool>)
        })
        .collect()
}

/// Register the built-in tools of `caller`'s session.
pub(crate) fn register(registry: &mut ToolRegistry, state: &AppState, caller: Option<SessionId>) {
    for tool in tools_for(state, caller) {
        registry.register(tool);
    }
}

/// The MCP status row of the built-in server.
pub(crate) fn status(state: &AppState) -> McpServerStatus {
    McpServerStatus {
        name: SERVER.into(),
        source: "built in".into(),
        status: format!("connected; discovered {} tools", tools(state).len()),
    }
}

/// `project_id` defaults to the calling session's project, so the schema must
/// not require it.
fn optional_project(parameters: &mut Value) {
    if let Some(required) = parameters["required"].as_array_mut() {
        required.retain(|key| key != "project_id");
    }
    parameters["properties"]["project_id"]["description"] =
        json!("Project id the produced sessions run in (defaults to the current project).");
}

fn present(args: &Map<String, Value>, key: &str) -> bool {
    args.get(key).is_some_and(|v| !v.is_null() && v.as_str() != Some(""))
}

/// Fill in what the caller's session already determines.
fn apply_caller_defaults(state: &AppState, name: &str, args: &mut Map<String, Value>, caller: SessionId) {
    let project_id = || state.db.get_session(&caller).ok().flatten().map(|s| s.project_id);
    match name {
        "create_automation" if !present(args, "project_id") && !present(args, "target_bot_id") => {
            if let Some(id) = project_id() {
                args.insert("project_id".into(), id.into());
            }
        }
        "memory_search" | "memory_remember"
            if !present(args, "session_id") && !present(args, "directory") =>
        {
            args.insert("session_id".into(), caller.to_string().into());
        }
        "create_session" if !present(args, "directory") && !present(args, "parent_session_id") => {
            let path = project_id().and_then(|id| state.db.get_project_by_id(&id).ok().flatten());
            if let Some(project) = path {
                args.insert("directory".into(), project.path.into());
            }
        }
        _ => {}
    }
}

fn internal(error: impl std::fmt::Display) -> MethodError {
    (ERR_INTERNAL_ERROR, error.to_string(), None)
}

/// A session created from here must not be less restricted than its creator:
/// it keeps the automation origin and a stricter permission mode.
fn inherit_restrictions(
    state: &AppState,
    ctx: &ToolContext,
    created: SessionId,
) -> Result<(), MethodError> {
    let caller = state.db.get_session(&ctx.session_id).map_err(internal)?;
    if let Some(automation) = caller.and_then(|s| s.automation_id) {
        state.db.set_session_automation(&created, &automation).map_err(internal)?;
    }
    let default = state.db.get_default_permission_mode().unwrap_or(PermissionMode::FullAccess);
    let mode = default.restrict(ctx.permission_mode);
    if mode != default {
        state.db.set_session_permission_mode(&created, Some(mode)).map_err(internal)?;
    }
    Ok(())
}

async fn cancelled(flag: Arc<AtomicBool>) {
    while !flag.load(Ordering::Relaxed) {
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
}

impl NativeTool {
    async fn authorize(
        &self,
        ctx: &ToolContext,
        call_id: &str,
        args: &Map<String, Value>,
    ) -> Result<(), ToolError> {
        if crate::automation_approval::MUTATIONS.contains(&self.remote.as_str()) {
            return crate::automation_approval::authorize(&self.state, ctx, call_id, &self.remote, args)
                .await;
        }
        if self.remote == "bot_update" && args.contains_key("mailbox") {
            return crate::automation_approval::authorize_mailbox(ctx, call_id, args).await;
        }
        if self.remote == "memory_remember" {
            let session = self
                .state
                .db
                .get_session(&ctx.session_id)
                .map_err(|e| ToolError::Internal(e.to_string()))?;
            if session.is_some_and(|s| s.automation_id.is_some()) {
                return Err(ToolError::ExecutionFailed(
                    "sessions started by an automation cannot remember or forget memories".into(),
                ));
            }
        }
        Ok(())
    }

    async fn run(&self, ctx: &ToolContext, args: Map<String, Value>) -> Result<Value, ToolError> {
        let state = &self.state;
        if self.remote == "create_session" {
            let created = crate::mcp_send_message::create_session_configured(
                state,
                &args,
                Some(ctx.session_id),
                |new| inherit_restrictions(state, ctx, new),
            )
            .await;
            return Ok(match created {
                Ok(value) => crate::mcp::to_call_tool_result(value),
                Err((_, message, _)) => crate::mcp::to_call_tool_error(message),
            });
        }
        crate::mcp::call_tool(state, &self.remote, args, ctx.session_id)
            .await
            .map_err(|(_, message, _)| ToolError::ExecutionFailed(message))
    }
}

impl AsyncTool for NativeTool {
    fn name(&self) -> &str {
        &self.name
    }

    fn description(&self) -> &str {
        &self.description
    }

    fn parameters_schema(&self) -> Value {
        self.parameters.clone()
    }

    fn execute<'a>(
        &'a self,
        ctx: &'a ToolContext,
        call_id: &'a str,
        params: Value,
    ) -> BoxFuture<'a, Result<ToolResult, ToolError>> {
        Box::pin(async move {
            if ctx.is_cancelled() {
                return Err(ToolError::Cancelled);
            }
            let mut args = match params {
                Value::Object(map) => map,
                Value::Null => Map::new(),
                _ => {
                    return Err(ToolError::InvalidArguments("arguments must be an object".into()));
                }
            };
            apply_caller_defaults(&self.state, &self.remote, &mut args, ctx.session_id);
            crate::personal::guard::check(&self.state, Some(ctx.session_id), &self.remote, &mut args)
                .map_err(ToolError::ExecutionFailed)?;
            let work = async {
                self.authorize(ctx, call_id, &args).await?;
                self.run(ctx, args).await
            };
            let output = tokio::select! {
                biased;
                () = cancelled(Arc::clone(&ctx.cancellation_flag)) => return Err(ToolError::Cancelled),
                output = work => output?,
            };
            Ok(ToolResult {
                call_id: call_id.to_string(),
                output: crate::mcp_client::tool_output(&output),
                is_error: output["isError"].as_bool().unwrap_or(false),
                images: crate::mcp_client::tool_images(&output),
            })
        })
    }
}

#[cfg(test)]
#[path = "native_mcp_tests.rs"]
mod tests;
