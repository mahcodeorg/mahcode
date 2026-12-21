//! Unit tests for the session runner.
//!
//! Lives in a sibling file per the project's mandatory test-separation rule:
//! never at the bottom of `runner.rs`.
//!
//! Declared at the crate root in `lib.rs` (`mod runner_tests;`), so
//! `super::` is the crate root where runner's public items are
//! re-exported; they are imported explicitly via `use super::{...}` below.

use super::{CancellationToken, RunnerConfig, SessionRunner, SteerInput, TurnResult};
use crate::context::{ContextAssembler, ContextConfig};
use crate::error::AgentError;
use async_trait::async_trait;
use mahcode_core::{
    EventBus, MessageId, Role, Session, SystemEvent, TokenUsage, ToolCall, ToolResult,
    tool::{AsyncTool, BoxFuture, ToolContext, ToolError, ToolRegistry},
};
use mahcode_provider::{
    BoxStreamChunk, CompletionRequest, LlmProvider, ProviderError, StreamChunk, ToolCallDelta,
};
use serde_json::json;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tempfile::TempDir;

#[path = "runner_cancellation_tests.rs"]
mod runner_cancellation_tests;
#[path = "runner_compaction_tests.rs"]
mod runner_compaction_tests;
#[path = "runner_image_tests.rs"]
mod runner_image_tests;
#[path = "runner_retry_tests.rs"]
mod runner_retry_tests;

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
    usage: Option<TokenUsage>,
    /// Finish reason forwarded as `StreamChunk::Done`.
    finish_reason: Option<String>,
    /// Delay in ms between streamed chunks (after the first chunk).
    delay_ms: u64,
    /// Provider error returned instead of streaming.
    error: Option<String>,
    /// Transient error returned by the provider before the stream is created.
    stream_start_error: Option<String>,
    /// Non-transient authentication error returned before streaming.
    authentication_error: Option<String>,
    rate_limit_error: Option<String>,
    /// Transient error inserted after this many chunks have been yielded.
    stream_error_after: Option<(usize, String)>,
}

/// Deterministic [`LlmProvider`] that replays queued [`ScriptedTurn`]s in
/// FIFO order and records every [`CompletionRequest`] it receives.
#[derive(Clone)]
pub struct MockProvider {
    name: &'static str,
    turns: Arc<Mutex<Vec<ScriptedTurn>>>,
    requests: Arc<Mutex<Vec<CompletionRequest>>>,
}

impl MockProvider {
    fn new(name: &'static str) -> Self {
        Self {
            name,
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
        self.name
    }

    async fn stream(&self, req: &CompletionRequest) -> Result<BoxStreamChunk, ProviderError> {
        self.requests.lock().unwrap().push(req.clone());
        let turn = self.turns.lock().unwrap().remove(0);
        if let Some(message) = turn.error {
            return Err(ProviderError::Other(message));
        }
        if let Some(message) = turn.stream_start_error {
            return Err(ProviderError::Stream(message));
        }
        if let Some(message) = turn.rate_limit_error {
            return Err(ProviderError::RateLimit(message));
        }
        if let Some(message) = turn.authentication_error {
            return Err(ProviderError::Authentication(message));
        }

        let mut chunks: Vec<Result<StreamChunk, ProviderError>> = Vec::new();
        for delta in &turn.thinking {
            chunks.push(Ok(StreamChunk::Thinking(delta.clone())));
        }
        for delta in &turn.content {
            chunks.push(Ok(StreamChunk::Content(delta.clone())));
        }
        for (index, call) in turn.tool_calls.into_iter().enumerate() {
            chunks.push(Ok(StreamChunk::ToolCall(ToolCallDelta {
                index,
                id: Some(call.id.clone()),
                name: Some(call.name.clone()),
                arguments_delta: call.arguments.to_string(),
            })));
        }
        if let Some(usage) = turn.usage {
            chunks.push(Ok(StreamChunk::Usage(usage)));
        }
        chunks.push(Ok(StreamChunk::Done(turn.finish_reason)));
        if let Some((after, message)) = turn.stream_error_after {
            chunks.insert(after.min(chunks.len()), Err(ProviderError::Stream(message)));
        }

        let delay = turn.delay_ms;
        let stream =
            futures_util::stream::unfold((chunks, delay), move |(mut chunks, delay)| async move {
                if chunks.is_empty() {
                    return None;
                }
                let chunk = chunks.remove(0);
                if !chunks.is_empty() && delay > 0 {
                    tokio::time::sleep(Duration::from_millis(delay)).await;
                }
                Some((chunk, (chunks, delay)))
            });
        Ok(Box::pin(stream))
    }
}

// ---------------------------------------------------------------------------
// Mock tool
// ---------------------------------------------------------------------------

/// Deterministic [`AsyncTool`] that sleeps for `delay`, then echoes `output`.
#[derive(Clone, Debug)]
struct MockTool {
    name: String,
    output: String,
    delay: Duration,
    is_error: bool,
    log: Arc<Mutex<Vec<(String, String)>>>,
}

impl MockTool {
    fn new(
        name: &str,
        output: impl Into<String>,
        delay: Duration,
        log: Arc<Mutex<Vec<(String, String)>>>,
    ) -> Self {
        Self {
            name: name.to_string(),
            output: output.into(),
            delay,
            is_error: false,
            log,
        }
    }

