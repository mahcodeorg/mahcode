//! Shorter wording for the built-in tools whose schemas every native request
//! carries. Only the descriptions differ from the shared catalog, which
//! external engines keep as it is; names, types and required keys never do.

use serde_json::Value;

/// `(tool, property, text)`; an empty property is the tool's description.
pub(super) const BRIEF: &[(&str, &str, &str)] = &[
    ("create_session", "", "Create a mahcode session for an agent turn, optionally in a new or existing workspace (git worktree)."),
    ("create_session", "directory", "Workspace root (defaults to the current project)."),
    ("create_session", "title", "Session title."),
    ("create_session", "model", "Model id, with any effort after `#` (`claude-code/sonnet#medium`); `get_models` lists ids."),
    ("create_session", "agent", "Agent profile (default Code)."),
    ("create_session", "prompt", "Initial task, sent as its first message."),
    ("create_session", "parent_session_id", "Your mahcode session id: lists the new session in your overview; hidden then defaults to true and ttl_seconds to 86400."),
    ("create_session", "hidden", "Hide from the sidebar and workspace lists. Pass false to keep an attached session visible in its worktree row."),
    ("create_session", "workspace", "\"current\" (default), \"new\" (fresh managed git worktree named after the title) or {\"id\": \"<workspace id>\"}."),
    ("create_session", "ttl_seconds", "Delete after this many seconds of inactivity; null keeps it forever."),
    ("create_session", "browser", "Lock the session to one connected browser; give pid, browser_pid or user_data_dir."),
    ("send_message", "", "Send a message to a session. An idle one starts a turn; into a busy one the message is injected at its next step (`delivery` says what happened). Set wait=true or call wait_for_session to wait; never poll."),
    ("send_message", "session_id", "Target session UUID."),
    ("send_message", "content", "Message text."),
    ("send_message", "model", "Model override for a newly started turn (`provider/model#effort`)."),
    ("send_message", "mode", "auto (default): steer a running turn, else start one. steer: only a running turn, else error. queue: always a new turn after the current one."),
    ("send_message", "wait", "Block until the turn finishes or asks a question."),
    ("send_message", "stream", "Stream session events while waiting."),
    ("send_message", "include_thinking", "Include thinking in the stream."),
    ("send_message", "timeout_ms", "Wait limit (default 60000, max 600000)."),
    ("send_message", "timeout_seconds", "Wait limit (default 60, max 600)."),
    ("create_automation", "", "Schedule a prompt: each firing starts a new session in the project, or with target_bot_id messages that Project Bot's chat."),
    ("create_automation", "schedule", "{\"type\":\"cron\",\"expr\":\"*/30 9-16 * * 1-5\",\"timezone\":\"Europe/Helsinki\"} (5 fields or @daily etc.; timezone defaults to local), {\"type\":\"interval\",\"every_seconds\":7200} (>=300, optional start_at) or {\"type\":\"once\",\"at\":\"2026-12-01T09:00:00+02:00\"}. cron/interval take optional active_from/active_until. Use once for anything that happens once; it is removed automatically after it runs. preview_schedule checks one."),
    ("create_automation", "model", "`provider/model#effort`; null uses the default."),
    ("create_automation", "session_ttl_seconds", "Delete produced sessions after this much inactivity; null keeps them."),
    ("create_automation", "overlap", "skip (default) while the last run is busy, or allow."),
    ("create_automation", "catch_up", "After downtime: skip (default) or run_once."),
    ("create_automation", "target_bot_id", "Project Bot to ping instead of creating a session."),
];

pub(super) fn shorten(tool: &str, description: &mut String, parameters: &mut Value) {
    for (_, property, text) in BRIEF.iter().filter(|(name, ..)| *name == tool) {
        if property.is_empty() {
            *description = (*text).to_string();
        } else if let Some(target) = parameters["properties"]
            .get_mut(*property)
            .and_then(Value::as_object_mut)
        {
            target.insert("description".into(), (*text).into());
        }
    }
}
