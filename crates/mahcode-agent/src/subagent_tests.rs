//! Unit tests for the subagent engine.
//!
//! Lives in a sibling file per the project's mandatory test-separation rule:
//! never at the bottom of `subagent.rs`.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use async_trait::async_trait;
use serde_json::json;
use tempfile::TempDir;

use super::{AgentProfile, AgentRegistry, SubagentTool};
use crate::error::AgentError;
use crate::runner::CancellationToken;
use crate::subagent::{BackgroundSubagentResult, BackgroundSubagentResultSink};
use mahcode_core::tool::{AsyncTool, BoxFuture, ToolContext, ToolError, ToolRegistry};
use mahcode_core::{
    EventBus, MessageId, Role, SessionId, SystemEvent, TokenUsage, ToolCall, ToolResult,
};
use mahcode_provider::{
    BoxStreamChunk, CompletionRequest, LlmProvider, ProviderError, StreamChunk, ToolCallDelta,
};

#[derive(Clone, Default)]
struct RecordingSubagentResultSink {
    reports: Arc<Mutex<Vec<BackgroundSubagentResult>>>,
}

impl BackgroundSubagentResultSink for RecordingSubagentResultSink {
    fn store(&self, result: BackgroundSubagentResult) -> Result<(), String> {
        self.reports
            .lock()
            .map_err(|_| "recording sink lock poisoned".to_string())?
            .push(result);
        Ok(())
    }
}

// ---------------------------------------------------------------------------
// Mock provider
// ---------------------------------------------------------------------------

/// Scripted behavior for a single provider turn.
#[derive(Clone, Debug, Default)]
struct ScriptedTurn {
    /// Content fragments streamed in order.
    content: Vec<String>,
    /// Tool calls the assistant requests at the end of the turn.
    tool_calls: Vec<ToolCall>,
    /// Final token usage for the turn.
    usage: TokenUsage,
    /// Provider error returned instead of streaming.
    error: Option<String>,
}

/// Deterministic [`LlmProvider`] that replays queued [`ScriptedTurn`]s in
/// FIFO order and records every [`CompletionRequest`] it receives.
#[derive(Clone)]
pub struct MockProvider {
    turns: Arc<Mutex<Vec<ScriptedTurn>>>,
    requests: Arc<Mutex<Vec<CompletionRequest>>>,
}

impl MockProvider {
    fn new() -> Self {
        Self {
            turns: Arc::new(Mutex::new(Vec::new())),
            requests: Arc::new(Mutex::new(Vec::new())),
        }
    }

    /// Queue `turn` as the next response the provider will stream.
    fn queue_turn(&self, turn: ScriptedTurn) {
        self.turns.lock().unwrap().push(turn);
    }

    /// Returns every request the provider has streamed so far, in order.
    fn requests(&self) -> std::sync::MutexGuard<'_, Vec<CompletionRequest>> {
        self.requests.lock().unwrap()
    }
}

#[async_trait]
impl LlmProvider for MockProvider {
    fn provider_name(&self) -> &'static str {
        "mock"
    }

    async fn stream(&self, req: &CompletionRequest) -> Result<BoxStreamChunk, ProviderError> {
        self.requests.lock().unwrap().push(req.clone());
        let turn = self.turns.lock().unwrap().remove(0);
        if let Some(message) = turn.error {
            return Err(ProviderError::Other(message));
        }

        let mut chunks: Vec<StreamChunk> = Vec::new();
        for delta in &turn.content {
            chunks.push(StreamChunk::Content(delta.clone()));
        }
        for (index, call) in turn.tool_calls.into_iter().enumerate() {
            chunks.push(StreamChunk::ToolCall(ToolCallDelta {
                index,
                id: Some(call.id.clone()),
                name: Some(call.name.clone()),
                arguments_delta: call.arguments.to_string(),
            }));
        }
        chunks.push(StreamChunk::Usage(turn.usage));
        chunks.push(StreamChunk::Done(None));

        let stream = futures_util::stream::iter(chunks.into_iter().map(Ok));
        Ok(Box::pin(stream))
    }
}

