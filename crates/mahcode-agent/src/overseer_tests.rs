//! Unit tests for the overseer engine.
//!
//! Lives in a sibling file per the project's mandatory test-separation rule:
//! never at the bottom of `overseer.rs`.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use async_trait::async_trait;
use chrono::Utc;
use serde_json::json;
use tempfile::TempDir;

use crate::error::AgentError;
use crate::overseer::OverseerFrequency;
use crate::runner::CancellationToken;

use super::{OverseerConfig, OverseerEngine, OverseerRecipe};
use mahcode_core::tool::{AsyncTool, BoxFuture, ToolContext, ToolError, ToolRegistry};
use mahcode_core::{
    EventBus, Message, Role, Session, SessionId, SessionStatus, SystemEvent, ToolCall, ToolResult,
};
use mahcode_provider::{
    BoxStreamChunk, CompletionRequest, LlmProvider, ProviderError, StreamChunk, ToolCallDelta,
};

// ---------------------------------------------------------------------------
// Mock provider
// ---------------------------------------------------------------------------

/// Scripted behavior for a single provider turn.
#[derive(Clone, Debug, Default)]
struct ScriptedTurn {
    /// Thinking fragments streamed in order.
    thinking: Vec<String>,
    /// Content fragments streamed in order.
    content: Vec<String>,
    /// Tool calls the assistant requests at the end of the turn.
    tool_calls: Vec<ToolCall>,
    /// Final token usage for the turn.
    usage: mahcode_core::TokenUsage,
    /// Provider error returned instead of streaming.
    error: Option<String>,
}

/// Deterministic [`LlmProvider`] that replays queued [`ScriptedTurn`]s in
/// FIFO order and records every [`CompletionRequest`] it receives.
#[derive(Clone)]
struct MockProvider {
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

    fn queue_turn(&self, turn: ScriptedTurn) {
        self.turns.lock().unwrap().push(turn);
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
        for delta in &turn.thinking {
            chunks.push(StreamChunk::Thinking(delta.clone()));
        }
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

// ---------------------------------------------------------------------------
// Mock tool
// ---------------------------------------------------------------------------

/// Deterministic [`AsyncTool`] that records every invocation and succeeds.
#[derive(Clone, Debug)]
struct MockTool {
    name: String,
    output: String,
    log: Arc<Mutex<Vec<String>>>,
}

impl MockTool {
    fn new(name: &str, output: impl Into<String>, log: Arc<Mutex<Vec<String>>>) -> Self {
        Self {
            name: name.to_string(),
            output: output.into(),
            log,
        }
    }
}

impl AsyncTool for MockTool {
    fn name(&self) -> &str {
        &self.name
    }

    fn description(&self) -> &str {
        "mock tool for overseer tests"
    }

    fn parameters_schema(&self) -> serde_json::Value {
        json!({ "type": "object" })
    }

    fn execute<'a>(
        &'a self,
        ctx: &'a ToolContext,
        call_id: &'a str,
        _params: serde_json::Value,
    ) -> BoxFuture<'a, Result<ToolResult, ToolError>> {
        let log = Arc::clone(&self.log);
        let name = self.name.clone();
        let output = self.output.clone();
        Box::pin(async move {
            if ctx.is_cancelled() {
                return Err(ToolError::Cancelled);
            }
            log.lock().unwrap().push(format!("{name}:{call_id}"));
            Ok(ToolResult {
                call_id: call_id.to_string(),
                output,
                is_error: false,
            })
        })
    }
}

#[path = "overseer_control_tests.rs"]
mod control_tests;

// ---------------------------------------------------------------------------
// Fixtures
// ---------------------------------------------------------------------------

fn test_session(session_id: SessionId, message_count: usize) -> Session {
    let mut messages = Vec::new();
    for i in 0..message_count {
        messages.push(Message::user(session_id, format!("user message {i}")));
        messages.push(Message::assistant(
            session_id,
            format!("assistant response {i}"),
        ));
    }
    Session {
        id: session_id,
        project_id: "mahcode".to_string(),
        parent_session_id: None,
        agent: "test".to_string(),
        title: None,
        status: SessionStatus::Running,
        messages,
        created_at: Utc::now(),
        updated_at: Utc::now(),
    }
}

