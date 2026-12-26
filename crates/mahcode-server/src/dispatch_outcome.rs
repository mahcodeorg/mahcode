//! Small helpers around how a turn ends and what it reports.

use std::sync::Arc;

use mahcode_core::{EventBus, SessionId, SessionStatus, SystemEvent};

use crate::AppState;

/// The `mcp_status` tool of spawned subagents.
pub(super) fn child_status_tool(
    state: &AppState,
    statuses: &[crate::mcp_client::McpServerStatus],
    builtin: bool,
) -> Arc<dyn mahcode_core::tool::AsyncTool> {
    let mut statuses = statuses.to_vec();
    if builtin {
        statuses.insert(0, crate::native_mcp::status(state));
    }
    crate::mcp_client::status_tool(statuses)
}

pub(super) fn fault_turn(state: &AppState, session_id: SessionId, message: String) {
    let _ = state.db.finish_session_run_with_error(&session_id, SessionStatus::Faulted, "failed", Some(&message));
    let _ = state.event_bus.publish(SystemEvent::SessionStatusChanged {
        session_id,
        status: SessionStatus::Faulted,
    });
    crate::bot_quota_resume::spawn_check_for_session(state, session_id);
    publish_error(&state.event_bus, session_id, message);
}

/// Say what to do when a free Kilo model is gone: the gateway's own 404 does not.
pub(super) fn explain(model: &str, error: String) -> String {
    if model.starts_with("kilo/") && model.ends_with(":free") && error.contains("404") {
        return format!("The free model {model} isn't answering on Kilo. Choose another model. ({error})");
    }
    error
}

/// Best-effort publication of an error event for `session_id`.
pub(crate) fn publish_error(bus: &EventBus, session_id: SessionId, message: String) {
    let _ = bus.publish(SystemEvent::ErrorOccurred {
        session_id: Some(session_id),
        message,
    });
}

#[cfg(test)]
mod tests {
    use super::explain;

    #[test]
    fn a_retired_free_model_says_what_to_do() {
        let gone = explain("kilo/nvidia/gone:free", "404 Not Found".into());
        assert!(gone.contains("Choose another model") && gone.contains("404"));
        assert_eq!(explain("openai/x", "404 Not Found".into()), "404 Not Found");
        assert_eq!(explain("kilo/nvidia/a:free", "429".into()), "429");
    }
}