/// Deterministic [`AsyncTool`] that echoes its name as output.
#[derive(Clone, Debug)]
struct EchoTool {
    name: String,
}

impl EchoTool {
    fn new(name: &str) -> Self {
        Self {
            name: name.to_string(),
        }
    }
}

impl AsyncTool for EchoTool {
    fn name(&self) -> &str {
        &self.name
    }

    fn description(&self) -> &str {
        "mock echo tool for subagent tests"
    }

    fn parameters_schema(&self) -> serde_json::Value {
        json!({ "type": "object" })
    }

    fn execute<'a>(
        &'a self,
        _ctx: &'a ToolContext,
        call_id: &'a str,
        _params: serde_json::Value,
    ) -> BoxFuture<'a, Result<ToolResult, ToolError>> {
        let name = self.name.clone();
        Box::pin(async move {
            Ok(ToolResult {
                call_id: call_id.to_string(),
                output: format!("echo:{name}"),
                is_error: false,
            })
        })
    }
}

fn test_ctx() -> ToolContext {
    ToolContext::new(SessionId::new(), MessageId::new(), PathBuf::from("."))
}

fn profile_md(name: &str, description: &str, tools: Option<&[&str]>) -> String {
    let tools_block = match tools {
        Some(names) => {
            let list: String = names.iter().map(|n| format!("  - {n}\n")).collect();
            format!("tools:\n{list}")
        }
        None => "".to_string(),
    };
    format!(
        "---\nname: {name}\ndescription: {description}\n{tools_block}---\nYou are a {name} agent.",
        name = name,
        description = description,
    )
}

fn build_registry() -> AgentRegistry {
    let mut registry = AgentRegistry::default();
    registry.register(
        AgentProfile::parse_markdown(&profile_md("rust-coder", "Writes Rust code", None)).unwrap(),
    );
    registry.register(
        AgentProfile::parse_markdown(&profile_md(
            "ts-coder",
            "Writes TypeScript code",
            Some(&["read"]),
        ))
        .unwrap(),
    );
    registry
}

fn build_provider_and_tool(
    registry: AgentRegistry,
) -> (SubagentTool, MockProvider, EventBus, TempDir) {
    let provider = MockProvider::new();
    let event_bus = EventBus::default();
    let dir = TempDir::new().unwrap();
    let mut tools = ToolRegistry::new();
    tools.register(Arc::new(EchoTool::new("read")));
    tools.register(Arc::new(EchoTool::new("write")));
    let tool = SubagentTool::new(
        registry,
        Arc::new(provider.clone()),
        tools,
        event_bus.clone(),
        dir.path().to_path_buf(),
    )
    .with_default_model("test-provider/test-model");
    (tool, provider, event_bus, dir)
}

fn build_routed_tool(
    registry: AgentRegistry,
    parent_provider: &MockProvider,
    child_provider: &MockProvider,
    event_bus: &EventBus,
    workspace_root: PathBuf,
) -> SubagentTool {
    let parent: Arc<dyn LlmProvider> = Arc::new(parent_provider.clone());
    let child: Arc<dyn LlmProvider> = Arc::new(child_provider.clone());
    let mut tools = ToolRegistry::new();
    tools.register(Arc::new(EchoTool::new("read")));
    tools.register(Arc::new(EchoTool::new("write")));

    SubagentTool::new(
        registry,
        Arc::clone(&parent),
        tools,
        event_bus.clone(),
        workspace_root,
    )
    .with_default_model("wirellm/main")
    .with_available_models([
        "wirellm/main".to_string(),
        "chatgpt/account-model".to_string(),
    ])
    .with_provider_resolver(move |model_id| match model_id {
        "wirellm/main" => Some(Arc::clone(&parent)),
        "chatgpt/account-model" => Some(Arc::clone(&child)),
        _ => None,
    })
}

