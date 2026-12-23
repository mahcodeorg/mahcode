//! Child sessions served by an external CLI engine (Codex, Claude Code,
//! Antigravity).
//!
//! Their catalog entries carry a `cli://` pseudo endpoint, so the native
//! child runner cannot drive them over HTTP. The host installs an
//! [`ExternalChildTurnRunner`] that runs one engine turn for a persisted
//! child session and returns its final text; this module keeps the rest of
//! the child lifecycle (metadata, spawn/complete events, background report)
//! identical to native children.

use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

use mahcode_core::{Session, SessionId, SystemEvent, ToolResult};
use mahcode_core::tool::ToolError;
use tracing::warn;

use super::SubagentTool;
use super::background_report::persist_background_completion;
use super::result_sink::child_terminal_status;
use crate::agent_registry::AgentProfile;
use crate::runner::CancellationToken;
use crate::system_prompts::subagent_system_prompt;

/// One engine turn for an already persisted child session.
#[derive(Debug, Clone)]
pub struct ExternalChildTurn {
    /// Child session whose metadata and initial task are already stored.
    pub child_session_id: SessionId,
    /// Catalog model ID served by the external engine (e.g. `codex/gpt-6-luna`).
    pub model: String,
    /// Text sent to the engine: the profile instructions followed by the task.
    pub prompt: String,
    /// Effective permission mode inherited from the parent session.
    pub permission_mode: mahcode_core::PermissionMode,
    /// Set when the parent stops waiting for this child: end the turn.
    pub cancel: CancellationToken,
}

/// Final child text on success, an error description otherwise.
pub type ExternalChildFuture = Pin<Box<dyn Future<Output = Result<String, String>> + Send>>;
pub type ExternalChildTurnRunner = dyn Fn(ExternalChildTurn) -> ExternalChildFuture + Send + Sync;
pub type ExternalModelPredicate = dyn Fn(&str) -> bool + Send + Sync;

pub(super) struct ExternalChildEngine {
    handles: Box<ExternalModelPredicate>,
    run: Box<ExternalChildTurnRunner>,
}

/// Prompt for the engine. Default child personas describe Mahcode's native
/// tools, which an external engine does not have, so only a real profile or
/// explicit system prompt is forwarded.
fn engine_prompt(profile: &AgentProfile, task: &str) -> String {
    let instructions = profile.system_prompt.trim();
    let is_default = instructions.is_empty()
        || profile.system_prompt == subagent_system_prompt(None)
        || profile.system_prompt == subagent_system_prompt(Some(&profile.name));
    if is_default {
        task.to_string()
    } else {
        format!("{instructions}\n\n---\n\n{task}")
    }
}

impl SubagentTool {
    /// Route child models accepted by `handles` through `run` instead of the
    /// native provider loop.
    pub fn with_external_child_engine(
        mut self,
        handles: impl Fn(&str) -> bool + Send + Sync + 'static,
        run: impl Fn(ExternalChildTurn) -> ExternalChildFuture + Send + Sync + 'static,
    ) -> Self {
        self.external_children = Some(Arc::new(ExternalChildEngine {
            handles: Box::new(handles),
            run: Box::new(run),
        }));
        self
    }

    /// The profile's model when it is served by the installed external engine.
    pub(super) fn external_child_model(&self, profile: &AgentProfile) -> Option<String> {
        let engine = self.external_children.as_ref()?;
        profile.model.clone().filter(|model| (engine.handles)(model))
    }

    /// Persist the child and announce it; returns the parent session ID.
    fn start_external_child(
        &self,
        model: &str,
        task: &str,
        child_session: &Session,
        call_id: &str,
    ) -> SessionId {
        let parent = child_session
            .parent_session_id
            .expect("child session must have a parent session id");
        if let Some(sink) = &self.result_sink
            && let Err(error) = sink.store_child_session_with_prompt(child_session, Some(model), task)
        {
            warn!(
                child_session_id = %child_session.id,
                error = %error,
                "failed to persist external subagent session metadata",
            );
        }
        let _ = self.event_bus.publish(SystemEvent::SubagentSpawned {
            parent_session_id: parent,
            child_session_id: child_session.id,
            call_id: Some(call_id.to_string()),
            agent: child_session.title.clone().unwrap_or_else(|| child_session.agent.clone()),
            model_id: Some(model.to_string()),
        });
        parent
    }