    #[allow(dead_code)]
    fn with_error(mut self) -> Self {
        self.is_error = true;
        self
    }
}

impl AsyncTool for MockTool {
    fn name(&self) -> &str {
        &self.name
    }

    fn description(&self) -> &str {
        "mock tool for runner tests"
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
        let delay = self.delay;
        let is_error = self.is_error;
        Box::pin(async move {
            if ctx.is_cancelled() {
                return Err(ToolError::Cancelled);
            }
            log.lock()
                .unwrap()
                .push((format!("{name}:start"), call_id.to_string()));
            tokio::time::sleep(delay).await;
            if ctx.is_cancelled() {
                return Err(ToolError::Cancelled);
            }
            log.lock()
                .unwrap()
                .push((format!("{name}:end"), call_id.to_string()));
            if is_error {
                return Err(ToolError::ExecutionFailed("simulated failure".into()));
            }
            Ok(ToolResult {
                call_id: call_id.to_string(),
                output,
                is_error: false,
                images: Vec::new(),
            })
        })
    }
}

// ---------------------------------------------------------------------------
// Test fixtures
// ---------------------------------------------------------------------------

fn test_runner(workspace_root: &std::path::Path) -> (SessionRunner, MockProvider, EventBus) {
    test_runner_with_config(workspace_root, RunnerConfig::default())
}

fn test_runner_with_config(
    workspace_root: &std::path::Path,
    config: RunnerConfig,
) -> (SessionRunner, MockProvider, EventBus) {
    let session = Session::new("test-agent", "test-project", None);
    let provider = MockProvider::new("mock");
    let event_bus = EventBus::default();
    let context_config = ContextConfig {
        system_prompt: Some("You are a helpful coding agent.".to_string()),
        instruction_files: vec![],
        workspace_root: workspace_root.to_path_buf(),
        max_context_tokens: usize::MAX,
        model: Some("test-model".to_string()),
        thinking: None,
        inference_session_id: None,
    };
    let context_assembler = ContextAssembler::new(context_config);
    let runner = SessionRunner::new(
        session,
        Arc::new(provider.clone()),
        ToolRegistry::new(),
        event_bus.clone(),
        context_assembler,
        config,
    );
    (runner, provider, event_bus)
}

/// Drain `rx` until no event arrives within `timeout`.
async fn collect_events(
    rx: &mut tokio::sync::broadcast::Receiver<SystemEvent>,
) -> Vec<SystemEvent> {
    let mut events = Vec::new();
    while let Ok(Ok(event)) = tokio::time::timeout(Duration::from_millis(200), rx.recv()).await {
        events.push(event);
    }
    events
}

// ---------------------------------------------------------------------------
// Text-only response
// ---------------------------------------------------------------------------

#[tokio::test]
async fn test_text_only_response_completes_in_one_step() {
    let dir = TempDir::new().unwrap();
    let (mut runner, provider, event_bus) = test_runner(dir.path());
    provider.queue_turn(ScriptedTurn {
        thinking: vec!["Computing ".into(), "40 + 2 = 42.".into()],
        content: vec!["The answer is ".into(), "42.".into()],
        usage: Some(TokenUsage {
            cost_nanos: 0,
            list_cost_nanos: 0,
            input_tokens: 10,
            output_tokens: 4,
            reasoning_tokens: 6,
            cache_read_tokens: 0,
            cache_write_tokens: 0,
            ..Default::default()
        }),
        ..Default::default()
    });

    let mut rx = event_bus.subscribe();
    let result = runner
        .run_turn(Some("what is 40 + 2?"), CancellationToken::new())
        .await
        .unwrap();

    match result {
        TurnResult::Completed {
            final_message,
            steps,
            total_usage,
        } => {
            assert_eq!(steps, 1);
            assert_eq!(final_message.role, Role::Assistant);
            assert_eq!(final_message.content, "The answer is 42.");
            assert_eq!(
                final_message.thinking.as_deref(),
                Some("Computing 40 + 2 = 42.")
            );
            assert_eq!(total_usage.input_tokens, 10);
            assert_eq!(total_usage.output_tokens, 4);
            assert_eq!(total_usage.reasoning_tokens, 6);
        }
        other => panic!("expected Completed, got {other:?}"),
    }

    let messages = runner.messages();
    assert_eq!(messages.len(), 2);
    assert_eq!(messages[0].role, Role::User);
    assert_eq!(messages[0].content, "what is 40 + 2?");
    assert_eq!(messages[1].role, Role::Assistant);

    let events = collect_events(&mut rx).await;
    assert!(
        events
            .iter()
            .any(|e| matches!(e, SystemEvent::ThinkingDelta { .. })),
        "thinking deltas published"
    );
    assert!(
        events
            .iter()
            .any(|e| matches!(e, SystemEvent::TokenDelta { .. })),
        "token deltas published"
    );
    assert!(
        events
            .iter()
            .any(|e| matches!(e, SystemEvent::StepProgress { .. })),
        "step progress published"
    );
    assert_eq!(
        events
            .iter()
            .filter(|event| matches!(event, SystemEvent::StepProgress { .. }))
            .count(),
        1,
        "one final usage event is published per model step"
    );

    // The request carried the system prompt and the user message.
    let requests = provider.requests();
    assert_eq!(requests.len(), 1);
    assert_eq!(requests[0].messages.len(), 2);
    assert_eq!(requests[0].messages[0].role, Role::System);
    assert_eq!(requests[0].messages[1].role, Role::User);
}

#[tokio::test]
async fn provider_without_usage_does_not_publish_measured_zero_progress() {
    let dir = TempDir::new().unwrap();
    let (mut runner, provider, event_bus) = test_runner(dir.path());
    provider.queue_turn(ScriptedTurn {
        content: vec!["answer without usage metadata".into()],
        ..Default::default()
    });

    let mut rx = event_bus.subscribe();
    let result = runner
        .run_turn(Some("answer"), CancellationToken::new())
        .await
        .unwrap();

    let TurnResult::Completed { final_message, .. } = result else {
        panic!("expected a completed turn");
    };
    assert_eq!(final_message.token_usage, None);
    assert!(
        collect_events(&mut rx)
            .await
            .iter()
            .all(|event| !matches!(event, SystemEvent::StepProgress { .. })),
        "unreported token usage must remain unavailable"
    );
}

#[tokio::test]
async fn batch_inputs_remain_distinct_user_messages_in_one_runner_turn() {
    let dir = TempDir::new().unwrap();
    let (mut runner, provider, _) = test_runner(dir.path());
    provider.queue_turn(ScriptedTurn {
        content: vec!["done".into()],
        ..Default::default()
    });
    let (_tx, rx) = tokio::sync::mpsc::unbounded_channel();
    let result = runner
        .run_turn_with_inputs(
            vec!["first queued".into(), "second queued".into()],
            CancellationToken::new(),
            rx,
        )
        .await
        .unwrap();
    assert!(matches!(result, TurnResult::Completed { steps: 1, .. }));
    let messages = runner.messages();
    assert_eq!(
        messages
            .iter()
            .filter(|message| message.role == Role::User)
            .map(|message| message.content.as_str())
            .collect::<Vec<_>>(),
        ["first queued", "second queued"]
    );
    let requests = provider.requests();
    assert_eq!(requests.len(), 1, "the batch is one runner turn");
    assert_eq!(
        requests[0]
            .messages
            .iter()
            .filter(|message| message.role == Role::User)
            .map(|message| message.content.as_str())
            .collect::<Vec<_>>(),
        ["first queued", "second queued"]
    );
}

#[tokio::test]
async fn steer_is_acknowledged_at_boundary_and_duplicate_id_is_recorded_once() {
    let dir = TempDir::new().unwrap();
    let (mut runner, provider, _) = test_runner(dir.path());
    provider.queue_turn(ScriptedTurn {
        content: vec!["working".into(), "done".into()],
        delay_ms: 25,
        ..Default::default()
    });
    provider.queue_turn(ScriptedTurn {
        content: vec!["continued".into()],
        ..Default::default()
    });
    let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
    let steer_id = MessageId::new();
    let steer_tx = tx.clone();
    let sender = tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(10)).await;
        let (ack_tx, mut ack_rx) = tokio::sync::oneshot::channel();
        let (persistence_tx, persistence_rx) = tokio::sync::oneshot::channel();
        steer_tx
            .send(SteerInput {
                id: steer_id,
                content: "take this into account".into(),
                skill_context: "runtime skill context".into(),
                persistence_request: persistence_tx,
                acknowledgment: ack_tx,
                interrupt: false,
            })
            .unwrap();
        let (duplicate_ack, duplicate_rx) = tokio::sync::oneshot::channel();
        let (duplicate_persistence_tx, duplicate_persistence_rx) = tokio::sync::oneshot::channel();
        steer_tx
            .send(SteerInput {
                id: steer_id,
                content: "take this into account".into(),
                skill_context: "runtime skill context".into(),
                persistence_request: duplicate_persistence_tx,
                acknowledgment: duplicate_ack,
                interrupt: false,
            })
            .unwrap();
        let persist_first = persistence_rx.await.unwrap();
        tokio::time::sleep(Duration::from_millis(1)).await;
        assert!(matches!(
            ack_rx.try_recv(),
            Err(tokio::sync::oneshot::error::TryRecvError::Empty)
        ));
        persist_first.send(true).unwrap();
        let persist_duplicate = duplicate_persistence_rx.await.unwrap();
        persist_duplicate.send(true).unwrap();
        assert!(
            ack_rx.await.unwrap(),
            "runner acknowledged only after durable persistence and recording"
        );
        assert!(
            duplicate_rx.await.unwrap(),
            "duplicate retry receives idempotent acknowledgement"
        );
    });
    let result = runner
        .run_turn_with_inputs(vec!["start".into()], CancellationToken::new(), rx)
        .await
        .unwrap();
    sender.await.unwrap();
    assert!(matches!(result, TurnResult::Completed { steps: 2, .. }));
    assert_eq!(
        runner
            .messages()
            .iter()
            .filter(|message| message.role == Role::User && message.id == steer_id)
            .count(),
        1
    );
    let requests = provider.requests();
    assert_eq!(requests.len(), 2);
    assert!(
        requests[1]
            .messages
            .iter()
            .any(|message| message.id == steer_id && message.content == "take this into account")
    );
    assert!(
        requests[1].messages[0]
            .content
            .contains("runtime skill context")
    );
}

