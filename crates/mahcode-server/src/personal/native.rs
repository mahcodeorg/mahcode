//! Restrictions on mahcode's own API-provider loop: the tools a restricted
//! session holds, and where its file tools may go.

use std::sync::Arc;

use mahcode_core::tool::{
    AsyncTool, BoxFuture, PermissionDecision, PermissionRequest, ToolContext, ToolError,
    ToolPermissionService, ToolRegistry,
};
use mahcode_core::ToolResult;
use serde_json::Value;

use crate::AppState;

use super::guard;
use super::lock::blocks::BlockLog;
#[cfg(all(unix, feature = "browser"))]
use super::lock::browser::{BridgeTabs, LockedBrowserTool};
use super::lock::tools::{Lock, LockedFileTool, LockedShellTool};
use super::lock::web::LockedFetchTool;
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
        "request_access" => {
            return policy.locked() && policy.bot_turn.is_none() && policy.allows(Permission::Files);
        }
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

/// A file tool of an unlocked bot: anywhere, without asking.
struct FileTool {
    inner: Arc<dyn AsyncTool>,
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
            ctx.permission_service = Some(Arc::new(Allow));
            self.inner.execute(&ctx, call_id, params).await
        })
    }
}

/// `question` in a turn that answers another bot.
struct NoQuestion {
    inner: Arc<dyn AsyncTool>,
}

impl AsyncTool for NoQuestion {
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
        _ctx: &'a ToolContext,
        _call_id: &'a str,
        _params: Value,
    ) -> BoxFuture<'a, Result<ToolResult, ToolError>> {
        Box::pin(async {
            Err(ToolError::ExecutionFailed(
                "Not while answering another bot. Ask your person with `tell_person`; they answer in a later message.".into(),
            ))
        })
    }
}

/// Put the lock around the tool called `name`, when it needs one.
fn confine(state: &AppState, lock: &Lock, name: &str, inner: Arc<dyn AsyncTool>) -> Arc<dyn AsyncTool> {
    if FILE_TOOLS.contains(&name) {
        return Arc::new(LockedFileTool { inner, lock: lock.clone() });
    }
    if name == "shell" {
        return Arc::new(LockedShellTool { inner, lock: lock.clone() });
    }
    if name == "web_fetch" {
        return Arc::new(LockedFetchTool { log: lock.log.clone() });
    }
    #[cfg(all(unix, feature = "browser"))]
    if name.starts_with("browser_") {
        let bridge = crate::browser_pin::current_bridge();
        return Arc::new(LockedBrowserTool {
            inner,
            tabs: Arc::new(BridgeTabs(bridge)),
            staging: lock.log.staging(),
            lock: lock.clone(),
        });
    }
    let _ = state;
    inner
}

/// Cut `tools` down to what `policy` allows, including tools loaded later.
/// The one gate between a restricted session and the tools of the API loop.
pub(crate) fn restrict(tools: &mut ToolRegistry, policy: &Policy, state: &AppState) {
    let lock = policy.locked().then(|| Lock {
        folder: policy.folder.clone(),
        log: BlockLog::new(state, &policy.bot_id),
        bot_turn: policy.bot_turn.is_some(),
    });
    let names: Vec<String> = tools.list().iter().map(|t| t.name().to_string()).collect();
    for name in names {
        let refused = !offers(policy, &name)
            || lock.is_some() && crate::personal::lock::browser::withheld(&name);
        if refused {
            tools.remove(&name);
        } else if let Some(lock) = &lock {
            if let Some(inner) = tools.remove(&name) {
                tools.register(confine(state, lock, &name, inner));
            }
        } else if FILE_TOOLS.contains(&name.as_str())
            && let Some(inner) = tools.remove(&name)
        {
            tools.register(Arc::new(FileTool { inner }));
        }
    }
    // A question would block the chat, and this turn's answer reaches nobody.
    // The tool stays listed so the prompt cache holds.
    if policy.bot_turn.is_some()
        && let Some(inner) = tools.remove("question")
    {
        tools.register(Arc::new(NoQuestion { inner }));
    }
    // Tools found during the turn come from external MCP servers only.
    if !policy.allows(Permission::Mcp)
        && let Some(mut settings) = tools.on_demand().cloned()
    {
        settings.source = None;
        tools.set_on_demand(settings);
    }
}
