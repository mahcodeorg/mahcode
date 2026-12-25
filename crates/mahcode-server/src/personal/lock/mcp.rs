//! The locked tools served over `/api/mcp`, for Claude Code.
//!
//! Its own file, command and fetch tools run beside the daemon with the
//! owner's rights, so a locked session has none of them and gets these.

use std::sync::Arc;

use mahcode_core::tool::{ToolContext, ToolRegistry};
use mahcode_core::{MessageId, PermissionMode, SessionId};
use serde_json::{Value, json};

use crate::AppState;
use crate::personal::{native, policy_for, policy::Policy};

/// The locked tools `policy` allows, as the API loop holds them.
pub(crate) fn registry(state: &AppState, policy: &Policy) -> ToolRegistry {
    let mut tools = ToolRegistry::new();
    tools.register(Arc::new(mahcode_tools::read::ReadTool));
    tools.register(Arc::new(mahcode_tools::write::WriteTool));
    tools.register(Arc::new(mahcode_tools::edit::EditTool));
    tools.register(Arc::new(mahcode_tools::patch::PatchTool));
    tools.register(Arc::new(mahcode_tools::glob::GlobTool));
    tools.register(Arc::new(mahcode_tools::grep::GrepTool));
    tools.register(Arc::new(mahcode_tools::shell::ShellTool));
    for tool in mahcode_tools::process_tools() {
        tools.register(tool);
    }
    crate::web_tools::register_web_tools(&mut tools, Arc::clone(&state.web_provider));
    // Claude Code searches with its own tool.
    tools.remove("web_search");
    #[cfg(all(unix, feature = "browser"))]
    mahcode_browser::tools::register_with_bridge(&mut tools, crate::browser_pin::current_bridge());
    native::restrict(&mut tools, policy, state);
    tools
}

/// [`registry`] plus what only the bot's own chat has.
fn tools_of(state: &AppState, policy: &Policy, session_id: Option<SessionId>) -> ToolRegistry {
    let mut tools = registry(state, policy);
    crate::personal::access::tool::register(&mut tools, state, session_id);
    tools
}

fn locked(state: &AppState, session_id: Option<SessionId>) -> Option<(SessionId, Policy)> {
    let session_id = session_id?;
    let policy = policy_for(&state.db, session_id)?;
    policy.locked().then_some((session_id, policy))
}

/// MCP `tools/list` entries of a locked session; empty for any other.
pub(crate) fn schemas(state: &AppState, session_id: Option<SessionId>) -> Vec<Value> {
    let Some((_, policy)) = locked(state, session_id) else {
        return Vec::new();
    };
    tools_of(state, &policy, session_id)
        .list()
        .iter()
        .map(|tool| {
            json!({
                "name": tool.name(),
                "description": tool.description(),
                "inputSchema": tool.parameters_schema(),
            })
        })
        .collect()
}

/// Run `name` for a locked session; `None` when it is not one of these.
pub(crate) async fn call(
    state: &AppState,
    session_id: Option<SessionId>,
    name: &str,
    arguments: Value,
) -> Option<Value> {
    let (session_id, policy) = locked(state, session_id)?;
    let tool = tools_of(state, &policy, Some(session_id)).get(name)?;
    let mut ctx = ToolContext::new(session_id, MessageId::new(), policy.folder.clone())
        .with_permission_mode(PermissionMode::FullAccess);
    ctx.process_host = Some(Arc::new(state.processes.clone()));
    let call_id = uuid::Uuid::new_v4().to_string();
    // Dropped with the request (the engine was stopped), a command dies too.
    let result = tool.execute(&ctx, &call_id, arguments).await;
    Some(match result {
        Ok(result) => {
            let mut content = vec![json!({ "type": "text", "text": result.output })];
            content.extend(result.images.iter().map(|image| {
                json!({ "type": "image", "data": image.data, "mimeType": image.media_type })
            }));
            json!({ "content": content, "isError": result.is_error })
        }
        Err(error) => crate::mcp::to_call_tool_error(error.to_string()),
    })
}