#[tokio::test]
async fn steer_is_rejected_without_recording_when_persistence_fails() {
    let dir = TempDir::new().unwrap();
    let (mut runner, provider, _) = test_runner(dir.path());
    provider.queue_turn(ScriptedTurn {
        content: vec!["done".into()],
        delay_ms: 25,
        ..Default::default()
    });
    let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
    let steer_id = MessageId::new();
    let steer_tx = tx.clone();
    let sender = tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(10)).await;
        let (ack_tx, ack_rx) = tokio::sync::oneshot::channel();
        let (persistence_tx, persistence_rx) = tokio::sync::oneshot::channel();
        steer_tx
            .send(SteerInput {
                id: steer_id,
                content: "not durable".into(),
                skill_context: String::new(),
                persistence_request: persistence_tx,
                acknowledgment: ack_tx,
                interrupt: false,
            })
            .unwrap();
        persistence_rx.await.unwrap().send(false).unwrap();
        assert!(!ack_rx.await.unwrap());
    });

    runner
        .run_turn_with_inputs(vec!["start".into()], CancellationToken::new(), rx)
        .await
        .unwrap();
    sender.await.unwrap();
    assert!(
        !runner
            .messages()
            .iter()
            .any(|message| message.id == steer_id)
    );
}

// ---------------------------------------------------------------------------
// Tool calling chain
// ---------------------------------------------------------------------------