#[tokio::test]
async fn subagent_rejects_models_missing_from_configured_registry() {
    let mut profile =
        AgentProfile::parse_markdown(&profile_md("profile-model", "Uses an explicit model", None))
            .unwrap();
    profile.model = Some("provider/unknown".to_string());
    let mut registry = AgentRegistry::default();
    registry.register(profile);
    let (tool, _provider, _bus, _dir) = build_provider_and_tool(registry);
    let tool = tool.with_available_models(["provider/allowed".to_string()]);

    let profile_error = tool
        .execute(
            &test_ctx(),
            "profile-model-call",
            json!({"name": "profile-model", "prompt": "run"}),
        )
        .await;
    assert!(
        matches!(profile_error, Err(ToolError::InvalidArguments(message)) if message.contains("not configured"))
    );

    let explicit_error = tool
        .execute(
            &test_ctx(),
            "explicit-model-call",
            json!({"name": "on-the-fly", "system_prompt":"Ad-hoc agent.", "model": "provider/unknown", "prompt": "run"}),
        )
        .await;
    assert!(
        matches!(explicit_error, Err(ToolError::InvalidArguments(message)) if message.contains("not configured"))
    );
}

#[test]
fn test_parse_markdown_extracts_frontmatter_and_body() {
    let content = profile_md("rust-coder", "Writes Rust code", None);
    let profile = AgentProfile::parse_markdown(&content).unwrap();

    assert_eq!(profile.name, "rust-coder");
    assert_eq!(profile.description, "Writes Rust code");
    assert_eq!(profile.model, None);
    assert_eq!(profile.mode, None);
    assert_eq!(profile.tools, None);
    assert_eq!(profile.system_prompt, "You are a rust-coder agent.");
}

#[test]
fn test_parse_markdown_parses_optional_fields() {
    let content = "---\nname: polyglot\nmodel: claude-3-5-sonnet\nmode: background\ntools:\n  - read\n  - write\n---\nDo everything.";
    let profile = AgentProfile::parse_markdown(content).unwrap();

    assert_eq!(profile.name, "polyglot");
    assert_eq!(profile.description, "");
    assert_eq!(profile.model, Some("claude-3-5-sonnet".to_string()));
    assert_eq!(profile.mode, Some("background".to_string()));
    assert_eq!(
        profile.tools,
        Some(vec!["read".to_string(), "write".to_string()])
    );
    assert_eq!(profile.system_prompt, "Do everything.");
}

#[test]
fn test_parse_markdown_description_defaults_to_empty() {
    let content = "---\nname: nodesc\n---\nJust a prompt.";
    let profile = AgentProfile::parse_markdown(content).unwrap();

    assert_eq!(profile.name, "nodesc");
    assert_eq!(profile.description, "");
    assert_eq!(profile.system_prompt, "Just a prompt.");
}

#[test]
fn test_parse_markdown_requires_frontmatter() {
    let err = AgentProfile::parse_markdown("no frontmatter here").unwrap_err();
    assert!(matches!(err, AgentError::Serialization(_)));
}

#[test]
fn test_parse_markdown_requires_name() {
    let err = AgentProfile::parse_markdown("---\ndescription: no name\n---\nbody").unwrap_err();
    assert!(matches!(err, AgentError::Serialization(_)));
}

#[test]
fn test_parse_markdown_requires_closing_fence() {
    let err = AgentProfile::parse_markdown("---\nname: x\nno closing fence").unwrap_err();
    assert!(matches!(err, AgentError::Serialization(_)));
}

#[test]
fn test_registry_get_and_register() {
    let mut registry = AgentRegistry::default();
    assert!(registry.is_empty());
    assert_eq!(registry.len(), 0);

    let profile =
        AgentProfile::parse_markdown(&profile_md("rust-coder", "Writes Rust code", None)).unwrap();
    registry.register(profile.clone());

    assert_eq!(registry.len(), 1);
    assert!(!registry.is_empty());
    assert_eq!(registry.get("rust-coder"), Some(&profile));
    assert!(registry.get("unknown").is_none());
}

