//! Explicit action tools exposed only to watchdog evaluations.

use std::sync::{Arc, Mutex};

use mahcode_core::tool::{AsyncTool, BoxFuture, ToolContext, ToolError};
use mahcode_core::{SessionId, ToolResult};
use serde_json::{Value, json};

/// Action requested by a watchdog evaluation; the coordinator applies it later.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum WatchdogAction {
    /// Queue a non-interrupting follow-up for after the current run.
    SendMessage(String),
    /// Intentionally interrupt current work and steer its next step.
    SteerMessage(String),
    /// Stop processing without adding a message.
    StopSession,
    /// Request compaction at a safe point after evaluation releases locks.
    Compact,
}

/// A queued action keeps the evaluation epoch for stale-action validation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct QueuedWatchdogAction {
    pub session_id: SessionId,
    pub epoch: u64,
    pub action: WatchdogAction,
}

pub(crate) type WatchdogActionQueue = Arc<Mutex<Vec<QueuedWatchdogAction>>>;

/// Construct watchdog-only action tools for one evaluation.
pub(crate) fn watchdog_action_tools(
    queue: WatchdogActionQueue,
    epoch: u64,
) -> Vec<Arc<dyn AsyncTool>> {
    ["send_message", "steer_message", "stop_session", "compact"]
        .into_iter()
        .map(|name| {
            Arc::new(WatchdogActionTool {
                name,
                queue: Arc::clone(&queue),
                epoch,
            }) as Arc<dyn AsyncTool>
        })
        .collect()
}

struct WatchdogActionTool {
    name: &'static str,
    queue: WatchdogActionQueue,
    epoch: u64,
}

impl AsyncTool for WatchdogActionTool {
    fn name(&self) -> &str {
        self.name
    }

    fn description(&self) -> &str {
        match self.name {
            "send_message" => "Queue a watchdog-authored follow-up after the current turn. This does not interrupt active work.",
            "steer_message" => "Intentionally interrupt current work and steer the next step with a watchdog-authored message. Use only when interruption is necessary.",
            "stop_session" => "Request cancellation of the current session work without sending a message. This tool call itself does not restart the session.",
            "compact" => "Queue context compaction for a safe boundary after this watchdog evaluation releases its locks.",
            _ => "Queue a watchdog action.",
        }
    }

    fn parameters_schema(&self) -> Value {
        let message_tool = matches!(self.name, "send_message" | "steer_message");
        if message_tool {
            json!({
                "type":"object",
                "properties":{"message":{"type":"string","minLength":1,"description":"Follow-up text attributed to the watchdog."}},
                "required":["message"]
            })
        } else {
            json!({"type":"object","properties":{},"additionalProperties":false})
        }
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
            let action = match self.name {
                "send_message" => WatchdogAction::SendMessage(parse_message(params)?),
                "steer_message" => WatchdogAction::SteerMessage(parse_message(params)?),
                "stop_session" => WatchdogAction::StopSession,
                "compact" => WatchdogAction::Compact,
                _ => return Err(ToolError::NotFound(self.name.to_string())),
            };
            self.queue
                .lock()
                .map_err(|_| ToolError::ExecutionFailed("watchdog action queue is unavailable".into()))?
                .push(QueuedWatchdogAction {
                    session_id: ctx.session_id,
                    epoch: self.epoch,
                    action,
                });
            Ok(ToolResult {
                call_id: call_id.to_string(),
                output: "Watchdog action queued for coordinator validation.".to_string(),
                is_error: false,
                images: Vec::new(),
            })
        })
    }
}

fn parse_message(params: Value) -> Result<String, ToolError> {
    let message = params
        .get("message")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|message| !message.is_empty())
        .ok_or_else(|| ToolError::InvalidArguments("message must be non-empty".into()))?;
    Ok(message.to_string())
}

#[cfg(test)]
#[path = "watchdog_tools_tests.rs"]
mod tests;