#[tokio::test]
async fn test_tool_calling_chain_turn_1_calls_tool_turn_2_answers() {
    let dir = TempDir::new().unwrap();
    let (mut runner, provider, _bus) = test_runner(dir.path());

    provider.queue_turn(ScriptedTurn {
        tool_calls: vec![ToolCall {
            id: "call-1".to_string(),
            name: "read".to_string(),
            arguments: json!({ "path": "README.md" }),
        }],
        usage: Some(TokenUsage {
            cost_nanos: 0,
            list_cost_nanos: 0,
            input_tokens: 5,
            output_tokens: 2,
            ..Default::default()
        }),
        ..Default::default()
    });
    provider.queue_turn(ScriptedTurn {
        content: vec!["The file says hello.".into()],
        usage: Some(TokenUsage {
            cost_nanos: 0,
            list_cost_nanos: 0,
            input_tokens: 8,
            output_tokens: 3,
            ..Default::default()
        }),
        ..Default::default()
    });

    let read_tool = Arc::new(MockTool::new(
        "read",
        "file contents",
        Duration::ZERO,
        Arc::new(Mutex::new(Vec::new())),
    ));
    runner.tools_mut().register(read_tool);

    let result = runner
        .run_turn(Some("read the readme"), CancellationToken::new())
        .await
        .unwrap();
    match result {
        TurnResult::Completed { steps, .. } => assert_eq!(steps, 2),
        other => panic!("expected Completed, got {other:?}"),
    }

    let messages = runner.messages();
    assert_eq!(messages.len(), 4);
    assert_eq!(messages[0].role, Role::User);
    assert_eq!(messages[0].content, "read the readme");
    assert_eq!(messages[1].role, Role::Assistant);
    assert_eq!(messages[1].tool_calls.len(), 1);
    assert_eq!(messages[1].tool_calls[0].name, "read");
    assert_eq!(messages[2].role, Role::Tool);
    assert_eq!(messages[2].content, "file contents");
    assert_eq!(messages[3].role, Role::Assistant);
    assert_eq!(messages[3].content, "The file says hello.");

    // Turn 2's request must have received the tool result as a tool message.
    let requests = provider.requests();
    assert_eq!(requests.len(), 2);
    let turn2 = &requests[1];
    let tool_result = turn2
        .messages
        .iter()
        .find(|m| m.role == Role::Tool)
        .expect("tool result in turn 2 request");
    assert_eq!(tool_result.content, "file contents");
}

