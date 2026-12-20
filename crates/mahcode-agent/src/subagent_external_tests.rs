//! Tests for children routed to an external CLI engine.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use async_trait::async_trait;
use mahcode_core::tool::{AsyncTool, ToolContext, ToolError, ToolRegistry};
use mahcode_core::{EventBus, MessageId, Session, SessionId, SessionStatus, SystemEvent};
use mahcode_provider::{BoxStreamChunk, CompletionRequest, LlmProvider, ProviderError};
use serde_json::json;
use tempfile::TempDir;

use super::{ExternalChildTurn, engine_prompt};
use crate::agent_registry::{AgentProfile, AgentRegistry};
use crate::subagent::{BackgroundSubagentResult, BackgroundSubagentResultSink, SubagentTool};

/// Fails the test if the native provider loop is reached.
struct UnreachableProvider;

#[async_trait]
impl LlmProvider for UnreachableProvider {
    fn provider_name(&self) -> &'static str {
        "unreachable"
    }
    async fn stream(&self, _req: &CompletionRequest) -> Result<BoxStreamChunk, ProviderError> {
        panic!("external child must not use the native provider");
    }
}

#[derive(Default)]
struct Sink {
    stored: Mutex<Vec<(SessionId, Option<String>, String)>>,
    completed: Mutex<Vec<(SessionId, SessionStatus)>>,
    reports: Mutex<Vec<BackgroundSubagentResult>>,
}

impl BackgroundSubagentResultSink for Sink {
    fn store_child_session_with_prompt(&self, s: &Session, model: Option<&str>, prompt: &str) -> Result<(), String> {
        self.stored.lock().unwrap().push((s.id, model.map(str::to_string), prompt.to_string()));
        Ok(())
    }
    fn complete_child_session(&self, id: SessionId, status: SessionStatus) -> Result<(), String> {
        self.completed.lock().unwrap().push((id, status));
        Ok(())
    }
    fn store(&self, result: BackgroundSubagentResult) -> Result<(), String> {
        self.reports.lock().unwrap().push(result);
        Ok(())
    }
}

type Turns = Arc<Mutex<Vec<ExternalChildTurn>>>;

fn tool(dir: &TempDir, sink: Arc<Sink>, reply: Result<&'static str, &'static str>) -> (SubagentTool, Turns, EventBus) {
    let turns: Turns = Arc::default();
    let recorded = Arc::clone(&turns);
    let bus = EventBus::default();
    let mut registry = AgentRegistry::default();
    registry.register(
        AgentProfile::parse_markdown("---\nname: probe-role\ndescription: test\nmode: subagent\n---\nBe literal.").unwrap(),
    );
    let tool = SubagentTool::new(registry, Arc::new(UnreachableProvider), ToolRegistry::new(), bus.clone(), dir.path().into())
        .with_default_model("wirellm/main")
        .with_result_sink(sink)
        .with_external_child_engine(
            |model| model.starts_with("codex/"),
            move |turn| {
                recorded.lock().unwrap().push(turn);
                Box::pin(async move { reply.map(str::to_string).map_err(str::to_string) })
            },
        );
    (tool, turns, bus)
}

fn ctx() -> ToolContext {
    ToolContext::new(SessionId::new(), MessageId::new(), PathBuf::from("."))
}

#[tokio::test]
async fn foreground_codex_child_runs_on_the_external_engine() {
    let dir = TempDir::new().unwrap();
    let sink = Arc::new(Sink::default());
    let (tool, turns, bus) = tool(&dir, Arc::clone(&sink), Ok("ROLE-OK gpt-6-luna"));
    let mut events = bus.subscribe();
    // `mode: subagent` (OpenCode) in the profile must not be an execution mode.
    let result = tool
        .execute(&ctx(), "c1", json!({ "name": "probe-role", "model": "codex/gpt-6-luna", "prompt": "Say ROLE-OK" }))
        .await
        .unwrap();
    assert_eq!(result.output, "ROLE-OK gpt-6-luna");

    let turns = turns.lock().unwrap();
    assert_eq!(turns.len(), 1);
    assert_eq!(turns[0].model, "codex/gpt-6-luna");
    assert_eq!(turns[0].prompt, "Be literal.\n\n---\n\nSay ROLE-OK");
    let stored = sink.stored.lock().unwrap();
    assert_eq!(stored[0], (turns[0].child_session_id, Some("codex/gpt-6-luna".into()), "Say ROLE-OK".into()));
    assert_eq!(*sink.completed.lock().unwrap(), [(turns[0].child_session_id, SessionStatus::Completed)]);
    assert!(matches!(events.try_recv(), Ok(SystemEvent::SubagentSpawned { model_id: Some(m), .. }) if m == "codex/gpt-6-luna"));
    assert!(matches!(events.try_recv(), Ok(SystemEvent::SubagentCompleted { success: true, .. })));
}