fn discover_registry(root: &std::path::Path, global: Option<&std::path::Path>) -> AgentRegistry {
    let isolated_codex_home = TempDir::new().unwrap();
    AgentRegistry::discover_with_codex_home(root, global, isolated_codex_home.path())
}

#[test]
fn test_registry_discover_scans_mahcode_agents_dir() {
    let dir = TempDir::new().unwrap();
    let agents_dir = dir.path().join(".mahcode").join("agents");
    std::fs::create_dir_all(&agents_dir).unwrap();
    std::fs::write(
        agents_dir.join("rust-coder.md"),
        profile_md("rust-coder", "Writes Rust code", None),
    )
    .unwrap();

    let registry = discover_registry(dir.path(), None);

    assert_eq!(registry.len(), 1);
    assert!(registry.get("rust-coder").is_some());
    assert_eq!(registry.get("rust-coder").unwrap().name, "rust-coder");
}

#[test]
fn test_registry_discover_scans_opencode_agent_dir() {
    let dir = TempDir::new().unwrap();
    let agent_dir = dir.path().join(".opencode").join("agent");
    std::fs::create_dir_all(&agent_dir).unwrap();
    std::fs::write(
        agent_dir.join("ts-coder.md"),
        profile_md("ts-coder", "Writes TS", Some(&["read"])),
    )
    .unwrap();

    let registry = discover_registry(dir.path(), None);

    assert_eq!(registry.len(), 1);
    let profile = registry.get("ts-coder").unwrap();
    assert_eq!(profile.tools, Some(vec!["read".to_string()]));
}

#[test]
fn test_registry_discover_skips_missing_dirs() {
    let dir = TempDir::new().unwrap();
    // No agent directories at all.
    let registry = discover_registry(dir.path(), None);
    assert!(registry.is_empty());
}

#[test]
fn test_registry_discover_uses_config_dir() {
    let dir = TempDir::new().unwrap();
    let global_dir = TempDir::new().unwrap();
    std::fs::write(
        global_dir.path().join("global.md"),
        profile_md("global-agent", "global", None),
    )
    .unwrap();

    let registry = discover_registry(dir.path(), Some(global_dir.path()));

    assert_eq!(registry.len(), 1);
    assert!(registry.get("global-agent").is_some());
}

#[test]
fn test_registry_discover_project_overrides_global() {
    let dir = TempDir::new().unwrap();
    let global_dir = TempDir::new().unwrap();
    std::fs::write(
        global_dir.path().join("dup.md"),
        profile_md("dup", "global version", None),
    )
    .unwrap();

    let project_agents = dir.path().join(".mahcode").join("agents");
    std::fs::create_dir_all(&project_agents).unwrap();
    std::fs::write(
        project_agents.join("dup.md"),
        profile_md("dup", "project version", None),
    )
    .unwrap();

    let registry = discover_registry(dir.path(), Some(global_dir.path()));

    assert_eq!(registry.len(), 1);
    assert_eq!(registry.get("dup").unwrap().description, "project version");
}

#[test]
fn test_mc_agents_have_priority_over_mahcode_and_opencode() {
    let dir = TempDir::new().unwrap();
    for (relative, description) in [
        (".mc/agents", "mc version"),
        (".mahcode/agents", "mahcode version"),
        (".opencode/agents", "opencode version"),
    ] {
        let agent_dir = dir.path().join(relative);
        std::fs::create_dir_all(&agent_dir).unwrap();
        std::fs::write(
            agent_dir.join("shared.md"),
            profile_md("shared", description, None),
        )
        .unwrap();
    }
    let registry = discover_registry(dir.path(), None);
    assert_eq!(registry.get("shared").unwrap().description, "mc version");
}

// ---------------------------------------------------------------------------
// SubagentTool foreground mode
// ---------------------------------------------------------------------------