// ---------------------------------------------------------------------------
// Parallel tool execution
// ---------------------------------------------------------------------------

#[tokio::test]
async fn test_parallel_tool_execution_runs_tools_concurrently() {
    let dir = TempDir::new().unwrap();
    let (mut runner, provider, _bus) = test_runner(dir.path());

    let log = Arc::new(Mutex::new(Vec::<(String, String)>::new()));
    let tool_a = Arc::new(MockTool::new(
        "alpha",
        "output-a",
        Duration::from_millis(100),
        Arc::clone(&log),
    ));
    let tool_b = Arc::new(MockTool::new(
        "beta",
        "output-b",
        Duration::from_millis(100),
        Arc::clone(&log),
    ));
    runner.tools_mut().register(tool_a);
    runner.tools_mut().register(tool_b);

    provider.queue_turn(ScriptedTurn {
        tool_calls: vec![
            ToolCall {
                id: "call-a".to_string(),
                name: "alpha".to_string(),
                arguments: json!({}),
            },
            ToolCall {
                id: "call-b".to_string(),
                name: "beta".to_string(),
                arguments: json!({}),
            },
        ],
        ..Default::default()
    });
    provider.queue_turn(ScriptedTurn {
        content: vec!["both tools finished".into()],
        ..Default::default()
    });

    let start = Instant::now();
    let result = runner
        .run_turn(Some("run alpha and beta"), CancellationToken::new())
        .await
        .unwrap();
    let elapsed = start.elapsed();

    match result {
        TurnResult::Completed { steps, .. } => assert_eq!(steps, 2),
        other => panic!("expected Completed, got {other:?}"),
    }

    // Concurrent execution takes roughly one tool delay (100 ms), not two
    // sequential delays (200 ms).
    assert!(
        elapsed < Duration::from_millis(250),
        "parallel execution should overlap tool runs, took {elapsed:?}"
    );

    let log = log.lock().unwrap();
    let beta_start = log
        .iter()
        .position(|(kind, _)| kind == "beta:start")
        .expect("beta started");
    let alpha_end = log
        .iter()
        .position(|(kind, _)| kind == "alpha:end")
        .expect("alpha ended");
    assert!(
        beta_start < alpha_end,
        "beta must start before alpha ends for concurrent execution, log: {log:?}"
    );
}

