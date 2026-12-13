use std::collections::VecDeque;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use async_trait::async_trait;
use futures_util::stream;
use mahcode_core::{
    EventBus, Message, MessageId, Session, SessionId, ToolCall,
    tool::{AsyncTool, BoxFuture, ToolContext, ToolError, ToolRegistry},
};
use mahcode_provider::{
    BoxStreamChunk, CompletionRequest, LlmProvider, ProviderError, StreamChunk, ToolCallDelta,
};
use serde_json::json;
use tempfile::TempDir;

use crate::context::{ContextAssembler, ContextConfig};
use crate::runner::{CancellationToken, RunnerConfig, SessionRunner, SteerInput, TurnResult};

use super::StopReason;
use super::{
    ChildControlRegistry, ChildControlResult, ChildRunState, MAX_CHILD_INSPECTION_MESSAGES,
};

#[path = "child_control_prepared_tests.rs"]
mod prepared_tests;

#[derive(Clone)]
enum Reply {
    Pending,
    Text(&'static str),
    ToolThenText(&'static str),
    DelayedText(&'static str),
}

#[derive(Clone)]
struct ScriptProvider {
    replies: Arc<Mutex<VecDeque<Reply>>>,
    requests: Arc<Mutex<Vec<CompletionRequest>>>,
}

impl ScriptProvider {
    fn new(replies: impl IntoIterator<Item = Reply>) -> Self {
        Self {
            replies: Arc::new(Mutex::new(replies.into_iter().collect())),
            requests: Arc::new(Mutex::new(Vec::new())),
        }
    }

    fn request_count(&self) -> usize {
        self.requests.lock().unwrap().len()
    }

    fn requests(&self) -> Vec<CompletionRequest> {
        self.requests.lock().unwrap().clone()
    }
}

#[async_trait]
impl LlmProvider for ScriptProvider {
    fn provider_name(&self) -> &'static str {
        "child-control-test"
    }

    async fn stream(&self, request: &CompletionRequest) -> Result<BoxStreamChunk, ProviderError> {
        self.requests.lock().unwrap().push(request.clone());
        let reply = self
            .replies
            .lock()
            .unwrap()
            .pop_front()
            .unwrap_or(Reply::Text("done"));
        let chunks = match reply {
            Reply::Pending => return Ok(Box::pin(stream::pending())),
            Reply::Text(text) => vec![
                Ok(StreamChunk::Content(text.to_string())),
                Ok(StreamChunk::Done(None)),
            ],
            Reply::ToolThenText(text) => vec![
                Ok(StreamChunk::ToolCall(ToolCallDelta {
                    index: 0,
                    id: Some("call_once".to_string()),
                    name: Some("slow_tool".to_string()),
                    arguments_delta: "{}".to_string(),
                })),
                Ok(StreamChunk::Content(text.to_string())),
                Ok(StreamChunk::Done(None)),
            ],
            Reply::DelayedText(text) => {
                let chunks = vec![
                    Ok(StreamChunk::Content(text.to_string())),
                    Ok(StreamChunk::Done(None)),
                ];
                return Ok(Box::pin(stream::unfold(
                    (chunks.into_iter(), false),
                    |(mut chunks, delayed)| async move {
                        if !delayed {
                            tokio::time::sleep(Duration::from_millis(80)).await;
                        }
                        chunks.next().map(|chunk| (chunk, (chunks, true)))
                    },
                )));
            }
        };
        Ok(Box::pin(stream::iter(chunks)))
    }
}

#[derive(Clone)]
struct SlowTool {
    calls: Arc<Mutex<usize>>,
}

impl AsyncTool for SlowTool {
    fn name(&self) -> &str {
        "slow_tool"
    }

    fn description(&self) -> &str {
        "test tool that waits for cancellation"
    }

    fn parameters_schema(&self) -> serde_json::Value {
        json!({"type":"object"})
    }

    fn execute<'a>(
        &'a self,
        ctx: &'a ToolContext,
        _call_id: &'a str,
        _args: serde_json::Value,
    ) -> BoxFuture<'a, Result<mahcode_core::ToolResult, ToolError>> {
        Box::pin(async move {
            *self.calls.lock().unwrap() += 1;
            loop {
                if ctx.is_cancelled() {
                    return Err(ToolError::Cancelled);
                }
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
        })
    }
}

fn runner(
    id: SessionId,
    parent: Option<SessionId>,
    provider: Arc<dyn LlmProvider>,
    tools: ToolRegistry,
    workspace: &TempDir,
) -> SessionRunner {
    let mut session = Session::new("coder", "subagent", parent);
    session.id = id;
    let assembler = ContextAssembler::new(ContextConfig {
        system_prompt: None,
        instruction_files: Vec::new(),
        workspace_root: workspace.path().to_path_buf(),
        max_context_tokens: usize::MAX,
        model: Some("test-model".to_string()),
        thinking: None,
        inference_session_id: None,
    })
    .with_messages(vec![mahcode_core::Message::user(id, "prior history")]);
    SessionRunner::new(
        session,
        provider,
        tools,
        EventBus::new(32),
        assembler,
        RunnerConfig::default(),
    )
}

fn child_session(parent: SessionId) -> (Session, SessionId) {
    let session = Session::new("coder", "subagent", Some(parent));
    let id = session.id;
    (session, id)
}

async fn wait_for_state(handle: &super::ChildControlHandle, expected: ChildRunState) {
    tokio::time::timeout(Duration::from_secs(2), async {
        loop {
            if handle.state() == expected {
                break;
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .expect("child reached expected state");
}

fn steer_input(content: &str) -> (SteerInput, tokio::sync::oneshot::Receiver<bool>) {
    let (persistence_request, persistence_rx) =
        tokio::sync::oneshot::channel::<tokio::sync::oneshot::Sender<bool>>();
    tokio::spawn(async move {
        if let Ok(persisted_tx) = persistence_rx.await {
            let _ = persisted_tx.send(true);
        }
    });
    let (acknowledgment, ack_rx) = tokio::sync::oneshot::channel();
    (
        SteerInput {
            id: MessageId::new(),
            content: content.to_string(),
            skill_context: String::new(),
            persistence_request,
            acknowledgment,
            interrupt: false,
        },
        ack_rx,
    )
}

#[tokio::test]
async fn steer_is_queued_and_applied_at_the_next_runner_boundary() {
    let workspace = TempDir::new().unwrap();
    let parent = SessionId::new();
    let (_, child) = child_session(parent);
    let provider = Arc::new(ScriptProvider::new([
        Reply::ToolThenText("tool continued"),
        Reply::DelayedText("first answer"),
        Reply::Text("steer applied"),
    ]));
    let mut tools = ToolRegistry::new();
    tools.register(Arc::new(EchoTool));
    let registry = ChildControlRegistry::new();
    let handle = registry
        .spawn(
            parent,
            child,
            runner(child, Some(parent), provider.clone(), tools, &workspace),
            "initial task".to_string(),
            None,
        )
        .unwrap();
    tokio::time::timeout(Duration::from_secs(1), async {
        while provider.request_count() < 2 {
            tokio::time::sleep(Duration::from_millis(2)).await;
        }
    })
    .await
    .unwrap();
    let (input, applied) = steer_input("steer now");
    assert_eq!(handle.steer(input).await, ChildControlResult::Accepted);
    assert!(
        tokio::time::timeout(Duration::from_secs(1), applied)
            .await
            .unwrap()
            .unwrap()
    );
    wait_for_state(&handle, ChildRunState::Completed).await;
    let requests = provider.requests();
    assert_eq!(requests.len(), 3);
    assert!(
        requests[2]
            .messages
            .iter()
            .any(|message| message.content == "steer now")
    );
}

#[derive(Clone)]
struct EchoTool;

impl AsyncTool for EchoTool {
    fn name(&self) -> &str {
        "slow_tool"
    }
    fn description(&self) -> &str {
        "echoes for test"
    }
    fn parameters_schema(&self) -> serde_json::Value {
        json!({"type":"object"})
    }
    fn execute<'a>(
        &'a self,
        _ctx: &'a ToolContext,
        _call_id: &'a str,
        _args: serde_json::Value,
    ) -> BoxFuture<'a, Result<mahcode_core::ToolResult, ToolError>> {
        Box::pin(async {
            Ok(mahcode_core::ToolResult {
                call_id: "call_once".into(),
                output: "ok".into(),
                is_error: false,
                images: Vec::new(),
            })
        })
    }
}

#[tokio::test]
async fn interrupt_injects_and_resumes_same_session_history() {
    let workspace = TempDir::new().unwrap();
    let parent = SessionId::new();
    let (_, child) = child_session(parent);
    let provider = Arc::new(ScriptProvider::new([
        Reply::Pending,
        Reply::Text("resumed"),
    ]));
    let registry = ChildControlRegistry::new();
    let handle = registry
        .spawn(
            parent,
            child,
            runner(
                child,
                Some(parent),
                provider.clone(),
                ToolRegistry::new(),
                &workspace,
            ),
            "initial".into(),
            None,
        )
        .unwrap();
    if tokio::time::timeout(Duration::from_secs(1), async {
        while provider.request_count() == 0 {
            tokio::task::yield_now().await;
        }
    })
    .await
    .is_err()
    {
        panic!(
            "provider did not start: state={:?}, outcome={:?}",
            handle.state(),
            handle.latest_outcome().await
        );
    }
    assert_eq!(
        handle.interrupt_and_inject("change direction".into()).await,
        ChildControlResult::Accepted
    );
    let interrupted_run = handle.wait_for_run(1).await.unwrap();
    assert_eq!(interrupted_run.state, ChildRunState::Restarting);
    assert_eq!(
        interrupted_run.outcome,
        Some(super::ChildRunOutcome::Cancelled)
    );
    wait_for_state(&handle, ChildRunState::Completed).await;
    assert_eq!(handle.child_session_id(), child);
    let history = handle.latest_messages(20).unwrap();
    assert!(history.iter().any(|message| message.content == "initial"));
    assert!(
        history
            .iter()
            .any(|message| message.content == "change direction")
    );
    assert!(
        provider.requests()[1]
            .messages
            .iter()
            .any(|message| message.content == "change direction")
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn cancel_is_child_local_and_resume_uses_same_id_and_transcript() {
    let workspace = TempDir::new().unwrap();
    let parent = SessionId::new();
    let (_, child) = child_session(parent);
    let parent_token = CancellationToken::new();
    let provider = Arc::new(ScriptProvider::new([
        Reply::Pending,
        Reply::Pending,
        Reply::Text("after interruption"),
    ]));
    let registry = ChildControlRegistry::new();
    let handle = registry
        .spawn(
            parent,
            child,
            runner(
                child,
                Some(parent),
                provider.clone(),
                ToolRegistry::new(),
                &workspace,
            ),
            "first".into(),
            Some(parent_token.clone()),
        )
        .unwrap();
    tokio::time::timeout(Duration::from_secs(1), async {
        while provider.request_count() == 0 {
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();
    assert_eq!(
        handle
            .resume("must not overlap the active run".into())
            .await,
        ChildControlResult::Rejected
    );
    assert_eq!(handle.cancel().await, ChildControlResult::Accepted);
    let cancelled_snapshot = handle.latest_run().await;
    assert_eq!(cancelled_snapshot.state, ChildRunState::Stopped);
    assert_eq!(
        cancelled_snapshot.outcome,
        Some(super::ChildRunOutcome::Cancelled)
    );
    wait_for_state(&handle, ChildRunState::Stopped).await;
    assert!(
        !parent_token.is_cancelled(),
        "child cancellation must not cancel parent"
    );
    let prior_run = handle.latest_run().await.run_generation;
    assert_eq!(
        handle.resume("continue".into()).await,
        ChildControlResult::Accepted
    );
    tokio::time::timeout(Duration::from_secs(1), async {
        while provider.request_count() < 2 {
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();
    let active_run = handle.latest_run().await;
    assert!(active_run.run_generation > prior_run);
    assert_eq!(active_run.state, ChildRunState::Running);
    assert!(
        active_run.outcome.is_none(),
        "new runs clear stale outcomes"
    );
    let prior_snapshot = handle.wait_for_run(prior_run).await.unwrap();
    assert_eq!(prior_snapshot.state, ChildRunState::Stopped);
    assert_eq!(
        prior_snapshot.outcome,
        Some(super::ChildRunOutcome::Cancelled)
    );
    assert_eq!(
        handle
            .interrupt_and_inject("finish after steer".into())
            .await,
        ChildControlResult::Accepted
    );
    wait_for_state(&handle, ChildRunState::Completed).await;
    assert_eq!(handle.child_session_id(), child);
    let messages = handle.latest_messages(20).unwrap();
    assert!(messages.iter().any(|message| message.content == "first"));
    assert!(messages.iter().any(|message| message.content == "continue"));
    assert!(
        messages
            .iter()
            .any(|message| message.content == "finish after steer")
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn interrupt_restart_cannot_be_retired_between_turns() {
    let workspace = TempDir::new().unwrap();
    let parent = SessionId::new();
    let (_, child) = child_session(parent);
    let provider = Arc::new(ScriptProvider::new([Reply::Pending, Reply::Pending]));
    let registry = ChildControlRegistry::new();
    let handle = registry
        .spawn(
            parent,
            child,
            runner(
                child,
                Some(parent),
                provider.clone(),
                ToolRegistry::new(),
                &workspace,
            ),
            "initial".into(),
            None,
        )
        .unwrap();
    tokio::time::timeout(Duration::from_secs(1), async {
        while provider.request_count() == 0 {
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();

    assert_eq!(
        handle
            .interrupt_and_inject("continue on the new direction".into())
            .await,
        ChildControlResult::Accepted
    );
    assert!(
        !registry.remove_if_current(&handle).await.unwrap(),
        "automatic restart must remain nonterminal during its boundary"
    );
    tokio::time::timeout(Duration::from_secs(1), async {
        while provider.request_count() < 2 {
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();
    assert_eq!(handle.state(), ChildRunState::Running);
    assert_eq!(handle.cancel().await, ChildControlResult::Accepted);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn wait_for_run_observes_published_terminal_snapshot_and_is_cancellation_safe() {
    let workspace = TempDir::new().unwrap();
    let parent = SessionId::new();
    let (_, child) = child_session(parent);
    let provider = Arc::new(ScriptProvider::new([Reply::Pending]));
    let registry = ChildControlRegistry::new();
    let handle = registry
        .spawn(
            parent,
            child,
            runner(
                child,
                Some(parent),
                provider.clone(),
                ToolRegistry::new(),
                &workspace,
            ),
            "initial".into(),
            None,
        )
        .unwrap();
    tokio::time::timeout(Duration::from_secs(1), async {
        while provider.request_count() == 0 {
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();

    let cancelled_waiter = handle.clone();
    let waiter = tokio::spawn(async move { cancelled_waiter.wait_for_run(1).await });
    waiter.abort();
    assert_eq!(handle.state(), ChildRunState::Running);

    assert_eq!(handle.cancel().await, ChildControlResult::Accepted);
    let snapshot = handle.wait_for_run(1).await.unwrap();
    assert_eq!(snapshot.run_generation, 1);
    assert_eq!(snapshot.state, ChildRunState::Stopped);
    assert_eq!(snapshot.outcome, Some(super::ChildRunOutcome::Cancelled));
}

#[test]
fn rejected_interrupts_do_not_schedule_a_followup_turn() {
    let session = SessionId::new();
    let completed = Ok(TurnResult::Completed {
        final_message: Message::assistant(session, "already done"),
        steps: 1,
        total_usage: mahcode_core::TokenUsage::default(),
    });
    let question = Ok(TurnResult::QuestionAsked {
        question_tool_call: ToolCall {
            id: "question-call".into(),
            name: "question".into(),
            arguments: json!({}),
        },
        message_id: MessageId::new(),
        steps: 1,
    });
    let mut next_input = Some(super::QueuedInput::Legacy("must be discarded".to_string()));
    assert!(!super::preserve_interrupt_input(
        &mut next_input,
        Some(StopReason::Interrupt),
        &completed
    ));
    assert!(next_input.is_none());
    let mut next_input = Some(super::QueuedInput::Legacy(
        "must also be discarded".to_string(),
    ));
    assert!(!super::preserve_interrupt_input(
        &mut next_input,
        Some(StopReason::Interrupt),
        &question
    ));
    assert!(next_input.is_none());
    let mut next_input = Some(super::QueuedInput::Legacy("accepted".to_string()));
    assert!(super::preserve_interrupt_input(
        &mut next_input,
        Some(StopReason::Interrupt),
        &Err(crate::error::AgentError::Cancelled)
    ));
    assert!(matches!(next_input, Some(super::QueuedInput::Legacy(text)) if text == "accepted"));
}

#[tokio::test]
async fn parent_cancellation_stops_child_but_preserves_it_for_explicit_resume() {
    let workspace = TempDir::new().unwrap();
    let parent = SessionId::new();
    let (_, child) = child_session(parent);
    let parent_token = CancellationToken::new();
    let provider = Arc::new(ScriptProvider::new([
        Reply::Pending,
        Reply::Text("resumed"),
    ]));
    let registry = ChildControlRegistry::new();
    let handle = registry
        .spawn(
            parent,
            child,
            runner(
                child,
                Some(parent),
                provider.clone(),
                ToolRegistry::new(),
                &workspace,
            ),
            "task".into(),
            Some(parent_token.clone()),
        )
        .unwrap();
    tokio::time::timeout(Duration::from_secs(1), async {
        while provider.request_count() == 0 {
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();
    parent_token.cancel();
    wait_for_state(&handle, ChildRunState::Stopped).await;
    assert_eq!(handle.latest_messages(1).unwrap()[0].content, "task");
    assert_eq!(
        handle
            .resume("explicitly resume after parent shutdown".into())
            .await,
        ChildControlResult::Accepted
    );
    wait_for_state(&handle, ChildRunState::Completed).await;
    assert!(
        handle
            .latest_messages(MAX_CHILD_INSPECTION_MESSAGES)
            .unwrap()
            .iter()
            .any(|message| message.content == "resumed")
    );
}

#[tokio::test]
async fn interrupted_tool_call_is_closed_with_error_and_never_replayed() {
    let workspace = TempDir::new().unwrap();
    let parent = SessionId::new();
    let (_, child) = child_session(parent);
    let calls = Arc::new(Mutex::new(0));
    let mut tools = ToolRegistry::new();
    tools.register(Arc::new(SlowTool {
        calls: Arc::clone(&calls),
    }));
    let provider = Arc::new(ScriptProvider::new([
        Reply::ToolThenText("unused"),
        Reply::Text("resumed"),
    ]));
    let registry = ChildControlRegistry::new();
    let handle = registry
        .spawn(
            parent,
            child,
            runner(child, Some(parent), provider.clone(), tools, &workspace),
            "task".into(),
            None,
        )
        .unwrap();
    tokio::time::timeout(Duration::from_secs(1), async {
        while *calls.lock().unwrap() == 0 {
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();
    assert_eq!(
        handle
            .interrupt_and_inject("inspect before retry".into())
            .await,
        ChildControlResult::Accepted
    );
    wait_for_state(&handle, ChildRunState::Completed).await;
    assert_eq!(*calls.lock().unwrap(), 1);
    let messages = handle.latest_messages(20).unwrap();
    assert!(
        messages.iter().any(|message| message
            .tool_results
            .iter()
            .any(|result| result.call_id == "call_once"
                && result.is_error
                && result.output.contains("Inspect the current state")))
    );
    assert_eq!(provider.request_count(), 2);
}

#[tokio::test]
async fn live_snapshot_updates_before_child_completion_and_authorization_is_scoped() {
    let workspace = TempDir::new().unwrap();
    let parent = SessionId::new();
    let unrelated = SessionId::new();
    let (_, child) = child_session(parent);
    let provider = Arc::new(ScriptProvider::new([Reply::Pending]));
    let registry = ChildControlRegistry::new();
    let handle = registry
        .spawn(
            parent,
            child,
            runner(
                child,
                Some(parent),
                provider.clone(),
                ToolRegistry::new(),
                &workspace,
            ),
            "live prompt".into(),
            None,
        )
        .unwrap();
    tokio::time::timeout(Duration::from_secs(1), async {
        while provider.request_count() == 0 {
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();
    assert!(
        handle
            .latest_messages(20)
            .unwrap()
            .iter()
            .any(|message| message.content == "live prompt")
    );
    assert!(
        handle
            .latest_messages(20)
            .unwrap()
            .iter()
            .any(|message| message.content == "prior history")
    );
    assert_eq!(registry.list_authorized(parent).unwrap().len(), 1);
    assert!(registry.get_authorized(unrelated, child).is_err());
    assert!(handle.latest_messages(0).is_err());
    assert!(
        handle
            .latest_messages(MAX_CHILD_INSPECTION_MESSAGES + 1)
            .is_err()
    );
    assert!(!handle.latest_messages(1).unwrap().is_empty());
    let _ = handle.cancel().await;
}

#[tokio::test]
async fn stale_generation_cleanup_cannot_remove_a_new_registration() {
    let workspace = TempDir::new().unwrap();
    let parent = SessionId::new();
    let (_, child) = child_session(parent);
    let registry = ChildControlRegistry::new();
    let old_provider = Arc::new(ScriptProvider::new([Reply::Pending]));
    let old = registry
        .spawn(
            parent,
            child,
            runner(
                child,
                Some(parent),
                old_provider.clone(),
                ToolRegistry::new(),
                &workspace,
            ),
            "old generation".into(),
            None,
        )
        .unwrap();
    tokio::time::timeout(Duration::from_secs(1), async {
        while old_provider.request_count() == 0 {
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();
    assert_eq!(old.cancel().await, ChildControlResult::Accepted);
    wait_for_state(&old, ChildRunState::Stopped).await;
    assert!(registry.remove_if_current(&old).await.unwrap());
    assert_eq!(
        old.resume("retired handle".into()).await,
        ChildControlResult::Rejected
    );

    let new_provider = Arc::new(ScriptProvider::new([Reply::Pending]));
    let current = registry
        .spawn(
            parent,
            child,
            runner(
                child,
                Some(parent),
                new_provider.clone(),
                ToolRegistry::new(),
                &workspace,
            ),
            "new generation".into(),
            None,
        )
        .unwrap();
    tokio::time::timeout(Duration::from_secs(1), async {
        while new_provider.request_count() == 0 {
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();
    assert_ne!(old.generation(), current.generation());
    assert!(!registry.remove_if_current(&old).await.unwrap());
    assert_eq!(
        registry.get_authorized(parent, child).unwrap().generation(),
        current.generation()
    );
    let _ = current.cancel().await;
}

#[tokio::test]
async fn remove_and_resume_are_serialized_for_the_same_handle() {
    let workspace = TempDir::new().unwrap();
    let parent = SessionId::new();
    let (_, child) = child_session(parent);
    let provider = Arc::new(ScriptProvider::new([Reply::Pending, Reply::Pending]));
    let registry = ChildControlRegistry::new();
    let handle = registry
        .spawn(
            parent,
            child,
            runner(
                child,
                Some(parent),
                provider.clone(),
                ToolRegistry::new(),
                &workspace,
            ),
            "task".into(),
            None,
        )
        .unwrap();
    tokio::time::timeout(Duration::from_secs(1), async {
        while provider.request_count() == 0 {
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();
    assert_eq!(handle.cancel().await, ChildControlResult::Accepted);
    wait_for_state(&handle, ChildRunState::Stopped).await;

    let (removed, resumed) = tokio::join!(
        registry.remove_if_current(&handle),
        handle.resume("resume concurrently".into())
    );
    let removed = removed.unwrap();
    match resumed {
        ChildControlResult::Accepted => {
            assert!(!removed, "a resumed child must remain registered");
            assert_eq!(handle.state(), ChildRunState::Running);
            assert_eq!(handle.cancel().await, ChildControlResult::Accepted);
        }
        ChildControlResult::Rejected => {
            assert!(removed, "a removed child must reject resume");
            assert_eq!(handle.state(), ChildRunState::Retired);
            assert!(registry.get_authorized(parent, child).is_err());
        }
    }
}

#[tokio::test]
async fn latest_messages_returns_newest_n_in_chronological_order() {
    let workspace = TempDir::new().unwrap();
    let parent = SessionId::new();
    let (_, child) = child_session(parent);
    let provider = Arc::new(ScriptProvider::new([Reply::ToolThenText("tool response")]));
    let mut tools = ToolRegistry::new();
    tools.register(Arc::new(EchoTool));
    let registry = ChildControlRegistry::new();
    let handle = registry
        .spawn(
            parent,
            child,
            runner(child, Some(parent), provider, tools, &workspace),
            "start".into(),
            None,
        )
        .unwrap();
    wait_for_state(&handle, ChildRunState::Completed).await;
    let all = handle
        .latest_messages(MAX_CHILD_INSPECTION_MESSAGES)
        .unwrap();
    let latest = handle.latest_messages(2).unwrap();
    assert!(all.len() > latest.len());
    assert_eq!(latest, all[all.len() - 2..]);
    assert_eq!(latest[0].role, mahcode_core::Role::Tool);
    assert_eq!(latest[1].role, mahcode_core::Role::Assistant);
}

#[test]
fn interrupted_calls_in_restored_context_history_are_closed() {
    let workspace = TempDir::new().unwrap();
    let parent = SessionId::new();
    let (mut session, child) = child_session(parent);
    session.id = child;
    let mut assistant = Message::assistant(child, "calling tool");
    assistant.tool_calls.push(ToolCall {
        id: "restored_call".into(),
        name: "write".into(),
        arguments: json!({"path":"file.txt"}),
    });
    let assembler = ContextAssembler::new(ContextConfig {
        system_prompt: None,
        instruction_files: Vec::new(),
        workspace_root: workspace.path().to_path_buf(),
        max_context_tokens: usize::MAX,
        model: Some("test-model".to_string()),
        thinking: None,
        inference_session_id: None,
    })
    .with_messages(vec![Message::user(child, "old task"), assistant]);
    let mut runner = SessionRunner::new(
        session,
        Arc::new(ScriptProvider::new([])),
        ToolRegistry::new(),
        EventBus::new(32),
        assembler,
        RunnerConfig::default(),
    );
    assert_eq!(
        runner.close_interrupted_tool_calls("resuming restored run"),
        1
    );
    let closed = &runner.messages()[0];
    assert_eq!(closed.tool_results[0].call_id, "restored_call");
    assert!(closed.tool_results[0].is_error);
    assert!(
        closed.tool_results[0]
            .output
            .contains("Inspect the current state")
    );
}

#[path = "child_control_inspection_tests.rs"]
mod inspection_tests;
