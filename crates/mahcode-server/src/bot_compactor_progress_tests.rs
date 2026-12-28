//! Live summary progress published by the server's split-tail compactor.

use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, Mutex, RwLock};

use async_trait::async_trait;
use mahcode_core::{EventBus, Message, Session, SessionId, SystemEvent};
use mahcode_provider::{
    BoxStreamChunk, CompletionRequest, LlmProvider, ProviderError, StreamChunk,
};
use tempfile::TempDir;
use tokio::sync::broadcast::Receiver;

use crate::antigravity_quota::AntigravityQuotaCache;
use crate::bot_compactor::compact_session_locked;
use crate::bot_compactor_summary::summarize_older;
use crate::db_bots::BotCheckpointRecord;
use crate::opencode_quota::OpenCodeQuotaCache;
use crate::permissions::PermissionCoordinator;
use crate::process_registry::ProcessRegistry;
use crate::routes::{AppState, ConfiguredModel};
use crate::terminals::TerminalRegistry;
use crate::web_provider::WebProvider;
use crate::{Database, ProjectRecord, TranscriptManager};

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

fn state_with(provider: Arc<ReasoningProvider>) -> (TempDir, AppState) {
    let dir = TempDir::new().expect("temp dir");
    let db = Arc::new(Database::open(dir.path().join("test.db")).expect("db"));
    let state = AppState {
        db,
        transcript_mgr: Arc::new(TranscriptManager::new(dir.path().join("transcripts"))),
        active_cancellations: Arc::new(RwLock::new(HashMap::new())),
        child_controls: Default::default(),
        todo_tools: Arc::default(),
        active_steers: Arc::default(),
        active_migrations: Arc::default(),
        permission_service: Arc::new(PermissionCoordinator::new()),
        provider: Some(provider),
        wirellm_url: None,
        wirellm_key: None,
        models: BTreeMap::from([(
            "mock/model".into(),
            ConfiguredModel {
                name: None,
                context_window_tokens: None,
                vision: None,
            },
        )]),
        discovered_models: Arc::new(RwLock::new(BTreeMap::new())),
        default_model: Some("mock/model".into()),
        max_provider_retries: 0,
        event_bus: EventBus::default(),
        web_provider: Arc::new(WebProvider::unavailable_for_tests()),
        relay: Default::default(),
        antigravity_quota: AntigravityQuotaCache::new(),
        opencode_quota: OpenCodeQuotaCache::new(),
        processes: ProcessRegistry::in_memory_for_tests(),
        terminals: Arc::new(TerminalRegistry::in_memory_for_tests()),
    };
    (dir, state)
}

fn progress(events: &mut Receiver<SystemEvent>) -> (usize, usize, Vec<(SessionId, String, bool)>) {
    let (mut started, mut completed, mut deltas) = (0, 0, Vec::new());
    while let Ok(event) = events.try_recv() {
        match event {
            SystemEvent::CompactionStarted { .. } => started += 1,
            SystemEvent::CompactionCompleted { .. } => completed += 1,
            SystemEvent::SessionSummaryProgress {
                session_id,
                delta,
                thinking,
                ..
            } => deltas.push((session_id, delta, thinking)),
            _ => {}
        }
    }
    (started, completed, deltas)
}

#[tokio::test]
async fn a_retry_does_not_stream() {
    let provider = ReasoningProvider::new(vec![("first", "tiny"), ("second", "tiny again")]);
    let (_dir, state) = state_with(provider.clone());
    let mut events = state.event_bus.subscribe();
    let session_id = SessionId::new();
    let previous = BotCheckpointRecord {
        id: "cp".into(),
        bot_id: None,
        session_id,
        summary: "- a decision that must survive compaction\n".repeat(200),
        tail_start_message_id: None,
        divider_message_id: None,
        compactor_model: "mock/model".into(),
        context_tokens_before: None,
        pending_external_seed: false,
        created_at: 0,
    };

    summarize_older(
        &state,
        session_id,
        "mock/model",
        "Summarize.",
        Some(&previous),
        &[Message::user(session_id, "older turn")],
    )
    .await
    .expect("summary");

    assert_eq!(*provider.requests.lock().unwrap(), 2);
    let (_, _, deltas) = progress(&mut events);
    assert_eq!(
        deltas,
        vec![
            (session_id, "first".to_string(), true),
            (session_id, "tiny".to_string(), false)
        ]
    );
}