// ---------------------------------------------------------------------------
// Interactive question
// ---------------------------------------------------------------------------

#[tokio::test]
async fn test_interactive_question_tool_returns_question_asked() {
    let dir = TempDir::new().unwrap();
    let (mut runner, provider, _bus) = test_runner(dir.path());

    provider.queue_turn(ScriptedTurn {
        tool_calls: vec![ToolCall {
            id: "call-q".to_string(),
            name: "question".to_string(),
            arguments: json!({ "question": "Which color?", "options": ["red", "blue"] }),
        }],
        ..Default::default()
    });
    let question_tool = Arc::new(MockTool::new(
        "question",
        "red",
        Duration::ZERO,
        Arc::new(Mutex::new(Vec::new())),
    ));
    runner.tools_mut().register(question_tool);

    let result = runner
        .run_turn(Some("pick a color"), CancellationToken::new())
        .await
        .unwrap();
    match result {
        TurnResult::QuestionAsked {
            question_tool_call,
            steps,
            ..
        } => {
            assert_eq!(steps, 1);
            assert_eq!(question_tool_call.name, "question");
            assert_eq!(question_tool_call.id, "call-q");
        }
        other => panic!("expected QuestionAsked, got {other:?}"),
    }

    // The question tool must NOT have been executed.
    let messages = runner.messages();
    assert_eq!(messages.len(), 2); // user + assistant only
    assert_eq!(messages[1].tool_calls[0].name, "question");
}

// ---------------------------------------------------------------------------
// Cancellation
// ---------------------------------------------------------------------------

#[tokio::test]
async fn test_cancelled_before_start_returns_cancelled() {
    let dir = TempDir::new().unwrap();
    let (mut runner, _, _) = test_runner(dir.path());

    let token = CancellationToken::new();
    token.cancel();
    let err = runner.run_turn(Some("hello"), token).await.unwrap_err();
    assert!(matches!(err, AgentError::Cancelled));
}

#[tokio::test]
async fn test_cancellation_aborts_mid_stream() {
    let dir = TempDir::new().unwrap();
    let (mut runner, provider, _bus) = test_runner(dir.path());

    // Chunk 1 arrives immediately; chunk 2 is delayed, giving the cancel
    // handler a chance to run between chunks.
    provider.queue_turn(ScriptedTurn {
        content: vec!["chunk-1".into(), "chunk-2".into()],
        delay_ms: 500,
        ..Default::default()
    });

    let token = CancellationToken::new();
    let token_clone = token.clone();
    let handle = tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(50)).await;
        token_clone.cancel();
    });

    let err = runner.run_turn(Some("stream me"), token).await.unwrap_err();
    handle.await.expect("cancel task joined");
    assert!(matches!(err, AgentError::Cancelled));

    // The provider still saw exactly one request (no turn 2).
    assert_eq!(provider.requests().len(), 1);
}

// ---------------------------------------------------------------------------
// Unbounded tool cycles
// ---------------------------------------------------------------------------

#[tokio::test]
async fn test_turn_completes_after_more_than_fifty_tool_cycles() {
    let dir = TempDir::new().unwrap();
    let (mut runner, provider, _bus) = test_runner_with_config(
        dir.path(),
        RunnerConfig {
            max_steps: 100,
            ..Default::default()
        },
    );
    const TOOL_CYCLES: usize = 51;

    for index in 0..TOOL_CYCLES {
        provider.queue_turn(ScriptedTurn {
            tool_calls: vec![ToolCall {
                id: format!("call-{index}"),
                name: "read".to_string(),
                arguments: json!({ "path": "README.md" }),
            }],
            ..Default::default()
        });
    }
    provider.queue_turn(ScriptedTurn {
        content: vec!["finished after many tool calls".into()],
        ..Default::default()
    });
    runner.tools_mut().register(Arc::new(MockTool::new(
        "read",
        "ok",
        Duration::ZERO,
        Arc::new(Mutex::new(Vec::new())),
    )));

    let result = runner
        .run_turn(Some("keep reading"), CancellationToken::new())
        .await
        .expect("turn should continue beyond fifty steps");
    match result {
        TurnResult::Completed {
            final_message,
            steps,
            ..
        } => {
            assert_eq!(steps, TOOL_CYCLES + 1);
            assert_eq!(final_message.content, "finished after many tool calls");
        }
        other => panic!("expected completed turn, got {other:?}"),
    }
    assert_eq!(provider.requests().len(), TOOL_CYCLES + 1);
}

