use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use async_trait::async_trait;
use futures_util::stream;
use mahcode_core::{
    EventBus, Message, Session, SessionId, SessionStatus, ToolResult, tool::ToolRegistry,
};
use mahcode_provider::{
    BoxStreamChunk, CompletionRequest, LlmProvider, ProviderError, StreamChunk, ToolCallDelta,
};
use mahcode_tools::question::QuestionTool;
use tempfile::TempDir;

use super::super::control_runtime::{
    monitor_child, register_child, run_foreground_registered, spawn_background_registered,
    wait_for_final_run, wait_for_started_run,
};
use super::super::{
    BackgroundSubagentResult, BackgroundSubagentResultSink, ChildControlRegistry, ContextAssembler,
    ContextConfig, RunnerConfig, SessionRunner,
};
use crate::runner::CancellationToken;

struct FinalAnswerProvider;

#[async_trait]
impl LlmProvider for FinalAnswerProvider {
    fn provider_name(&self) -> &'static str {
        "subagent-control-tests"
    }

    async fn stream(&self, _request: &CompletionRequest) -> Result<BoxStreamChunk, ProviderError> {
        Ok(Box::pin(stream::iter([
            Ok(StreamChunk::Content("finished answer".into())),
            Ok(StreamChunk::Done(None)),
        ])))
    }
}

struct DropObservedProvider(Arc<std::sync::atomic::AtomicBool>);

impl Drop for DropObservedProvider {
    fn drop(&mut self) {
        self.0.store(true, Ordering::SeqCst);
    }
}

#[async_trait]
impl LlmProvider for DropObservedProvider {
    fn provider_name(&self) -> &'static str {
        "drop-observed-child-test"
    }

    async fn stream(&self, _request: &CompletionRequest) -> Result<BoxStreamChunk, ProviderError> {
        Ok(Box::pin(stream::iter([
            Ok(StreamChunk::Content("finished answer".into())),
            Ok(StreamChunk::Done(None)),
        ])))
    }
}

struct PendingThenFinalProvider(AtomicUsize);

#[async_trait]
impl LlmProvider for PendingThenFinalProvider {
    fn provider_name(&self) -> &'static str {
        "pending-then-final-child-test"
    }

    async fn stream(&self, _request: &CompletionRequest) -> Result<BoxStreamChunk, ProviderError> {
        if self.0.fetch_add(1, Ordering::SeqCst) == 0 {
            Ok(Box::pin(stream::pending()))
        } else {
            Ok(Box::pin(stream::iter([
                Ok(StreamChunk::Content("resumed final".into())),
                Ok(StreamChunk::Done(None)),
            ])))
        }
    }
}

struct FailingProvider;

#[async_trait]
impl LlmProvider for FailingProvider {
    fn provider_name(&self) -> &'static str {
        "failing-child-test"
    }

    async fn stream(&self, _request: &CompletionRequest) -> Result<BoxStreamChunk, ProviderError> {
        Err(ProviderError::Other("child provider failed".into()))
    }
}

struct QuestionProvider;

#[async_trait]
impl LlmProvider for QuestionProvider {
    fn provider_name(&self) -> &'static str {
        "question-child-test"
    }

    async fn stream(&self, _request: &CompletionRequest) -> Result<BoxStreamChunk, ProviderError> {
        Ok(Box::pin(stream::iter([
            Ok(StreamChunk::ToolCall(ToolCallDelta {
                index: 0,
                id: Some("question-call".into()),
                name: Some("question".into()),
                arguments_delta: "{}".into(),
            })),
            Ok(StreamChunk::Done(None)),
        ])))
    }
}

#[derive(Default)]
struct CapturingSink {
    transcript: Mutex<Vec<Message>>,
    status: Mutex<Option<SessionStatus>>,
    result: Mutex<Option<BackgroundSubagentResult>>,
}

impl BackgroundSubagentResultSink for CapturingSink {
    fn store_child_transcript(
        &self,
        _child_session_id: SessionId,
        messages: &[Message],
    ) -> Result<(), String> {
        *self.transcript.lock().unwrap() = messages.to_vec();
        Ok(())
    }