#[tokio::test]
async fn failed_external_child_is_a_tool_error_and_faults_the_child() {
    let dir = TempDir::new().unwrap();
    let sink = Arc::new(Sink::default());
    let (tool, _turns, _bus) = tool(&dir, Arc::clone(&sink), Err("usage limit reached"));
    let error = tool
        .execute(&ctx(), "c1", json!({ "name": "probe-role", "model": "codex/gpt-6-luna", "prompt": "x" }))
        .await
        .unwrap_err();
    assert!(matches!(error, ToolError::ExecutionFailed(ref m) if m == "usage limit reached"));
    assert_eq!(sink.completed.lock().unwrap()[0].1, SessionStatus::Faulted);
}

#[tokio::test]
async fn background_external_child_reports_to_the_parent_inbox() {
    let dir = TempDir::new().unwrap();
    let sink = Arc::new(Sink::default());
    let (tool, _turns, _bus) = tool(&dir, Arc::clone(&sink), Ok("done"));
    let result = tool
        .execute(
            &ctx(),
            "c1",
            json!({ "name": "probe-role", "model": "codex/gpt-6-luna", "prompt": "x", "mode": "background" }),
        )
        .await
        .unwrap();
    assert!(result.output.contains("\"spawned\""));
    for _ in 0..100 {
        if !sink.reports.lock().unwrap().is_empty() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    let reports = sink.reports.lock().unwrap();
    assert_eq!(reports.len(), 1);
    assert!(reports[0].success);
    assert_eq!(reports[0].summary, "done");
}

#[tokio::test]
async fn native_models_skip_the_external_engine() {
    let dir = TempDir::new().unwrap();
    let (tool, _turns, _bus) = tool(&dir, Arc::new(Sink::default()), Ok("unused"));
    let profile = AgentProfile {
        name: "probe-role".into(),
        description: String::new(),
        model: Some("wirellm/main".into()),
        mode: None,
        tools: None,
        disallowed_tools: None,
        system_prompt: "x".into(),
    };
    assert_eq!(tool.external_child_model(&profile), None);
    let codex = AgentProfile { model: Some("codex/gpt-6-luna".into()), ..profile };
    assert_eq!(tool.external_child_model(&codex).as_deref(), Some("codex/gpt-6-luna"));
}

#[test]
fn default_personas_are_not_forwarded_to_the_engine() {
    let profile = AgentProfile {
        name: "agent".into(),
        description: String::new(),
        model: None,
        mode: None,
        tools: None,
        disallowed_tools: None,
        system_prompt: crate::system_prompts::subagent_system_prompt(None),
    };
    assert_eq!(engine_prompt(&profile, "task"), "task");
}

#[tokio::test]
async fn effort_suffixed_model_of_a_configured_model_is_accepted() {
    let dir = TempDir::new().unwrap();
    let (tool, turns, _bus) = tool(&dir, Arc::new(Sink::default()), Ok("ok"));
    let tool = tool.with_available_models(["codex/gpt-6-luna".to_string(), "wirellm/main".to_string()]);
    tool.execute(&ctx(), "c1", json!({ "name": "probe-role", "model": "codex/gpt-6-luna#low", "prompt": "x" }))
        .await
        .unwrap();
    assert_eq!(turns.lock().unwrap()[0].model, "codex/gpt-6-luna#low");
    let error = tool
        .execute(&ctx(), "c2", json!({ "name": "probe-role", "model": "codex/unknown#low", "prompt": "x" }))
        .await
        .unwrap_err();
    assert!(matches!(error, ToolError::InvalidArguments(ref m) if m.contains("is not configured")));
}

#[tokio::test]
async fn external_child_inherits_parent_permission_mode() {
    let dir = TempDir::new().unwrap();
    let sink = Arc::new(Sink::default());
    let (tool, turns, _bus) = tool(&dir, Arc::clone(&sink), Ok("ok"));
    let tool = tool.with_permission_mode(mahcode_core::PermissionMode::AcceptEdits);
    let parent_ctx = ctx().with_permission_mode(mahcode_core::PermissionMode::AcceptEdits);
    tool.execute(
        &parent_ctx,
        "c-ext-mode",
        json!({ "name": "probe-role", "model": "codex/gpt-6-luna", "prompt": "hi" }),
    )
    .await
    .unwrap();

    let turns = turns.lock().unwrap();
    assert_eq!(turns.len(), 1);
    assert_eq!(
        turns[0].permission_mode,
        mahcode_core::PermissionMode::AcceptEdits
    );
}
