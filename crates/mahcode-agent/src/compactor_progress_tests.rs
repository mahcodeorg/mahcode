//! Live summary progress published while compacting.

use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use mahcode_core::{EventBus, Message, Session, SessionId, SystemEvent};
use mahcode_provider::{
    BoxStreamChunk, CompletionRequest, LlmProvider, ProviderError, StreamChunk,
};
use tokio::sync::broadcast::Receiver;

use super::{CompactorConfig, ContextCompactor};
use crate::context::{ContextAssembler, ContextConfig};
use crate::runner::{CancellationToken, RunnerConfig, SessionRunner};

/// Streams one scripted `(thinking, content)` answer per request.
#[derive(Debug)]
struct ReasoningProvider {
    answers: Mutex<Vec<(&'static str, &'static str)>>,
    requests: Mutex<usize>,
}

impl ReasoningProvider {
    fn new(answers: Vec<(&'static str, &'static str)>) -> Arc<Self> {
        Arc::new(Self {
            answers: Mutex::new(answers),
            requests: Mutex::new(0),
        })
    }
}

#[async_trait]
impl LlmProvider for ReasoningProvider {
    fn provider_name(&self) -> &'static str {
        "mock-reasoning"
    }

    async fn stream(&self, _req: &CompletionRequest) -> Result<BoxStreamChunk, ProviderError> {
        *self.requests.lock().unwrap() += 1;
        let (thinking, content) = self.answers.lock().unwrap().remove(0);
        let chunks = [
            StreamChunk::Thinking(thinking.into()),
            StreamChunk::Thinking(String::new()),
            StreamChunk::Content(content.into()),
            StreamChunk::Content(String::new()),
            StreamChunk::Done(None),
        ];
        Ok(Box::pin(futures_util::stream::iter(chunks.map(Ok))))
    }
}

#[derive(Default)]
struct Seen {
    started: usize,
    completed: usize,
    progress: Vec<(SessionId, String, bool)>,
}

fn drain(events: &mut Receiver<SystemEvent>) -> Seen {
    let mut seen = Seen::default();
    while let Ok(event) = events.try_recv() {
        match event {
            SystemEvent::CompactionStarted { .. } => seen.started += 1,
            SystemEvent::CompactionCompleted { .. } => seen.completed += 1,
            SystemEvent::SessionSummaryProgress {
                session_id,
                delta,
                thinking,
                ..
            } => seen.progress.push((session_id, delta, thinking)),
            _ => {}
        }
    }
    seen
}

fn config() -> CompactorConfig {
    CompactorConfig {
        keep_recent_messages: 0,
        ..CompactorConfig::default()
    }
}

#[tokio::test]
async fn publishes_thinking_and_content_deltas_for_the_session() {
    let bus = EventBus::default();
    let mut events = bus.subscribe();
    let mut session = Session::new("manager", "project", None);
    session.messages = vec![Message::user(session.id, "do the thing")];
    let id = session.id;

    ContextCompactor::new()
        .with_event_bus(bus)
        .compact(
            &mut session,
            ReasoningProvider::new(vec![("pondering", "checkpoint")]),
            &config(),
            CancellationToken::new(),
        )
        .await
        .unwrap();

    let seen = drain(&mut events);
    assert_eq!(
        seen.progress,
        vec![
            (id, "pondering".to_string(), true),
            (id, "checkpoint".to_string(), false)
        ]
    );
    assert_eq!((seen.started, seen.completed), (1, 1));
}

#[tokio::test]
async fn a_retry_does_not_stream() {
    let bus = EventBus::default();
    let mut events = bus.subscribe();
    let mut session = Session::new("manager", "project", None);
    let previous = "- a decision that must survive compaction\n".repeat(200);
    session.messages = vec![Message::system(
        session.id,
        format!("<conversation-checkpoint>\n{previous}</conversation-checkpoint>"),
    )];
    let provider = ReasoningProvider::new(vec![("first", "tiny"), ("second", "tiny again")]);

    ContextCompactor::new()
        .with_progress_bus(bus)
        .compact(
            &mut session,
            provider.clone(),
            &config(),
            CancellationToken::new(),
        )
        .await
        .unwrap();

    assert_eq!(*provider.requests.lock().unwrap(), 2);
    let seen = drain(&mut events);
    let deltas: Vec<&str> = seen.progress.iter().map(|p| p.1.as_str()).collect();
    assert_eq!(deltas, ["first", "tiny"]);
    assert_eq!((seen.started, seen.completed), (0, 0));
}

#[tokio::test]
async fn automatic_compaction_streams_without_duplicate_lifecycle_events() {
    let workspace = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(workspace.path().join(".mc")).unwrap();
    std::fs::write(
        workspace.path().join(".mc/compact.md"),
        "---\ncontext_limit: 500\n---\nKeep the key state.",
    )
    .unwrap();
    let session = Session::new("manager", "project", None);
    let id = session.id;
    let assembler = ContextAssembler::new(ContextConfig {
        system_prompt: Some("core profile instruction".into()),
        instruction_files: vec![],
        workspace_root: workspace.path().to_path_buf(),
        max_context_tokens: usize::MAX,
        model: Some("test-model".into()),
        thinking: None,
        inference_session_id: None,
    })
    .with_messages(vec![Message::user(id, "x".repeat(4_000))]);
    let provider = ReasoningProvider::new(vec![
        ("pondering", "A short checkpoint."),
        ("", "Continued."),
    ]);
    let bus = EventBus::default();
    let mut events = bus.subscribe();
    let mut runner = SessionRunner::new(
        session,
        provider as Arc<dyn LlmProvider>,
        mahcode_core::tool::ToolRegistry::new(),
        bus,
        assembler,
        RunnerConfig::default(),
    )
    .with_checkpoint_persister(Arc::new(|_| Ok(())));

    runner
        .run_turn(None, CancellationToken::new())
        .await
        .unwrap();

    let seen = drain(&mut events);
    assert_eq!((seen.started, seen.completed), (1, 1));
    assert_eq!(
        seen.progress,
        vec![
            (id, "pondering".to_string(), true),
            (id, "A short checkpoint.".to_string(), false)
        ]
    );
}
