//! Restrictions on mahcode's own API-provider loop: the tools a restricted
//! session holds, and where its file tools may go.

use std::sync::Arc;

use mahcode_core::tool::{
    AsyncTool, BoxFuture, PermissionDecision, PermissionRequest, ToolContext, ToolError,
    ToolPermissionService, ToolRegistry,
};
use mahcode_core::ToolResult;
use serde_json::Value;

use super::guard;
use super::permissions::Permission;
use super::policy::Policy;

const FILE_TOOLS: [&str; 6] = ["read", "write", "edit", "patch", "glob", "grep"];

/// Whether a restricted session holds the tool called `name`.
/// Anything not listed here is off.
pub(crate) fn offers(policy: &Policy, name: &str) -> bool {
    if let Some(remote) = name.strip_prefix(crate::native_mcp::PREFIX) {
        return guard::offers(policy, remote);
    }
    let permission = match name {
        "todo" | "question" => return true,
        _ if FILE_TOOLS.contains(&name) => Permission::Files,
        "shell" | "process_output" | "process_list" | "process_kill" => Permission::Commands,
        "web_search" | "web_fetch" => Permission::Web,
        _ if name.starts_with("browser_") => Permission::Browser,
        // Skills are read from outside the folder.
        "skill" => Permission::FilesElsewhere,
        // Lists and forgets memories of every project.
        "memory" => Permission::Mahcode,
        "mcp_status" => Permission::Mcp,
        _ if name.starts_with("mcp__") => Permission::Mcp,
        _ => return false,
    };
    policy.allows(permission)
}

/// Approves what the switches already allow, so no prompt interrupts.
struct Allow;

impl ToolPermissionService for Allow {
    fn request_permission<'a>(
        &'a self,
        _request: PermissionRequest,
        _cancellation_flag: Arc<std::sync::atomic::AtomicBool>,
    ) -> BoxFuture<'a, Result<PermissionDecision, ToolError>> {
        Box::pin(async { Ok(PermissionDecision::AllowOnce) })
    }
}

/// A file tool that stays in the folder unless files elsewhere are on.
struct FileTool {
    inner: Arc<dyn AsyncTool>,
    elsewhere: bool,
}

impl AsyncTool for FileTool {
    fn name(&self) -> &str {
        self.inner.name()
    }

    fn description(&self) -> &str {
        self.inner.description()
    }

    fn parameters_schema(&self) -> Value {
        self.inner.parameters_schema()
    }

    fn execute<'a>(
        &'a self,
        ctx: &'a ToolContext,
        call_id: &'a str,
        params: Value,
    ) -> BoxFuture<'a, Result<ToolResult, ToolError>> {
        Box::pin(async move {
            let mut ctx = ctx.clone();
            ctx.permission_service = if self.elsewhere { Some(Arc::new(Allow)) } else { None };
            match self.inner.execute(&ctx, call_id, params).await {
                Err(ToolError::PermissionRequired { canonical_path, .. }) => {
                    Err(ToolError::ExecutionFailed(format!(
                        "{canonical_path} is outside this bot's folder, and \"{}\" is switched off.",
                        Permission::FilesElsewhere.label()
                    )))
                }
                other => other,
            }
        })
    }
}

/// Cut `tools` down to what `policy` allows, including tools loaded later.
pub(crate) fn restrict(tools: &mut ToolRegistry, policy: &Policy) {
    let names: Vec<String> = tools.list().iter().map(|t| t.name().to_string()).collect();
    for name in names {
        if !offers(policy, &name) {
            tools.remove(&name);
        } else if FILE_TOOLS.contains(&name.as_str())
            && let Some(inner) = tools.remove(&name)
        {
            tools.register(Arc::new(FileTool {
                inner,
                elsewhere: policy.allows(Permission::FilesElsewhere),
            }));
        }
    }
    // Tools found during the turn come from external MCP servers only.
    if !policy.allows(Permission::Mcp)
        && let Some(mut settings) = tools.on_demand().cloned()
    {
        settings.source = None;
        tools.set_on_demand(settings);
    }
}
