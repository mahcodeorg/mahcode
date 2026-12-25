//! The tool list a Project Bot gets. A bot is woken (see `bot_wait`), so it has
//! no wait tools or wait options and reads no advice about waiting; everyone
//! else gets the shared catalog. One place, applied to the native tools and to
//! `tools/list` alike.

use mahcode_core::SessionId;
use serde_json::{Value, json};

use crate::routes::AppState;

const HIDDEN: [&str; 2] = ["wait_for_session", "wait_idle"];
const WAIT_OPTIONS: [&str; 5] =
    ["wait", "stream", "include_thinking", "timeout_ms", "timeout_seconds"];

/// Built-in agent tools a bot does not get: its agents are mahcode sessions.
pub(crate) const BOT_DROPPED_TOOLS: [&str; 9] = [
    "spawn_agent",
    "subagent",
    "agents",
    "child_sessions",
    "inspect_latest_messages",
    "steer_child",
    "interrupt_child",
    "cancel_child",
    "resume_child",
];

/// Whether a bot's list leaves the tool out.
pub(crate) fn hidden(name: &str) -> bool {
    HIDDEN.contains(&name)
}

/// Reword one tool for a bot.
pub(crate) fn adapt(name: &str, description: &mut String, parameters: &mut Value) {
    match name {
        "create_session" => {
            *description = "Create a mahcode session for an agent turn, optionally in a new or existing workspace (git worktree). You get a message here when the session finishes or needs input.".into();
            parameters["properties"]["parent_session_id"]["description"] = json!(
                "Your mahcode session id: lists the new session in your overview; hidden then defaults to true and ttl_seconds to 86400."
            );
        }
        "send_message" => {
            *description = "Send a message to a session. An idle one starts a turn; into a busy one the message is injected at its next step (`delivery` says what happened). You get a message here when a session you created finishes or needs input.".into();
            if let Some(properties) = parameters["properties"].as_object_mut() {
                for option in WAIT_OPTIONS {
                    properties.remove(option);
                }
            }
        }
        "get_session_status" => {
            *description =
                "One-off look at a session's status and latest result.".into();
        }
        _ => {}
    }
}

/// `tools/list` for `caller`.
pub(crate) fn tools_list_for(state: &AppState, caller: Option<SessionId>) -> Value {
    let mut list = crate::mcp::handle_tools_list(state);
    if !crate::telegram::tool::listed_for(state, caller)
        && let Some(tools) = list["tools"].as_array_mut()
    {
        tools.retain(|tool| tool["name"] != crate::telegram::tool::NAME);
    }
    if let Some(policy) = caller.and_then(|id| crate::personal::policy_for(&state.db, id))
        && let Some(tools) = list["tools"].as_array_mut()
    {
        tools.retain(|tool| {
            tool["name"].as_str().is_some_and(|name| crate::personal::guard::offers(&policy, name))
        });
        crate::telegram::tool::adapt_for_personal(tools);
    }
    if let Some(tools) = list["tools"].as_array_mut() {
        crate::personal::messages::tool::add_to(state, caller, tools);
        crate::personal::skills::tool::add_to(state, caller, tools);
    }
    if crate::bot_wait::bot_caller(state, caller).is_none() {
        return list;
    }
    if let Some(tools) = list["tools"].as_array_mut() {
        tools.retain(|tool| !tool["name"].as_str().is_some_and(hidden));
        for tool in tools {
            let name = tool["name"].as_str().unwrap_or_default().to_string();
            let mut description = tool["description"].as_str().unwrap_or_default().to_string();
            adapt(&name, &mut description, &mut tool["inputSchema"]);
            tool["description"] = description.into();
        }
    }
    list
}
