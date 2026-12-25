//! Execution of an assistant message's tool calls.

use std::sync::{Arc, Mutex};

use futures_util::future::join_all;
use mahcode_core::tool::{ToolContext, ToolError};
use mahcode_core::{Message, SystemEvent, ToolCall, ToolResult};

use super::{CancellationToken, SessionRunner};
use crate::error::AgentError;

const DELEGATE_STOP_GRACE: std::time::Duration = std::time::Duration::from_secs(10);

impl SessionRunner {
    /// Execute every tool call in `assistant_message` while tracking results
    /// in `completed_results`. Turn cancellation aborts in-flight tools
    /// immediately.
    pub(super) async fn execute_tool_calls_tracked(
        &self,
        assistant_message: &Message,
        tool_cancel: &CancellationToken,
        completed_results: Arc<Mutex<Vec<Option<ToolResult>>>>,
    ) -> Result<(), AgentError> {
        if tool_cancel.is_cancelled() {
            return Err(AgentError::Cancelled);
        }

        let message_id = assistant_message.id;
        let workspace_dir = self.context_assembler.workspace_root().to_path_buf();
        let call_count = assistant_message.tool_calls.len();

        // Announce every invocation before any tool starts running.
        for call in &assistant_message.tool_calls {
            let arguments = Some(call.arguments.clone());
            let _ = self.event_bus.publish(SystemEvent::ToolStarted {
                session_id: self.session.id,
                message_id,
                call_id: call.id.clone(),
                tool_name: call.name.clone(),
                arguments,
            });
        }

        let base_ctx = ToolContext {
            session_id: self.session.id,
            message_id,
            workspace_dir,
            cancellation_flag: tool_cancel.flag(),
            permission_service: self.permission_service.as_ref().map(Arc::clone),
            permission_prompt_session_id: self.session.parent_session_id,
            process_host: self.process_host.clone(),
            permission_mode: self.config.permission_mode,
            command_prefix: None,
        };

        let execute_one = |index: usize, call: ToolCall| {
            let ctx = base_ctx.clone();
            let results = Arc::clone(&completed_results);
            async move {
                let run = async {
                    match &self.on_demand {
                        Some(on_demand) => on_demand.execute(&self.tools, &ctx, &call).await,
                        None => self.tools.execute(&ctx, &call).await,
                    }
                };
                tokio::pin!(run);
                let exec_result = tokio::select! {
                    result = &mut run => result,
                    () = tool_cancel.cancelled() => {
                        // A delegated agent stops on the same flag; give it time
                        // to record that before its future is dropped.
                        if matches!(call.name.as_str(), "subagent" | "spawn_agent") {
                            let _ = tokio::time::timeout(DELEGATE_STOP_GRACE, run).await;
                        }
                        return Err(AgentError::Cancelled);
                    }
                };
                let tool_res = match exec_result {
                    Ok(result) => result,
                    Err(ToolError::Cancelled) => return Err(AgentError::Cancelled),
                    Err(error) => ToolResult::error(call.id.clone(), error.to_string()),
                };
                if let Ok(mut lock) = results.lock() {
                    lock[index] = Some(tool_res);
                }
                Ok(())
            }
        };

        if self.config.parallel_tool_execution && call_count > 1 {
            let futures: Vec<_> = assistant_message
                .tool_calls
                .iter()
                .cloned()
                .enumerate()
                .map(|(i, call)| execute_one(i, call))
                .collect();
            // Each call watches the token itself.
            for outcome in join_all(futures).await {
                if let Err(AgentError::Cancelled) = outcome {
                    return Err(AgentError::Cancelled);
                }
            }
        } else {
            for (index, call) in assistant_message.tool_calls.iter().enumerate() {
                if tool_cancel.is_cancelled() {
                    return Err(AgentError::Cancelled);
                }
                execute_one(index, call.clone()).await?;
            }
        }
        Ok(())
    }
}