    fn complete_child_session(
        &self,
        _child_session_id: SessionId,
        status: SessionStatus,
    ) -> Result<(), String> {
        *self.status.lock().unwrap() = Some(status);
        Ok(())
    }

    fn store(&self, result: BackgroundSubagentResult) -> Result<(), String> {
        *self.result.lock().unwrap() = Some(result);
        Ok(())
    }
}

#[derive(Default)]
struct FailOnceReportSink {
    inner: CapturingSink,
    attempts: AtomicUsize,
    delivered: AtomicUsize,
}

impl BackgroundSubagentResultSink for FailOnceReportSink {
    fn store_child_transcript(
        &self,
        child_session_id: SessionId,
        messages: &[Message],
    ) -> Result<(), String> {
        self.inner
            .store_child_transcript(child_session_id, messages)
    }

    fn complete_child_session(
        &self,
        child_session_id: SessionId,
        status: SessionStatus,
    ) -> Result<(), String> {
        self.inner.complete_child_session(child_session_id, status)
    }

    fn store(&self, result: BackgroundSubagentResult) -> Result<(), String> {
        if self.attempts.fetch_add(1, Ordering::SeqCst) == 0 {
            return Err("transient persistence failure".into());
        }
        self.delivered.fetch_add(1, Ordering::SeqCst);
        self.inner.store(result)
    }
}

fn runner(
    session: Session,
    history: Vec<Message>,
    bus: EventBus,
    workspace: &TempDir,
) -> SessionRunner {
    SessionRunner::new(
        session,
        Arc::new(FinalAnswerProvider),
        ToolRegistry::new(),
        bus,
        ContextAssembler::new(ContextConfig {
            system_prompt: Some("test child".into()),
            instruction_files: Vec::new(),
            workspace_root: workspace.path().to_path_buf(),
            max_context_tokens: usize::MAX,
            model: Some("test-model".into()),
            thinking: None,
            inference_session_id: None,
        })
        .with_messages(history),
        RunnerConfig::default(),
    )
}