#[tokio::test]
async fn test_foreground_subagent_returns_completion_text() {
    let registry = build_registry();
    let (tool, provider, _bus, _dir) = build_provider_and_tool(registry);

    provider.queue_turn(ScriptedTurn {
        content: vec!["The child says hello.".into()],
        usage: TokenUsage {
            input_tokens: 4,
            output_tokens: 3,
            ..Default::default()
        },
        ..Default::default()
    });

    let params = json!({
        "agent": "rust-coder",
        "task": "say hello",
        "mode": "foreground",
    });

    let result = tool.execute(&test_ctx(), "call-1", params).await.unwrap();
    assert!(!result.is_error);
    assert_eq!(result.output, "The child says hello.");

    // The provider received one request with the system prompt + task. The
    // profile declares no model, so the configured parent model is inherited.
    let requests = provider.requests();
    assert_eq!(requests.len(), 1);
    assert_eq!(requests[0].model, "test-model");
    assert!(
        requests[0]
            .messages
            .iter()
            .any(|m| matches!(m.role, Role::System))
    );
    assert!(
        requests[0]
            .messages
            .iter()
            .any(|m| matches!(m.role, Role::User) && m.content == "say hello")
    );
}

#[tokio::test]
async fn test_foreground_subagent_defaults_to_foreground_mode() {
    let registry = build_registry();
    let (tool, provider, _bus, _dir) = build_provider_and_tool(registry);

    provider.queue_turn(ScriptedTurn {
        content: vec!["default mode works".into()],
        ..Default::default()
    });

    let params = json!({
        "agent": "rust-coder",
        "task": "do it",
    });

    let result = tool.execute(&test_ctx(), "call-2", params).await.unwrap();
    assert_eq!(result.output, "default mode works");
}

#[tokio::test]
async fn foreground_subagent_routes_explicit_model_to_its_configured_provider() {
    let registry = build_registry();
    let parent_provider = MockProvider::new();
    let child_provider = MockProvider::new();
    child_provider.queue_turn(ScriptedTurn {
        content: vec!["routed through child provider".into()],
        ..Default::default()
    });
    let event_bus = EventBus::default();
    let dir = TempDir::new().unwrap();
    let tool = build_routed_tool(
        registry,
        &parent_provider,
        &child_provider,
        &event_bus,
        dir.path().to_path_buf(),
    );

    let result = tool
        .execute(
            &test_ctx(),
            "routed-foreground",
            json!({
                "agent": "rust-coder",
                "model": "chatgpt/account-model",
                "task": "use the selected provider",
                "mode": "foreground"
            }),
        )
        .await
        .unwrap();

    assert_eq!(result.output, "routed through child provider");
    assert!(parent_provider.requests().is_empty());
    let child_requests = child_provider.requests();
    assert_eq!(child_requests.len(), 1);
    assert_eq!(child_requests[0].model, "account-model");
}

#[tokio::test]
async fn routed_subagent_inherits_parent_default_model_and_provider() {
    let registry = build_registry();
    let parent_provider = MockProvider::new();
    let child_provider = MockProvider::new();
    parent_provider.queue_turn(ScriptedTurn {
        content: vec!["inherited parent provider".into()],
        ..Default::default()
    });
    let event_bus = EventBus::default();
    let dir = TempDir::new().unwrap();
    let tool = build_routed_tool(
        registry,
        &parent_provider,
        &child_provider,
        &event_bus,
        dir.path().to_path_buf(),
    );

    let result = tool
        .execute(
            &test_ctx(),
            "inherited-default",
            json!({"agent": "rust-coder", "task": "use the parent default"}),
        )
        .await
        .unwrap();

    assert_eq!(result.output, "inherited parent provider");
    assert!(child_provider.requests().is_empty());
    let parent_requests = parent_provider.requests();
    assert_eq!(parent_requests.len(), 1);
    assert_eq!(parent_requests[0].model, "main");
}