fn test_engine(
    workspace_root: &std::path::Path,
    provider: MockProvider,
    tools: ToolRegistry,
) -> (OverseerEngine, MockProvider, EventBus) {
    let config = OverseerConfig::new(workspace_root);
    let event_bus = EventBus::default();
    let engine = OverseerEngine::new(config, Arc::new(provider.clone()), tools, event_bus.clone());
    (engine, provider, event_bus)
}

// ---------------------------------------------------------------------------
// Recipe parsing
// ---------------------------------------------------------------------------

#[test]
fn test_recipe_parser_reads_frontmatter_and_body() {
    let content = r#"---
name: watcher
frequency:
  messages: 30
  interval_seconds: 3600
context_window: 10
model: claude-3-5-sonnet
tools:
  - send_message
  - interrupt
---
You are the watcher. Stay alert.
"#;

    let recipe = OverseerRecipe::parse_markdown("watcher", content).unwrap();
    assert_eq!(recipe.name, "watcher");
    assert_eq!(
        recipe.frequency,
        Some(OverseerFrequency {
            messages: Some(30),
            interval_seconds: Some(3600),
        })
    );
    assert_eq!(recipe.context_window, 10);
    assert_eq!(recipe.model.as_deref(), Some("claude-3-5-sonnet"));
    assert_eq!(recipe.tools, vec!["send_message", "interrupt"]);
    assert_eq!(recipe.prompt, "You are the watcher. Stay alert.\n");
}

#[test]
fn test_recipe_parser_uses_name_argument_when_frontmatter_omits_it() {
    let content = r#"---
context_window: 5
tools:
  - compact
---
Prompt body here.
"#;

    let recipe = OverseerRecipe::parse_markdown("custom", content).unwrap();
    assert_eq!(recipe.name, "custom");
    assert_eq!(recipe.context_window, 5);
    assert_eq!(recipe.tools, vec!["compact"]);
    assert_eq!(recipe.prompt, "Prompt body here.\n");
    assert_eq!(recipe.frequency, None);
}

#[test]
fn test_recipe_parser_applies_defaults() {
    let content = r#"---
name: minimal
---
Just a prompt.
"#;

    let recipe = OverseerRecipe::parse_markdown("minimal", content).unwrap();
    assert_eq!(
        recipe.context_window,
        OverseerRecipe::watcher_template().context_window
    );
    assert_eq!(recipe.context_window, 20);
    assert!(recipe.model.is_none());
    assert!(recipe.tools.is_empty());
}

#[test]
fn test_recipe_parser_rejects_missing_frontmatter() {
    let error = OverseerRecipe::parse_markdown("x", "no fence here").unwrap_err();
    assert!(matches!(error, AgentError::Serialization(_)));
    assert!(error.to_string().contains("frontmatter"));
}

#[test]
fn test_recipe_parser_rejects_unterminated_frontmatter() {
    let content = "---\nname: x\nnever closed\n";
    let error = OverseerRecipe::parse_markdown("x", content).unwrap_err();
    assert!(matches!(error, AgentError::Serialization(_)));
}

#[test]
fn test_recipe_parser_rejects_empty_prompt() {
    let content = r#"---
name: empty
---
"#;
    let error = OverseerRecipe::parse_markdown("empty", content).unwrap_err();
    assert!(matches!(error, AgentError::Serialization(_)));
}

#[test]
fn test_recipe_to_markdown_roundtrip() {
    let original = OverseerRecipe {
        name: "watcher".to_string(),
        frequency: Some(OverseerFrequency {
            messages: Some(30),
            interval_seconds: None,
        }),
        context_window: 15,
        model: Some("mock-model".to_string()),
        tools: vec!["send_message".to_string()],
        prompt: "Watch closely.\n".to_string(),
    };

    let markdown = original.to_markdown();
    let roundtripped = OverseerRecipe::parse_markdown("watcher", &markdown).unwrap();
    assert_eq!(roundtripped.name, original.name);
    assert_eq!(roundtripped.frequency, original.frequency);
    assert_eq!(roundtripped.context_window, original.context_window);
    assert_eq!(roundtripped.model, original.model);
    assert_eq!(roundtripped.tools, original.tools);
    assert_eq!(roundtripped.prompt, original.prompt);
}

// ---------------------------------------------------------------------------
// Scaffolding
// ---------------------------------------------------------------------------