    #[allow(clippy::too_many_arguments)] // Mirrors the spawn inputs.
    pub(super) async fn run_external_foreground(
        &self,
        profile: &AgentProfile,
        model: String,
        task: &str,
        child_session: Session,
        call_id: &str,
        permission_mode: mahcode_core::PermissionMode,
        cancel: CancellationToken,
    ) -> Result<ToolResult, ToolError> {
        let engine = Arc::clone(self.external_children.as_ref().expect("external engine installed"));
        let child_session_id = child_session.id;
        let parent = self.start_external_child(&model, task, &child_session, call_id);
        let prompt = engine_prompt(profile, task);
        let result = (engine.run)(ExternalChildTurn { child_session_id, model, prompt, permission_mode, cancel }).await;
        let success = result.is_ok();
        if let Some(sink) = &self.result_sink {
            let (status, outcome) = child_terminal_status(success, false);
            if let Err(error) = sink.complete_child_session_with_outcome(child_session_id, status, outcome) {
                warn!(
                    child_session_id = %child_session_id,
                    error = %error,
                    "failed to persist external subagent completion status",
                );
            }
        }
        let _ = self.event_bus.publish(SystemEvent::SubagentCompleted {
            parent_session_id: parent,
            child_session_id,
            success,
            summary: None,
        });
        match result {
            Ok(output) => Ok(ToolResult { call_id: call_id.to_string(), output, is_error: false, images: Vec::new() }),
            Err(error) => Err(ToolError::ExecutionFailed(error)),
        }
    }

    pub(super) fn run_external_background(
        &self,
        profile: &AgentProfile,
        model: String,
        task: String,
        child_session: Session,
        call_id: &str,
        permission_mode: mahcode_core::PermissionMode,
    ) -> Result<ToolResult, ToolError> {
        let engine = Arc::clone(self.external_children.as_ref().expect("external engine installed"));
        let child_session_id = child_session.id;
        let parent = self.start_external_child(&model, &task, &child_session, call_id);
        let prompt = engine_prompt(profile, &task);
        let event_bus = self.event_bus.clone();
        let result_sink = self.result_sink.clone();
        let agent_name = profile.name.clone();
        tokio::spawn(async move {
            // A background child outlives the call that spawned it.
            let cancel = CancellationToken::new();
            let result = (engine.run)(ExternalChildTurn { child_session_id, model, prompt, permission_mode, cancel }).await;
            let success = result.is_ok();
            if let Some(sink) = &result_sink {
                let (status, outcome) = child_terminal_status(success, false);
                if let Err(error) = sink.complete_child_session_with_outcome(child_session_id, status, outcome) {
                    warn!(
                        child_session_id = %child_session_id,
                        error = %error,
                        "failed to persist external subagent completion status",
                    );
                }
            }
            let summary = match result {
                Ok(text) => text,
                Err(error) => {
                    warn!(child_session_id = %child_session_id, error = %error, "external subagent failed");
                    format!("The subagent failed: {error}")
                }
            };
            if let Some(sink) = result_sink {
                persist_background_completion(
                    sink,
                    event_bus.clone(),
                    parent,
                    child_session_id,
                    agent_name,
                    success,
                    summary,
                )
                .await;
            }
            let _ = event_bus.publish(SystemEvent::SubagentCompleted {
                parent_session_id: parent,
                child_session_id,
                success,
                summary: None,
            });
        });
        let status = serde_json::json!({
            "status": "spawned",
            "child_session_id": child_session_id.to_string(),
            "mode": "background",
        });
        Ok(ToolResult { call_id: call_id.to_string(), output: status.to_string(), is_error: false, images: Vec::new() })
    }
}

#[cfg(test)]
#[path = "subagent_external_tests.rs"]
mod tests;