#[tokio::test]
async fn test_foreground_subagent_synthesizes_on_the_fly_when_profile_not_found() {
    let registry = build_registry();
    let (tool, provider, _bus, _dir) = build_provider_and_tool(registry);
    let tool = tool
        .with_tool_name("spawn_agent")
        .with_default_model("wirellm/main");

    provider.queue_turn(ScriptedTurn {
        content: vec!["spawned on the fly".into()],
        ..Default::default()
    });

    let params = json!({
        "name": "on-the-fly-coder",
        "prompt": "append AAA to hello.txt",
        "system_prompt": "You are an ad-hoc file writer.",
    });

    let result = tool.execute(&test_ctx(), "call-3", params).await.unwrap();
    assert!(!result.is_error);
    assert_eq!(result.output, "spawned on the fly");

    let requests = provider.requests();
    assert_eq!(requests.len(), 1);
    assert_eq!(requests[0].model, "main");
}

#[tokio::test]
async fn test_unknown_named_agent_requires_explicit_ad_hoc_system_prompt() {
    let registry = build_registry();
    let (tool, _provider, _bus, _dir) = build_provider_and_tool(registry);
    let error = tool
        .execute(
            &test_ctx(),
            "unknown-agent",
            json!({"name":"missing-reviewer","prompt":"review this"}),
        )
        .await
        .unwrap_err();
    assert!(
        matches!(error, ToolError::NotFound(message) if message.contains("missing-reviewer") && message.contains("canonical name"))
    );
}

#[tokio::test]
async fn test_removed_profile_is_not_resolved_from_stale_discovery() {
    let workspace = TempDir::new().unwrap();
    let codex_home = TempDir::new().unwrap();
    let agents = workspace.path().join(".mc/agents");
    std::fs::create_dir_all(&agents).unwrap();
    let profile_path = agents.join("removed-agent.md");
    std::fs::write(
        &profile_path,
        profile_md("removed-agent", "Temporary profile", None),
    )
    .unwrap();
    let registry =
        AgentRegistry::discover_with_codex_home(workspace.path(), None, codex_home.path());
    let provider = MockProvider::new();
    let tool = SubagentTool::new(
        registry,
        Arc::new(provider),
        ToolRegistry::new(),
        EventBus::default(),
        workspace.path().to_path_buf(),
    );
    std::fs::remove_file(profile_path).unwrap();
    let error = tool
        .execute(
            &test_ctx(),
            "removed-profile",
            json!({"name":"removed-agent","prompt":"run"}),
        )
        .await
        .unwrap_err();
    assert!(matches!(error, ToolError::NotFound(_)));
}

#[tokio::test]
async fn test_foreground_subagent_missing_required_arg_errors() {
    let registry = build_registry();
    let (tool, _provider, _bus, _dir) = build_provider_and_tool(registry);

    // Missing `task`.
    let params = json!({ "agent": "rust-coder" });
    let err = tool
        .execute(&test_ctx(), "call-4", params)
        .await
        .unwrap_err();
    assert!(matches!(err, ToolError::InvalidArguments(_)));
}

// ---------------------------------------------------------------------------
// SubagentTool background mode
// ---------------------------------------------------------------------------

#[tokio::test]
async fn test_background_subagent_returns_spawned_status() {
    let registry = build_registry();
    let (tool, provider, _bus, _dir) = build_provider_and_tool(registry);

    provider.queue_turn(ScriptedTurn {
        content: vec!["background result".into()],
        ..Default::default()
    });

    let params = json!({
        "agent": "rust-coder",
        "task": "run in background",
        "mode": "background",
    });

    let result = tool.execute(&test_ctx(), "call-5", params).await.unwrap();
    assert!(!result.is_error);

    let status: serde_json::Value = serde_json::from_str(&result.output).unwrap();
    assert_eq!(status["status"], "spawned");
    assert_eq!(status["mode"], "background");
    assert!(status["child_session_id"].is_string());

    // Provider should not have been called yet (spawned async).
    assert!(provider.requests().is_empty());
}