#[test]
fn test_ensure_scaffolded_creates_overseer_directory_and_files() {
    let root = TempDir::new().expect("temp dir");

    for recipe_name in ["watcher", "onstop"] {
        let path = OverseerRecipe::ensure_scaffolded(root.path(), recipe_name).unwrap();
        assert_eq!(
            path,
            root.path()
                .join(".mahcode")
                .join("overseer")
                .join(format!("{recipe_name}.md"))
        );
        assert!(path.is_file());

        let content = std::fs::read_to_string(&path).unwrap();
        assert!(content.starts_with("---\n"));
        assert!(content.contains(&format!("name: {recipe_name}")));
        assert!(content.contains("\n---\n"));
        assert!(!content.trim_end_matches('\n').ends_with("---\n"));
    }

    // Second call is idempotent: existing files are not overwritten.
    let path = OverseerRecipe::ensure_scaffolded(root.path(), "watcher").unwrap();
    let content = std::fs::read_to_string(&path).unwrap();
    assert!(content.contains("name: watcher"));
}

#[test]
fn test_ensure_scaffolded_rejects_reserved_compact_name() {
    let root = TempDir::new().expect("temp dir");
    let error = OverseerRecipe::ensure_scaffolded(root.path(), "compact").unwrap_err();

    assert_eq!(error.kind(), std::io::ErrorKind::InvalidInput);
    assert!(!root.path().join(".mahcode").exists());
}

#[test]
fn test_load_recipes_skips_legacy_compact_recipe_without_modifying_it() {
    let root = TempDir::new().expect("temp dir");
    let compact_path = root.path().join(".mahcode/overseer/compact.md");
    std::fs::create_dir_all(compact_path.parent().unwrap()).unwrap();
    let legacy_content = "legacy compact recipe content\n";
    std::fs::write(&compact_path, legacy_content).unwrap();
    OverseerRecipe::ensure_scaffolded(root.path(), "watcher").unwrap();

    let (mut engine, _, _) = test_engine(root.path(), MockProvider::new(), ToolRegistry::new());
    engine.load_recipes().unwrap();

    assert!(engine.recipe("compact").is_none());
    assert_eq!(std::fs::read_to_string(compact_path).unwrap(), legacy_content);
    assert!(engine.recipe("watcher").is_some());
}

#[test]
fn test_ensure_scaffolded_writes_default_for_unknown_recipe_name() {
    let root = TempDir::new().expect("temp dir");
    let path = OverseerRecipe::ensure_scaffolded(root.path(), "custom").unwrap();
    let content = std::fs::read_to_string(&path).unwrap();
    assert!(content.contains("name: custom"));
    assert!(content.contains("meta-supervisor"));
}

// ---------------------------------------------------------------------------
// evaluate_recipe
// ---------------------------------------------------------------------------

#[tokio::test]
async fn test_evaluate_recipe_no_tool_calls() {
    let root = TempDir::new().expect("temp dir");
    OverseerRecipe::ensure_scaffolded(root.path(), "watcher").unwrap();

    let (mut engine, provider, _) =
        test_engine(root.path(), MockProvider::new(), ToolRegistry::new());
    engine.load_recipes().unwrap();

    let session_id = SessionId::new();
    let session = test_session(session_id, 25);

    provider.queue_turn(ScriptedTurn {
        content: vec!["Everything looks good, on track.".to_string()],
        ..Default::default()
    });

    let record = engine
        .evaluate_recipe(
            &session,
            "watcher",
            "message_count:30",
            CancellationToken::new(),
        )
        .await
        .unwrap();

    assert_eq!(record.recipe, "watcher");
    assert_eq!(record.trigger, "message_count:30");
    assert_eq!(record.session_id, session_id);
    assert_eq!(record.messages_digested, 20);
    assert_eq!(record.action_taken, "none (on track)");
    assert!(record.tool_calls.is_empty());
    assert!(record.thinking.is_none());
    assert!(!record.id.is_empty());
    assert!(record.created_at <= Utc::now());
}