// ---------------------------------------------------------------------------
// Event bus observability
// ---------------------------------------------------------------------------

#[tokio::test]
async fn test_event_bus_receives_streaming_and_tool_lifecycle_events() {
    let dir = TempDir::new().unwrap();
    let (mut runner, provider, event_bus) = test_runner(dir.path());

    provider.queue_turn(ScriptedTurn {
        thinking: vec!["thinking part".into()],
        content: vec!["hello ".into(), "world".into()],
        tool_calls: vec![ToolCall {
            id: "call-1".to_string(),
            name: "read".to_string(),
            arguments: json!({ "path": "x.txt" }),
        }],
        ..Default::default()
    });
    provider.queue_turn(ScriptedTurn {
        content: vec!["done".into()],
        ..Default::default()
    });
    let read_tool = Arc::new(MockTool::new(
        "read",
        "ok",
        Duration::ZERO,
        Arc::new(Mutex::new(Vec::new())),
    ));
    runner.tools_mut().register(read_tool);

    let mut rx = event_bus.subscribe();
    let result = runner
        .run_turn(Some("say hi"), CancellationToken::new())
        .await
        .unwrap();
    match result {
        TurnResult::Completed { .. } => {}
        other => panic!("expected Completed, got {other:?}"),
    }

    let events = collect_events(&mut rx).await;
    let mut types = Vec::new();
    for event in &events {
        types.push(match event {
            SystemEvent::ThinkingDelta { .. } => "thinking_delta",
            SystemEvent::TokenDelta { .. } => "token_delta",
            SystemEvent::ToolStarted { .. } => "tool_started",
            SystemEvent::ToolCompleted { .. } => "tool_completed",
            SystemEvent::StepProgress { .. } => "step_progress",
            _ => "other",
        });
    }
    assert!(
        types.contains(&"thinking_delta"),
        "thinking deltas observed: {types:?}"
    );
    assert!(
        types.contains(&"token_delta"),
        "token deltas observed: {types:?}"
    );
    assert_eq!(
        types.iter().filter(|t| **t == "tool_started").count(),
        1,
        "exactly one ToolStarted"
    );
    assert_eq!(
        types.iter().filter(|t| **t == "tool_completed").count(),
        1,
        "exactly one ToolCompleted"
    );

    // The native stream announces the call before its arguments complete.
    let pending = events.iter().position(|e| {
        matches!(e, SystemEvent::ToolCallPending { tool_name, call_id, .. } if tool_name == "read" && call_id == "call-1")
    });
    let started = events
        .iter()
        .position(|e| matches!(e, SystemEvent::ToolStarted { .. }));
    assert!(
        pending.is_some() && pending < started,
        "pending before started: {types:?}"
    );

    // Tool lifecycle carries the call id and tool name.
    assert!(events.iter().any(|e| {
        matches!(
            e,
            SystemEvent::ToolStarted { tool_name, call_id, .. }
                if tool_name == "read" && call_id == "call-1"
        )
    }));

    // The provider saw two requests: turn 1 with the user message, turn 2
    // with the assistant's tool-call message and the tool result in its
    // history.
    let requests = provider.requests();
    assert_eq!(requests.len(), 2);
    assert_eq!(requests[0].messages.len(), 2);
    assert_eq!(requests[0].messages[0].role, Role::System);
    assert_eq!(requests[0].messages[1].role, Role::User);
    assert!(
        requests[1]
            .messages
            .iter()
            .any(|m| matches!(m.role, Role::Assistant) && !m.tool_calls.is_empty())
    );
    assert!(
        requests[1]
            .messages
            .iter()
            .any(|m| matches!(m.role, Role::Tool))
    );
}

#[path = "runner_steer_tests.rs"]
mod runner_steer_tests;