#[tokio::test]
async fn test_background_subagent_publishes_completion_notification() {
    let registry = build_registry();
    let (tool, provider, event_bus, _dir) = build_provider_and_tool(registry);
    let result_sink = RecordingSubagentResultSink::default();
    let tool = tool
        .with_default_model("wirellm/main")
        .with_result_sink(Arc::new(result_sink.clone()));

    provider.queue_turn(ScriptedTurn {
        content: vec!["background done".into()],
        ..Default::default()
    });

    let params = json!({
        "agent": "rust-coder",
        "task": "run in background",
        "mode": "background",
    });

    let ctx = test_ctx();
    let mut rx = event_bus.subscribe();
    let result = tool.execute(&ctx, "call-6", params).await.unwrap();
    let status: serde_json::Value = serde_json::from_str(&result.output).unwrap();
    let child_id = status["child_session_id"].as_str().unwrap();

    // Should observe SubagentSpawned then SubagentCompleted.
    let mut saw_spawned = false;
    let mut saw_completed = false;
    for _ in 0..50 {
        if let Ok(Ok(event)) = tokio::time::timeout(Duration::from_millis(100), rx.recv()).await {
            match event {
                SystemEvent::SubagentSpawned {
                    parent_session_id,
                    child_session_id,
                    agent,
                } if child_session_id.to_string() == child_id && agent == "rust-coder" => {
                    saw_spawned = true;
                    assert_eq!(parent_session_id, ctx.session_id);
                }
                SystemEvent::SubagentCompleted {
                    parent_session_id,
                    child_session_id,
                    success,
                    summary,
                } if child_session_id.to_string() == child_id => {
                    saw_completed = true;
                    assert!(success);
                    assert_eq!(parent_session_id, ctx.session_id);
                    assert_eq!(
                        summary, None,
                        "completion events must not duplicate reports"
                    );
                }
                _ => {}
            }
            if saw_spawned && saw_completed {
                break;
            }
        }
    }

    assert!(saw_spawned, "expected SubagentSpawned event");
    assert!(saw_completed, "expected SubagentCompleted event");
    assert_eq!(
        result_sink.reports.lock().unwrap().as_slice(),
        &[BackgroundSubagentResult {
            parent_session_id: ctx.session_id,
            child_session_id: mahcode_core::SessionId(child_id.parse().unwrap()),
            agent: "rust-coder".to_string(),
            success: true,
            summary: "background done".to_string(),
        }]
    );

    // The provider eventually served the child request.
    let requests = provider.requests();
    assert_eq!(requests.len(), 1);
    assert_eq!(requests[0].model, "main");
}

#[tokio::test]
async fn background_subagent_routes_explicit_model_to_its_configured_provider() {
    let registry = build_registry();
    let parent_provider = MockProvider::new();
    let child_provider = MockProvider::new();
    child_provider.queue_turn(ScriptedTurn {
        content: vec!["background routed result".into()],
        ..Default::default()
    });
    let event_bus = EventBus::default();
    let dir = TempDir::new().unwrap();
    let tool = build_routed_tool(
        registry,
        &parent_provider,
        &child_provider,
        &event_bus,
        dir.path().to_path_buf(),
    );
    let mut events = event_bus.subscribe();

    let result = tool
        .execute(
            &test_ctx(),
            "routed-background",
            json!({
                "agent": "rust-coder",
                "model": "chatgpt/account-model",
                "task": "use the selected provider",
                "mode": "background"
            }),
        )
        .await
        .unwrap();
    assert!(!result.is_error);

    let mut completed = false;
    for _ in 0..50 {
        let event = tokio::time::timeout(Duration::from_millis(100), events.recv())
            .await
            .unwrap()
            .unwrap();
        if let SystemEvent::SubagentCompleted { success, .. } = event {
            assert!(success);
            completed = true;
            break;
        }
    }
    assert!(completed, "background child should complete");
    assert!(parent_provider.requests().is_empty());
    let child_requests = child_provider.requests();
    assert_eq!(child_requests.len(), 1);
    assert_eq!(child_requests[0].model, "account-model");
}

// ---------------------------------------------------------------------------
// SubagentTool tool filtering
// ---------------------------------------------------------------------------