#[tokio::test]
async fn test_evaluate_recipe_send_message_poke() {
    let root = TempDir::new().expect("temp dir");
    OverseerRecipe::ensure_scaffolded(root.path(), "watcher").unwrap();

    let log = Arc::new(Mutex::new(Vec::new()));
    let send_tool = MockTool::new("send_message", "poke delivered", Arc::clone(&log));
    let mut tools = ToolRegistry::new();
    tools.register(Arc::new(send_tool));

    let (mut engine, provider, _) = test_engine(root.path(), MockProvider::new(), tools);
    engine.load_recipes().unwrap();

    let session_id = SessionId::new();
    let session = test_session(session_id, 10);

    provider.queue_turn(ScriptedTurn {
        content: vec!["Poking the user to check in.".to_string()],
        tool_calls: vec![ToolCall {
            id: "call-poke-1".to_string(),
            name: "send_message".to_string(),
            arguments: json!({ "channel": "session", "content": "are you there?" }),
        }],
        ..Default::default()
    });
    provider.queue_turn(ScriptedTurn {
        content: vec!["The message was sent.".to_string()],
        ..Default::default()
    });

    let record = engine
        .evaluate_recipe(
            &session,
            "watcher",
            "message_count:30",
            CancellationToken::new(),
        )
        .await
        .unwrap();

    assert_eq!(record.action_taken, "send_message (poke)");
    assert_eq!(record.tool_calls.len(), 1);
    assert_eq!(record.tool_calls[0].name, "send_message");
    assert_eq!(record.tool_calls[0].id, "call-poke-1");
    // 10 user + 10 assistant messages, all within the context window of 20.
    assert_eq!(record.messages_digested, 20);

    let log = log.lock().unwrap();
    assert!(log.iter().any(|entry| entry == "send_message:call-poke-1"));
}

#[tokio::test]
async fn test_evaluate_recipe_interrupt() {
    let root = TempDir::new().expect("temp dir");

    // A recipe authorizing only `interrupt`.
    let dir = root.path().join(".mahcode").join("overseer");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("interrupt.md"),
        "---\nname: interrupt\ntools:\n  - interrupt\n---\nYou are the interrupt overseer.\n",
    )
    .unwrap();

    let log = Arc::new(Mutex::new(Vec::new()));
    let interrupt_tool = MockTool::new("interrupt", "halted", Arc::clone(&log));
    let mut tools = ToolRegistry::new();
    tools.register(Arc::new(interrupt_tool));

    let (mut engine, provider, _) = test_engine(root.path(), MockProvider::new(), tools);
    engine.load_recipes().unwrap();

    let session_id = SessionId::new();
    let session = test_session(session_id, 5);

    provider.queue_turn(ScriptedTurn {
        content: vec!["Halting the runaway session.".to_string()],
        tool_calls: vec![ToolCall {
            id: "call-interrupt-1".to_string(),
            name: "interrupt".to_string(),
            arguments: json!({ "reason": "stall" }),
        }],
        ..Default::default()
    });
    provider.queue_turn(ScriptedTurn {
        content: vec!["The child was interrupted.".to_string()],
        ..Default::default()
    });

    let record = engine
        .evaluate_recipe(&session, "interrupt", "onstop", CancellationToken::new())
        .await
        .unwrap();

    assert_eq!(record.action_taken, "interrupt");
    assert_eq!(record.tool_calls.len(), 1);
    assert_eq!(record.tool_calls[0].name, "interrupt");
    // 5 user + 5 assistant messages, all within the context window of 20.
    assert_eq!(record.messages_digested, 10);
    let log = log.lock().unwrap();
    assert!(
        log.iter()
            .any(|entry| entry == "interrupt:call-interrupt-1")
    );
}

#[tokio::test]
async fn test_evaluate_recipe_ignores_unauthorized_tool_calls() {
    let root = TempDir::new().expect("temp dir");
    OverseerRecipe::ensure_scaffolded(root.path(), "watcher").unwrap();

    // Only `send_message` is registered; the recipe authorizes only it, and
    // the model requests `compact`, which must not be executed.
    let tools = ToolRegistry::new();

    let (mut engine, provider, _) = test_engine(root.path(), MockProvider::new(), tools);
    engine.load_recipes().unwrap();

    let session_id = SessionId::new();
    let session = test_session(session_id, 3);

    provider.queue_turn(ScriptedTurn {
        content: vec!["Trying a restricted tool.".to_string()],
        tool_calls: vec![ToolCall {
            id: "call-compact-1".to_string(),
            name: "compact".to_string(),
            arguments: json!({}),
        }],
        ..Default::default()
    });
    provider.queue_turn(ScriptedTurn {
        content: vec!["The requested tool was rejected.".to_string()],
        ..Default::default()
    });

    let record = engine
        .evaluate_recipe(&session, "watcher", "onstop", CancellationToken::new())
        .await
        .unwrap();

    assert_eq!(record.action_taken, "none (on track)");
    assert!(record.tool_calls.is_empty());
    let requests = provider.requests.lock().unwrap();
    assert_eq!(requests.len(), 2);
    assert!(requests[0].tools.iter().all(|tool| tool.name != "compact"));
    let rejection = requests[1].messages.last().unwrap();
    assert_eq!(rejection.role, Role::Tool);
    assert!(rejection.content.contains("not authorized"));
    assert!(rejection.tool_results[0].is_error);
}