async fn wait_for_status(sink: &CapturingSink, status: SessionStatus) {
    tokio::time::timeout(Duration::from_secs(2), async {
        while *sink.status.lock().unwrap() != Some(status) {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .expect("child status is persisted");
}

#[tokio::test]
async fn registered_foreground_spawn_still_waits_for_final_text() {
    let workspace = TempDir::new().unwrap();
    let parent = SessionId::new();
    let session = Session::new("coder", "subagent", Some(parent));
    let child_id = session.id;
    let registry = ChildControlRegistry::new();
    let bus = EventBus::default();
    let sink = Arc::new(CapturingSink::default());
    let result = run_foreground_registered(
        &registry,
        parent,
        session.clone(),
        runner(session, Vec::new(), bus.clone(), &workspace),
        "task prompt".into(),
        CancellationToken::new(),
        "call-foreground",
        "coder",
        bus,
        Some(sink.clone()),
    )
    .await
    .unwrap();

    assert_eq!(result.output, "finished answer");
    assert!(!result.is_error);
    assert_eq!(result.call_id, "call-foreground");
    assert_eq!(
        sink.status.lock().unwrap().as_ref(),
        Some(&SessionStatus::Completed)
    );
    assert_eq!(sink.transcript.lock().unwrap().len(), 2);
    assert!(registry.get_authorized(parent, child_id).is_ok());
}

#[tokio::test]
async fn background_monitor_persists_entire_transcript_over_inspection_limit() {
    let workspace = TempDir::new().unwrap();
    let parent = SessionId::new();
    let session = Session::new("coder", "subagent", Some(parent));
    let child_id = session.id;
    let history = (0..125)
        .map(|index| Message::assistant(child_id, format!("historical {index}")))
        .collect::<Vec<_>>();
    let bus = EventBus::default();
    let registry = ChildControlRegistry::new();
    let sink = Arc::new(CapturingSink::default());
    let result: ToolResult = spawn_background_registered(
        &registry,
        session.clone(),
        runner(session, history, bus.clone(), &workspace),
        "background task".into(),
        "call-background",
        "Coder".into(),
        "coder".into(),
        Some("wirellm/main".into()),
        bus,
        Some(sink.clone()),
    )
    .unwrap();

    let payload: serde_json::Value = serde_json::from_str(&result.output).unwrap();
    assert_eq!(payload["status"], "spawned");
    assert_eq!(payload["child_session_id"], child_id.to_string());
    assert_eq!(payload["mode"], "background");
    assert_eq!(result.call_id, "call-background");

    wait_for_status(&sink, SessionStatus::Completed).await;
    let transcript = sink.transcript.lock().unwrap();
    assert_eq!(transcript.len(), 127);
    assert!(
        transcript
            .iter()
            .any(|message| message.content == "historical 0")
    );
    assert!(
        transcript
            .iter()
            .any(|message| message.content == "historical 124")
    );
    assert!(
        transcript
            .iter()
            .any(|message| message.content == "finished answer")
    );
    assert!(registry.get_authorized(parent, child_id).is_ok());
}

#[tokio::test]
async fn completed_monitor_stops_after_persistence_and_keeps_child_inspectable() {
    let workspace = TempDir::new().unwrap();
    let parent = SessionId::new();
    let session = Session::new("coder", "subagent", Some(parent));
    let child_id = session.id;
    let bus = EventBus::default();
    let registry = ChildControlRegistry::new();
    let sink = Arc::new(CapturingSink::default());
    let runner_dropped = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let provider: Arc<dyn LlmProvider> =
        Arc::new(DropObservedProvider(Arc::clone(&runner_dropped)));
    let runner = SessionRunner::new(
        session.clone(),
        provider,
        ToolRegistry::new(),
        bus.clone(),
        ContextAssembler::new(ContextConfig {
            system_prompt: Some("test child".into()),
            instruction_files: Vec::new(),
            workspace_root: workspace.path().to_path_buf(),
            max_context_tokens: usize::MAX,
            model: Some("test-model".into()),
            thinking: None,
            inference_session_id: None,
        }),
        RunnerConfig::default(),
    );
    let handle = register_child(
        &registry,
        parent,
        session.clone(),
        runner,
        "background task".into(),
        None,
    )
    .unwrap();
    let monitor = monitor_child(
        handle.clone(),
        Some(sink.clone()),
        bus,
        parent,
        "coder".into(),
        true,
        true,
    );

    let generation = wait_for_started_run(&handle).await;
    let completed = wait_for_final_run(&handle, generation).await.unwrap();
    assert_eq!(completed.state, crate::ChildRunState::Completed);
    tokio::time::timeout(Duration::from_secs(2), monitor)
        .await
        .expect("completed monitor exits after its final persistence")
        .expect("monitor task does not panic");
    tokio::time::timeout(Duration::from_secs(1), async {
        while !runner_dropped.load(Ordering::SeqCst) {
            tokio::task::yield_now().await;
        }
    })
    .await
    .expect("completed supervisor drops the retained runner");

    assert_eq!(
        sink.status.lock().unwrap().as_ref(),
        Some(&SessionStatus::Completed)
    );
    assert!(sink.result.lock().unwrap().is_some());
    assert!(
        sink.transcript
            .lock()
            .unwrap()
            .iter()
            .any(|message| { message.content == "finished answer" })
    );
    assert!(registry.get_authorized(parent, child_id).is_ok());
    assert!(
        handle
            .latest_messages(10)
            .unwrap()
            .iter()
            .any(|message| message.content == "finished answer")
    );
}

#[tokio::test]
async fn background_completion_report_retries_without_republishing_completion() {
    let workspace = TempDir::new().unwrap();
    let parent = SessionId::new();
    let session = Session::new("coder", "subagent", Some(parent));
    let child_id = session.id;
    let bus = EventBus::default();
    let mut events = bus.subscribe();
    let registry = ChildControlRegistry::new();
    let sink = Arc::new(FailOnceReportSink::default());

    spawn_background_registered(
        &registry,
        session.clone(),
        runner(session, Vec::new(), bus.clone(), &workspace),
        "retry report persistence".into(),
        "call-retry",
        "Coder".into(),
        "coder".into(),
        None,
        bus,
        Some(sink.clone()),
    )
    .unwrap();

    tokio::time::timeout(Duration::from_secs(2), async {
        while sink.delivered.load(Ordering::SeqCst) == 0 {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .expect("completion report is retried and delivered");
    assert!(sink.attempts.load(Ordering::SeqCst) >= 2);
    assert_eq!(sink.delivered.load(Ordering::SeqCst), 1);
    assert!(sink.inner.result.lock().unwrap().is_some());

    tokio::time::sleep(Duration::from_millis(250)).await;
    let mut completion_events = 0;
    while let Ok(event) = events.try_recv() {
        if matches!(event, mahcode_core::SystemEvent::SubagentCompleted { child_session_id, .. }
            if child_session_id == child_id)
        {
            completion_events += 1;
        }
    }
    assert_eq!(
        completion_events, 1,
        "report retries do not duplicate events"
    );
}

#[tokio::test]
async fn background_cancel_then_resume_reports_only_natural_completion_and_reannounces_child() {
    let workspace = TempDir::new().unwrap();
    let parent = SessionId::new();
    let session = Session::new("coder", "subagent", Some(parent));
    let child_id = session.id;
    let bus = EventBus::default();
    let mut events = bus.subscribe();
    let registry = ChildControlRegistry::new();
    let sink = Arc::new(CapturingSink::default());
    let runner = SessionRunner::new(
        session.clone(),
        Arc::new(PendingThenFinalProvider(AtomicUsize::new(0))),
        ToolRegistry::new(),
        bus.clone(),
        ContextAssembler::new(ContextConfig {
            system_prompt: Some("test child".into()),
            instruction_files: Vec::new(),
            workspace_root: workspace.path().to_path_buf(),
            max_context_tokens: usize::MAX,
            model: Some("test-model".into()),
            thinking: None,
            inference_session_id: None,
        }),
        RunnerConfig::default(),
    );
    spawn_background_registered(
        &registry,
        session,
        runner,
        "background task".into(),
        "call-background",
        "Coder".into(),
        "coder".into(),
        None,
        bus,
        Some(sink.clone()),
    )
    .unwrap();
    let initial_event = tokio::time::timeout(Duration::from_secs(1), events.recv())
        .await
        .unwrap()
        .unwrap();
    assert!(matches!(
        initial_event,
        mahcode_core::SystemEvent::SubagentSpawned { child_session_id, call_id: Some(_), .. }
            if child_session_id == child_id
    ));

    let handle = registry.get_authorized(parent, child_id).unwrap();
    tokio::time::timeout(Duration::from_secs(1), async {
        while handle.state() != crate::ChildRunState::Running {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .unwrap();
    assert!(handle.cancel().await.accepted());
    tokio::time::timeout(Duration::from_secs(1), async {
        while handle.state() != crate::ChildRunState::Stopped {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .unwrap();
    tokio::time::sleep(Duration::from_millis(120)).await;
    assert!(sink.result.lock().unwrap().is_none());

    assert!(handle.resume("continue".into()).await.accepted());
    wait_for_status(&sink, SessionStatus::Completed).await;
    tokio::time::timeout(Duration::from_secs(1), async {
        loop {
            if let Ok(mahcode_core::SystemEvent::SubagentSpawned {
                child_session_id,
                call_id: None,
                ..
            }) = events.recv().await
                && child_session_id == child_id
            {
                break;
            }
        }
    })
    .await
    .unwrap();
    assert_eq!(
        sink.result
            .lock()
            .unwrap()
            .as_ref()
            .map(|result| result.success),
        Some(true)
    );
}

async fn spawn_and_wait_for_failure(provider: Arc<dyn LlmProvider>) -> BackgroundSubagentResult {
    let workspace = TempDir::new().unwrap();
    let parent = SessionId::new();
    let session = Session::new("coder", "subagent", Some(parent));
    let bus = EventBus::default();
    let registry = ChildControlRegistry::new();
    let sink = Arc::new(CapturingSink::default());
    let mut tools = ToolRegistry::new();
    tools.register(Arc::new(QuestionTool));
    let runner = SessionRunner::new(
        session.clone(),
        provider,
        tools,
        bus.clone(),
        ContextAssembler::new(ContextConfig {
            system_prompt: Some("test child".into()),
            instruction_files: Vec::new(),
            workspace_root: workspace.path().to_path_buf(),
            max_context_tokens: usize::MAX,
            model: Some("test-model".into()),
            thinking: None,
            inference_session_id: None,
        }),
        RunnerConfig::default(),
    );
    spawn_background_registered(
        &registry,
        session,
        runner,
        "background task".into(),
        "call-background",
        "Coder".into(),
        "coder".into(),
        None,
        bus,
        Some(sink.clone()),
    )
    .unwrap();
    tokio::time::timeout(Duration::from_secs(2), async {
        loop {
            if let Some(result) = sink.result.lock().unwrap().clone() {
                break result;
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .expect("background failure report is stored")
}

#[tokio::test]
async fn background_failure_and_question_outcomes_store_failure_reports() {
    let failed = spawn_and_wait_for_failure(Arc::new(FailingProvider)).await;
    assert!(!failed.success);
    assert!(failed.summary.contains("child provider failed"));

    let question = spawn_and_wait_for_failure(Arc::new(QuestionProvider)).await;
    assert!(!question.success);
    assert!(question.summary.contains("interactive input"));
}

#[tokio::test]
async fn resumed_foreground_generation_publishes_one_completion_event() {
    let workspace = TempDir::new().unwrap();
    let parent = SessionId::new();
    let session = Session::new("coder", "subagent", Some(parent));
    let child_id = session.id;
    let provider = Arc::new(PendingThenFinalProvider(AtomicUsize::new(0)));
    let bus = EventBus::default();
    let mut events = bus.subscribe();
    let registry = ChildControlRegistry::new();
    let foreground_runner = SessionRunner::new(
        session.clone(),
        provider,
        ToolRegistry::new(),
        bus.clone(),
        ContextAssembler::new(ContextConfig {
            system_prompt: Some("test child".into()),
            instruction_files: Vec::new(),
            workspace_root: workspace.path().to_path_buf(),
            max_context_tokens: usize::MAX,
            model: Some("test-model".into()),
            thinking: None,
            inference_session_id: None,
        }),
        RunnerConfig::default(),
    );
    let task_registry = registry.clone();
    let foreground = tokio::spawn(async move {
        run_foreground_registered(
            &task_registry,
            parent,
            session,
            foreground_runner,
            "initial foreground task".into(),
            CancellationToken::new(),
            "call-foreground",
            "coder",
            bus,
            None,
        )
        .await
    });
    let handle = tokio::time::timeout(Duration::from_secs(1), async {
        loop {
            if let Ok(handle) = registry.get_authorized(parent, child_id) {
                if handle.state() == crate::ChildRunState::Running {
                    break handle;
                }
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .unwrap();

    assert!(handle.cancel().await.accepted());
    let stopped_result = tokio::time::timeout(Duration::from_secs(1), foreground)
        .await
        .unwrap()
        .unwrap();
    assert!(stopped_result.is_err());
    let initial_completion = tokio::time::timeout(Duration::from_secs(1), async {
        loop {
            if let Ok(mahcode_core::SystemEvent::SubagentCompleted {
                child_session_id, ..
            }) = events.recv().await
                && child_session_id == child_id
            {
                break;
            }
        }
    })
    .await;
    assert!(initial_completion.is_ok());

    assert!(
        handle
            .resume("continue the same task".into())
            .await
            .accepted()
    );
    let resumed_completions = tokio::time::timeout(Duration::from_secs(1), async {
        let mut count = 0;
        while count == 0 {
            if let Ok(mahcode_core::SystemEvent::SubagentCompleted {
                child_session_id, ..
            }) = events.recv().await
                && child_session_id == child_id
            {
                count += 1;
            }
        }
        tokio::time::sleep(Duration::from_millis(150)).await;
        while let Ok(mahcode_core::SystemEvent::SubagentCompleted {
            child_session_id, ..
        }) = events.try_recv()
        {
            if child_session_id == child_id {
                count += 1;
            }
        }
        count
    })
    .await
    .unwrap();
    assert_eq!(resumed_completions, 1);
}