#[tokio::test]
async fn test_subagent_filters_child_tools() {
    // ts-coder profile allows only `read`.
    let profile =
        AgentProfile::parse_markdown(&profile_md("ts-coder", "Writes TS", Some(&["read"])))
            .unwrap();
    let mut registry = AgentRegistry::default();
    registry.register(profile);

    let provider = MockProvider::new();
    let event_bus = EventBus::default();
    let dir = TempDir::new().unwrap();
    let mut tools = ToolRegistry::new();
    tools.register(Arc::new(EchoTool::new("read")));
    tools.register(Arc::new(EchoTool::new("write")));
    tools.register(Arc::new(EchoTool::new("grep")));
    let tool = SubagentTool::new(
        registry,
        Arc::new(provider.clone()),
        tools,
        event_bus,
        dir.path().to_path_buf(),
    )
    .with_default_model("test-provider/test-model");

    provider.queue_turn(ScriptedTurn {
        content: vec!["only read allowed".into()],
        ..Default::default()
    });

    let params = json!({
        "agent": "ts-coder",
        "task": "read something",
    });

    let result = tool.execute(&test_ctx(), "call-7", params).await.unwrap();
    assert_eq!(result.output, "only read allowed");

    // The child request must only carry the `read` tool definition.
    let requests = provider.requests();
    assert_eq!(requests.len(), 1);
    let tool_names: Vec<_> = requests[0].tools.iter().map(|t| t.name.clone()).collect();
    assert_eq!(tool_names, vec!["read"]);
}

#[tokio::test]
async fn test_subagent_no_tool_filter_passes_all_tools() {
    let registry = build_registry();
    let (tool, provider, _bus, dir) = build_provider_and_tool(registry);

    provider.queue_turn(ScriptedTurn {
        content: vec!["all tools".into()],
        ..Default::default()
    });

    let params = json!({
        "agent": "rust-coder",
        "task": "use all tools",
    });

    let _dir = dir;
    let result = tool.execute(&test_ctx(), "call-8", params).await.unwrap();
    assert_eq!(result.output, "all tools");

    let requests = provider.requests();
    assert_eq!(requests.len(), 1);
    let mut tool_names: Vec<_> = requests[0].tools.iter().map(|t| t.name.clone()).collect();
    tool_names.sort();
    assert_eq!(tool_names, vec!["read", "write"]);
}

#[tokio::test]
async fn test_cancelling_parent_token_cancels_child() {
    let registry = build_registry();
    let (tool, _provider, _bus, _dir) = build_provider_and_tool(registry);

    let token = CancellationToken::new();
    token.cancel(); // cancel before the child even starts

    let params = json!({
        "agent": "rust-coder",
        "task": "this will be cancelled",
        "mode": "foreground",
    });

    let ctx = ToolContext {
        session_id: test_ctx().session_id,
        message_id: test_ctx().message_id,
        workspace_dir: test_ctx().workspace_dir.clone(),
        cancellation_flag: token.flag(),
        permission_service: None,
        permission_prompt_session_id: None,
    };

    let err = tool.execute(&ctx, "call-9", params).await.unwrap_err();
    assert!(matches!(err, ToolError::ExecutionFailed(_)));
    assert_eq!(err.to_string(), "tool execution failed: cancelled");
}

// ---------------------------------------------------------------------------
// SubagentTool definition
// ---------------------------------------------------------------------------

#[test]
fn test_subagent_tool_definition() {
    let registry = build_registry();
    let provider = MockProvider::new();
    let event_bus = EventBus::default();
    let dir = TempDir::new().unwrap();
    let tool = SubagentTool::new(
        registry,
        Arc::new(provider),
        ToolRegistry::new(),
        event_bus,
        dir.path().to_path_buf(),
    );

    assert_eq!(tool.name(), "subagent");
    assert!(!tool.description().is_empty());

    let schema = tool.parameters_schema();
    assert_eq!(schema["type"], "object");
    assert_eq!(schema["properties"]["name"]["type"], "string");
    assert_eq!(schema["properties"]["path"]["type"], "string");
    assert_eq!(schema["properties"]["prompt"]["type"], "string");
    assert_eq!(schema["properties"]["model"]["type"], "string");
    assert_eq!(schema["properties"]["mode"]["type"], "string");
}