#[tokio::test]
async fn test_evaluate_recipe_records_thinking_trace_and_duration() {
    let root = TempDir::new().expect("temp dir");
    OverseerRecipe::ensure_scaffolded(root.path(), "watcher").unwrap();

    let (mut engine, provider, _) =
        test_engine(root.path(), MockProvider::new(), ToolRegistry::new());
    engine.load_recipes().unwrap();

    let session_id = SessionId::new();
    let session = test_session(session_id, 4);

    provider.queue_turn(ScriptedTurn {
        thinking: vec!["Weighing progress against drift".to_string()],
        content: vec!["on track".to_string()],
        ..Default::default()
    });

    let record = engine
        .evaluate_recipe(
            &session,
            "watcher",
            "message_count:30",
            CancellationToken::new(),
        )
        .await
        .unwrap();

    assert_eq!(
        record.thinking.as_deref(),
        Some("Weighing progress against drift")
    );
    // A mocked turn completes in far under a second; just sanity-bound it.
    assert!(record.duration_ms <= 1_000);
}

#[tokio::test]
async fn test_evaluate_recipe_propagates_provider_errors() {
    let root = TempDir::new().expect("temp dir");
    OverseerRecipe::ensure_scaffolded(root.path(), "watcher").unwrap();

    let (mut engine, provider, _) =
        test_engine(root.path(), MockProvider::new(), ToolRegistry::new());
    engine.load_recipes().unwrap();

    let session = test_session(SessionId::new(), 2);
    provider.queue_turn(ScriptedTurn {
        error: Some("upstream timeout".to_string()),
        ..Default::default()
    });

    let error = engine
        .evaluate_recipe(
            &session,
            "watcher",
            "message_count:30",
            CancellationToken::new(),
        )
        .await
        .unwrap_err();
    assert!(matches!(error, AgentError::Provider(_)));
}

#[tokio::test]
async fn test_evaluate_recipe_rejects_unknown_recipe() {
    let root = TempDir::new().expect("temp dir");
    let (engine, _, _) = test_engine(root.path(), MockProvider::new(), ToolRegistry::new());
    let session = test_session(SessionId::new(), 2);

    let error = engine
        .evaluate_recipe(&session, "nope", "onstop", CancellationToken::new())
        .await
        .unwrap_err();
    assert!(matches!(error, AgentError::OverseerError(_)));
}

// ---------------------------------------------------------------------------
// Run history
// ---------------------------------------------------------------------------

#[tokio::test]
async fn test_run_history_is_stored_and_searchable_by_session() {
    let root = TempDir::new().expect("temp dir");
    OverseerRecipe::ensure_scaffolded(root.path(), "watcher").unwrap();

    let (mut engine, provider, _) =
        test_engine(root.path(), MockProvider::new(), ToolRegistry::new());
    engine.load_recipes().unwrap();

    let session_a = SessionId::new();
    let session_b = SessionId::new();

    provider.queue_turn(ScriptedTurn {
        content: vec!["run one".to_string()],
        ..Default::default()
    });
    engine
        .evaluate_recipe(
            &test_session(session_a, 5),
            "watcher",
            "message_count:30",
            CancellationToken::new(),
        )
        .await
        .unwrap();

    provider.queue_turn(ScriptedTurn {
        thinking: vec!["thinking trace b".to_string()],
        content: vec!["run two".to_string()],
        ..Default::default()
    });
    engine
        .evaluate_recipe(
            &test_session(session_a, 8),
            "watcher",
            "message_count:60",
            CancellationToken::new(),
        )
        .await
        .unwrap();

    provider.queue_turn(ScriptedTurn {
        content: vec!["run three".to_string()],
        ..Default::default()
    });
    engine
        .evaluate_recipe(
            &test_session(session_b, 2),
            "watcher",
            "onstop",
            CancellationToken::new(),
        )
        .await
        .unwrap();

    let history_a = engine.get_history(Some(&session_a));
    assert_eq!(history_a.len(), 2);
    assert!(history_a.iter().all(|r| r.session_id == session_a));

    let history_b = engine.get_history(Some(&session_b));
    assert_eq!(history_b.len(), 1);
    assert_eq!(history_b[0].thinking.as_deref(), None);

    let all_history = engine.get_history(None);
    assert_eq!(all_history.len(), 3);

    // Records carry thinking traces and durations.
    let with_thinking: Vec<_> = all_history
        .iter()
        .filter(|r| r.thinking.is_some())
        .collect();
    assert_eq!(with_thinking.len(), 1);
    assert_eq!(
        with_thinking[0].thinking.as_deref(),
        Some("thinking trace b")
    );
    assert!(
        all_history
            .iter()
            .all(|r| !r.id.is_empty() && r.created_at <= Utc::now())
    );
}