#[tokio::test]
async fn compaction_streams_between_a_single_start_and_completion() {
    let (_dir, state) = state_with(ReasoningProvider::new(vec![("pondering", "checkpoint")]));
    state
        .db
        .insert_project(&ProjectRecord {
            id: "p".into(),
            name: "p".into(),
            path: "/p".into(),
            created_at: chrono::Utc::now(),
        })
        .expect("project");
    let mut session = Session::new("manager", "p", None);
    session.title = Some("compact me".into());
    let id = session.id;
    state.db.insert_session(&session).expect("session");
    for turn in 0..12 {
        state
            .db
            .insert_message(&Message::user(id, format!("question {turn}")))
            .expect("user");
        state
            .db
            .insert_message(&Message::assistant(id, format!("answer {turn}")))
            .expect("assistant");
    }
    let mut events = state.event_bus.subscribe();

    let outcome = compact_session_locked(&state, id, None)
        .await
        .expect("compaction");

    assert!(!outcome.noop);
    let (started, completed, deltas) = progress(&mut events);
    assert_eq!((started, completed), (1, 1));
    assert_eq!(
        deltas,
        vec![
            (id, "pondering".to_string(), true),
            (id, "checkpoint".to_string(), false)
        ]
    );
}

#[test]
fn external_checkpoint_seed_deduplicates_trailing_batched_user_messages() {
    let (_dir, state) = state_with(ReasoningProvider::new(vec![]));
    state
        .db
        .insert_project(&ProjectRecord {
            id: "p".into(),
            name: "p".into(),
            path: "/p".into(),
            created_at: chrono::Utc::now(),
        })
        .expect("project");
    let session = Session::new("manager", "p", None);
    let sid = session.id;
    state.db.insert_session(&session).expect("session");

    let older = Message::user(sid, "keep me");
    let older_id = older.id.to_string();
    let batch_one = Message::user(sid, "first in batch");
    let batch_two = Message::user(sid, "second in batch");
    for msg in [&older, &batch_one, &batch_two] {
        state.db.insert_message(msg).expect("insert msg");
    }
    state
        .db
        .insert_bot_checkpoint(&BotCheckpointRecord {
            id: "cp-batch".into(),
            bot_id: None,
            session_id: sid,
            summary: "- summary".into(),
            tail_start_message_id: Some(older_id),
            divider_message_id: None,
            compactor_model: "mock/model".into(),
            context_tokens_before: None,
            pending_external_seed: true,
            created_at: 1,
        })
        .expect("checkpoint");

    let (_, seed) = crate::bot_compactor::build_external_checkpoint_seed(
        &state,
        sid,
        "first in batch\n\nsecond in batch",
    )
    .expect("seed");
    assert!(seed.contains("keep me"), "earlier user message preserved: {seed}");
    assert!(!seed.contains("first in batch"), "batch message 1 stripped: {seed}");
    assert!(!seed.contains("second in batch"), "batch message 2 stripped: {seed}");

    // Single message containing an internal blank line still deduplicates cleanly.
    let multi_para = Message::user(sid, "para one\n\npara two");
    state.db.insert_message(&multi_para).expect("insert multi_para");
    let (_, seed2) = crate::bot_compactor::build_external_checkpoint_seed(
        &state,
        sid,
        "para one\n\npara two",
    )
    .expect("seed2");
    assert!(seed2.contains("keep me"), "{seed2}");
    assert!(seed2.contains("first in batch"), "{seed2}");
    assert!(!seed2.contains("para one\n\npara two"), "{seed2}");
}
