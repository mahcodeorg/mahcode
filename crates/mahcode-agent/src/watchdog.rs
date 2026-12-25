//! Reusable model evaluator for project-scoped session watchdogs.

use std::path::PathBuf;
use std::sync::Arc;

use mahcode_core::tool::{ToolContext, ToolError, ToolRegistry};
use mahcode_core::{Message, SessionId};
use mahcode_provider::{CompletionRequest, LlmProvider};

use crate::error::AgentError;
use crate::retry::RetryPolicy;
use crate::runner::CancellationToken;
use crate::utility::{ReplyRequirement, UtilityCall, UtilityError, UtilityEvent};
use crate::utility_queue::Urgency;
use crate::watchdog_config::{WatchdogMode, WatchdogSettings};

/// Longest silence tolerated from the watchdog model.
const WATCHDOG_IDLE_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(90);

pub type WatchdogThinkingCallback = Arc<dyn Fn(&str) + Send + Sync>;

/// Inputs required for one watchdog evaluation.
pub struct WatchdogEvaluationRequest<'a> {
    /// Target session.
    pub session_id: SessionId,
    /// Provider-qualified model ID.
    pub model: &'a str,
    /// Parsed project policy.
    pub settings: &'a WatchdogSettings,
    /// Periodic or stopped-session evaluation mode.
    pub mode: WatchdogMode,
    /// Current activity description supplied by the coordinator.
    pub activity: &'a str,
    /// Bounded transcript snapshot with stored thinking removed.
    pub transcript_snapshot: Message,
    /// Cancellation token owned by the coordinator.
    pub cancel_token: CancellationToken,
    /// Optional streaming callback for reasoning deltas.
    pub on_thinking: Option<WatchdogThinkingCallback>,
}

/// Outcome of one watchdog model evaluation.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WatchdogEvaluation {
    /// Number of tool actions requested and executed by the evaluator.
    pub actions_taken: usize,
    /// Model reasoning, if exposed by the provider.
    pub thinking: Option<String>,
}

#[cfg(test)]
#[path = "watchdog_tests.rs"]
mod tests;

/// Runs watchdog prompts using an explicitly supplied internal tool registry.
pub struct WatchdogEvaluator {
    provider: Arc<dyn LlmProvider>,
    tools: ToolRegistry,
    workspace_root: PathBuf,
    retry: RetryPolicy,
}

impl WatchdogEvaluator {
    /// Construct an evaluator for one workspace.
    pub fn new(
        provider: Arc<dyn LlmProvider>,
        tools: ToolRegistry,
        workspace_root: impl Into<PathBuf>,
    ) -> Self {
        Self {
            provider,
            tools,
            workspace_root: workspace_root.into(),
            retry: RetryPolicy::default(),
        }
    }

    pub fn with_retry_policy(mut self, retry: RetryPolicy) -> Self {
        self.retry = retry;
        self
    }

    /// Evaluate a bounded transcript snapshot and execute only the supplied tools.
    ///
    /// The caller owns scheduling, cancellation epochs, quiescence validation,
    /// and action side effects. Cancelling `cancel_token` stops the stream or
    /// prevents the next tool call from running.
    pub async fn evaluate(
        &self,
        request: WatchdogEvaluationRequest<'_>,
    ) -> Result<WatchdogEvaluation, AgentError> {
        let WatchdogEvaluationRequest {
            session_id,
            model,
            settings,
            mode,
            activity,
            transcript_snapshot,
            cancel_token,
            on_thinking,
        } = request;
        if cancel_token.is_cancelled() {
            return Err(AgentError::Cancelled);
        }
        let system = Message::system(
            session_id,
            settings.system_prompt(mode, activity),
        );
        let mut request = CompletionRequest::new(
            model.to_string(),
            vec![system, transcript_snapshot],
        )
        .with_tools(self.tools.definitions());
        let mut evaluation = WatchdogEvaluation::default();

        loop {
            if cancel_token.is_cancelled() {
                return Err(AgentError::Cancelled);
            }
            // After its tools ran, a model with nothing to add is done.
            let require = if evaluation.actions_taken == 0 {
                ReplyRequirement::AnyOutput
            } else {
                ReplyRequirement::Nothing
            };
            let assistant = UtilityCall::from_request(Arc::clone(&self.provider), request.clone())
                // Supervision: nobody waits, so it stays in the background.
                .urgency(Urgency::background())
                .retry(self.retry)
                .idle_timeout(WATCHDOG_IDLE_TIMEOUT)
                .require(require)
                .cancel(cancel_token.clone())
                .run(|event| {
                    let Some(cb) = on_thinking.as_ref() else {
                        return;
                    };
                    match event {
                        UtilityEvent::Thinking(delta) => cb(delta),
                        UtilityEvent::Retrying(notice) if notice.discard => {
                            cb("\n\n[connection failed; starting over]\n\n");
                        }
                        _ => {}
                    }
                })
                .await
                .map_err(|error| match error {
                    UtilityError::Cancelled => AgentError::Cancelled,
                    UtilityError::Empty => AgentError::from(
                        mahcode_provider::ProviderError::Stream(error.to_string()),
                    ),
                    UtilityError::Provider(error) => AgentError::from(error),
                })?
                .message;
            if let Some(thinking) = assistant.thinking.as_deref().filter(|text| !text.is_empty()) {
                evaluation
                    .thinking
                    .get_or_insert_with(String::new)
                    .push_str(thinking);
            }
            if assistant.tool_calls.is_empty() {
                return Ok(evaluation);
            }

            request.messages.push(assistant.clone());
            for call in assistant.tool_calls {
                if cancel_token.is_cancelled() {
                    return Err(AgentError::Cancelled);
                }
                let ctx = ToolContext {
                    session_id,
                    message_id: assistant.id,
                    workspace_dir: self.workspace_root.clone(),
                    cancellation_flag: cancel_token.flag(),
                    permission_service: None,
                    permission_prompt_session_id: None,
                    process_host: None,
                    permission_mode: mahcode_core::PermissionMode::FullAccess,
                    command_prefix: None,
                };
                let executed = tokio::select! {
                    _ = cancel_token.cancelled() => return Err(AgentError::Cancelled),
                    result = self.tools.execute(&ctx, &call) => result,
                };
                let result = match executed {
                    Ok(result) => result,
                    Err(ToolError::Cancelled) => return Err(AgentError::Cancelled),
                    Err(error) => mahcode_core::ToolResult {
                        call_id: call.id.clone(),
                        output: error.to_string(),
                        is_error: true,
                        images: Vec::new(),
                    },
                };
                evaluation.actions_taken += 1;
                request.messages.push(Message::tool(
                    session_id,
                    call.id,
                    result.output,
                    result.is_error,
                ));
            }
        }
    }
}