// ---------------------------------------------------------------------------
// Event bus
// ---------------------------------------------------------------------------

#[tokio::test]
async fn test_event_bus_receives_overseer_run_completed() {
    let root = TempDir::new().expect("temp dir");
    OverseerRecipe::ensure_scaffolded(root.path(), "watcher").unwrap();

    let provider = MockProvider::new();
    provider.queue_turn(ScriptedTurn {
        content: vec!["on track".to_string()],
        ..Default::default()
    });
    let (mut engine, _, event_bus) = test_engine(root.path(), provider, ToolRegistry::new());
    engine.load_recipes().unwrap();

    let mut rx = event_bus.subscribe();

    let session = test_session(SessionId::new(), 6);
    let record = engine
        .evaluate_recipe(
            &session,
            "watcher",
            "message_count:30",
            CancellationToken::new(),
        )
        .await
        .unwrap();

    let received = tokio::time::timeout(Duration::from_secs(5), rx.recv())
        .await
        .expect("event arrives within timeout")
        .expect("channel stays open");
    match received {
        SystemEvent::OverseerRunCompleted {
            session_id,
            recipe,
            action_taken,
            duration_ms,
        } => {
            assert_eq!(session_id, session.id);
            assert_eq!(recipe, "watcher");
            assert_eq!(action_taken, "none (on track)");
            assert!(duration_ms <= 1_000);
        }
        other => panic!("unexpected event: {other:?}"),
    }

    // The record id matches the event's originating run.
    let history = engine.get_history(Some(&session.id));
    assert_eq!(history[0].id, record.id);
}

// ---------------------------------------------------------------------------
// Background listener
// ---------------------------------------------------------------------------

#[tokio::test]
async fn test_background_listener_shuts_down_on_cancel() {
    let root = TempDir::new().expect("temp dir");
    let (engine, _, bus) = test_engine(root.path(), MockProvider::new(), ToolRegistry::new());

    let cancel = CancellationToken::new();
    let cancel_clone = cancel.clone();
    let handle = Arc::new(engine).start_background_listener(cancel);

    let _ = bus.publish(SystemEvent::TurnCompleted {
        session_id: SessionId::new(),
        duration_ms: 42,
    });

    cancel_clone.cancel();
    handle
        .await
        .expect("listener task completes on cancellation");
}

#[tokio::test]
async fn test_background_listener_ignores_events_when_disabled() {
    let root = TempDir::new().expect("temp dir");
    // `OverseerConfig::new` defaults to `enabled: false`.
    let provider = MockProvider::new();
    let (engine, _, bus) = test_engine(root.path(), provider, ToolRegistry::new());

    let cancel = CancellationToken::new();
    let cancel_clone = cancel.clone();
    let handle = Arc::new(engine).start_background_listener(cancel);

    // Even with a loadable trigger event, a disabled overseer takes no action.
    let _ = bus.publish(SystemEvent::CompactionCompleted {
        session_id: SessionId::new(),
        original_message_count: 50,
        compacted_message_count: 10,
        tokens_before: 40_000,
        tokens_after: 8_000,
    });

    cancel_clone.cancel();
    handle.await.expect("disabled listener task completes");
}
