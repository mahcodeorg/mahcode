//! Unit tests for [`crate::dispatch::dispatch_turn`].
//!
//! Lives in a sibling file per the project's mandatory test-separation rule:
//! never at the bottom of `dispatch.rs`.

use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use async_trait::async_trait;
use chrono::Utc;
use futures_util::stream::iter;
use mahcode_core::{
    EventBus, Message, Role, Session, SessionId, SessionStatus, SystemEvent, TokenUsage,
};
use mahcode_provider::{
    BoxStreamChunk, CompletionRequest, LlmProvider, ProviderError, StreamChunk, ToolCallDelta,
};
use tempfile::TempDir;
use tokio::sync::broadcast;
use uuid::Uuid;

use super::{dispatch_turn, dispatch_turn_with_messages, load_session_history};
use crate::db::{ProjectRecord, SessionRecord, ToolCallRecord};
use crate::{AppState, Database, TranscriptManager};

#[path = "dispatch_batch_tests.rs"]
mod dispatch_batch_tests;
#[path = "dispatch_compaction_tests.rs"]
mod dispatch_compaction_tests;
#[path = "dispatch_live_persistence_tests.rs"]
mod dispatch_live_persistence_tests;
#[path = "dispatch_subagent_persistence_tests.rs"]
mod dispatch_subagent_persistence_tests;
#[path = "dispatch_tool_policy_tests.rs"]
mod dispatch_tool_policy_tests;

// ---------------------------------------------------------------------------
// Fixtures
// ---------------------------------------------------------------------------

/// Serializes process-wide environment mutation so concurrent tests never
/// race on `env::var`/`env::set_var`/`env::remove_var`.
async fn with_provider_env_removed<F, Fut>(f: F) -> Fut::Output
where
    F: FnOnce() -> Fut + Send,
    Fut: std::future::Future<Output = ()> + Send,
{
    static LOCK: OnceLock<tokio::sync::Mutex<()>> = OnceLock::new();
    let mutex = LOCK.get_or_init(|| tokio::sync::Mutex::new(()));
    let _guard = mutex.lock().await;

    let vars = [
        "ANTHROPIC_API_KEY",
        "OPENAI_API_KEY",
        "GEMINI_API_KEY",
        "WIRELLM_BASE_URL",
    ];
    let saved: Vec<Option<String>> = vars.iter().map(|var| std::env::var(var).ok()).collect();
    for var in &vars {
        unsafe { std::env::remove_var(var) };
    }
    let out = f().await;
    for (var, value) in vars.iter().zip(saved) {
        match value {
            Some(contents) => {
                unsafe { std::env::set_var(var, contents) };
            }
            None => {
                unsafe { std::env::remove_var(var) };
            }
        }
    }
    out
}

/// Build `AppState` backed by an in-memory database and a fresh event bus.
pub(super) fn test_state() -> (AppState, EventBus) {
    let db = Arc::new(Database::open_in_memory().expect("in-memory database opens"));
    let temp_dir = TempDir::new().expect("transcript directory is created");
    let transcript_mgr = Arc::new(TranscriptManager::new(temp_dir.path()));
    let event_bus = EventBus::default();
    let state = AppState {
        db: Arc::clone(&db),
        transcript_mgr: Arc::clone(&transcript_mgr),
        active_cancellations: Arc::default(),
        child_controls: Default::default(),
        todo_tools: Arc::default(),
        active_steers: Arc::default(),
        active_migrations: Default::default(),
        permission_service: Arc::new(crate::PermissionCoordinator::new()),
        provider: None,
        wirellm_url: None,
        wirellm_key: None,
        models: [(
            "wirellm/main".to_string(),
            crate::routes::ConfiguredModel {
                name: Some("Main".to_string()),
                context_window_tokens: None,
                vision: None,
            },
        )]
        .into_iter()
        .collect(),
        discovered_models: Arc::default(),
        default_model: Some("wirellm/main".to_string()),
        max_provider_retries: 10,
        event_bus: event_bus.clone(),
        relay: Default::default(),
        web_provider: Arc::new(crate::web_provider::WebProvider::unavailable_for_tests()),
        antigravity_quota: crate::antigravity_quota::AntigravityQuotaCache::new(),
        opencode_quota: crate::opencode_quota::OpenCodeQuotaCache::new(),
        processes: crate::process_registry::ProcessRegistry::in_memory_for_tests(),
        terminals: std::sync::Arc::new(crate::terminals::TerminalRegistry::in_memory_for_tests()),
    };
    (state, event_bus)
}

/// A fresh project + session in an in-memory database; the project path is a
/// real temp directory so tools can read/write inside it.
struct Fixture {
    _temp_dir: TempDir,
    state: AppState,
    bus: EventBus,
    session_id: SessionId,
}

fn fixture() -> Fixture {
    let _temp_dir = TempDir::new().expect("temp dir creates");
    let db = Arc::new(Database::open_in_memory().expect("database opens"));
    let project = create_project(
        db.as_ref(),
        _temp_dir.path().to_str().expect("path is utf-8"),
    );
    let (session_id, _record) = create_session(db.as_ref(), &project.id);
    let bus = EventBus::default();
    let state = AppState {
        db: Arc::clone(&db),
        transcript_mgr: Arc::new(TranscriptManager::new(_temp_dir.path())),
        active_cancellations: Arc::default(),
        child_controls: Default::default(),
        todo_tools: Arc::default(),
        active_steers: Arc::default(),
        active_migrations: Default::default(),
        permission_service: Arc::new(crate::PermissionCoordinator::new()),
        provider: None,
        wirellm_url: None,
        wirellm_key: None,
        models: [(
            "wirellm/main".to_string(),
            crate::routes::ConfiguredModel {
                name: Some("Main".to_string()),
                context_window_tokens: None,
                vision: None,
            },
        )]
        .into_iter()
        .collect(),
        discovered_models: Arc::default(),
        default_model: Some("wirellm/main".to_string()),
        max_provider_retries: 10,
        event_bus: bus.clone(),
        relay: Default::default(),
        web_provider: Arc::new(crate::web_provider::WebProvider::unavailable_for_tests()),
        antigravity_quota: crate::antigravity_quota::AntigravityQuotaCache::new(),
        opencode_quota: crate::opencode_quota::OpenCodeQuotaCache::new(),
        processes: crate::process_registry::ProcessRegistry::in_memory_for_tests(),
        terminals: std::sync::Arc::new(crate::terminals::TerminalRegistry::in_memory_for_tests()),
    };
    Fixture {
        _temp_dir,
        state,
        bus,
        session_id,
    }
}

fn create_project(db: &Database, path: &str) -> ProjectRecord {
    let project = ProjectRecord {
        id: Uuid::new_v4().to_string(),
        path: path.to_string(),
        name: "test-project".to_string(),
        created_at: Utc::now(),
    };
    db.insert_project(&project).expect("project inserts");
    project
}

fn create_session(db: &Database, project_id: &str) -> (SessionId, SessionRecord) {
    let session = Session::new("test-agent", project_id, None);
    db.insert_session(&session).expect("session inserts");
    let record = db
        .get_session(&session.id)
        .expect("session lookup succeeds")
        .expect("session was inserted");
    (session.id, record)
}

/// Wait for the next event on the bus receiver.
async fn next_event(rx: &mut broadcast::Receiver<SystemEvent>) -> SystemEvent {
    tokio::time::timeout(Duration::from_secs(5), rx.recv())
        .await
        .expect("event arrives within timeout")
        .expect("no lagged events")
}

/// Drain every currently queued event from the bus receiver.
async fn collect_events(rx: &mut broadcast::Receiver<SystemEvent>) -> Vec<SystemEvent> {
    let mut events = Vec::new();
    for _ in 0..128 {
        match tokio::time::timeout(Duration::from_millis(200), rx.recv()).await {
            Ok(Ok(event)) => events.push(event),
            Ok(Err(_)) | Err(_) => break,
        }
    }
    events
}

// ---------------------------------------------------------------------------
// Mock providers
// ---------------------------------------------------------------------------

/// Scripted [`LlmProvider`] that replays queued turns (each a vector of
/// [`StreamChunk`]s) in FIFO order and records every request it receives.
#[derive(Clone)]
struct ScriptedProvider {
    turns: Arc<Mutex<Vec<Vec<StreamChunk>>>>,
    requests: Arc<Mutex<Vec<CompletionRequest>>>,
}

impl ScriptedProvider {
    fn new(turns: Vec<Vec<StreamChunk>>) -> Self {
        Self {
            turns: Arc::new(Mutex::new(turns)),
            requests: Arc::new(Mutex::new(Vec::new())),
        }
    }

    fn requests(&self) -> std::sync::MutexGuard<'_, Vec<CompletionRequest>> {
        self.requests.lock().expect("requests lock not poisoned")
    }
}

#[async_trait]
impl LlmProvider for ScriptedProvider {
    fn provider_name(&self) -> &'static str {
        "scripted"
    }

    async fn stream(&self, req: &CompletionRequest) -> Result<BoxStreamChunk, ProviderError> {
        self.requests.lock().expect("lock").push(req.clone());
        let turn = self.turns.lock().expect("lock").remove(0);
        Ok(Box::pin(iter(turn.into_iter().map(Ok))) as BoxStreamChunk)
    }
}

/// Provider that fails immediately.
struct FailingProvider;

#[async_trait]
impl LlmProvider for FailingProvider {
    fn provider_name(&self) -> &'static str {
        "failing"
    }

    async fn stream(&self, _req: &CompletionRequest) -> Result<BoxStreamChunk, ProviderError> {
        Err(ProviderError::Other("boom".to_string()))
    }
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[tokio::test]
async fn unknown_session_is_lazily_created_with_provisional_title() {
    let (state, bus) = test_state();
    let mut rx = bus.subscribe();
    let missing = SessionId::new();

    dispatch_turn(state.clone(), missing, "hello world".to_string(), None).await;

    // The session was created lazily with a provisional title from the prompt.
    let session = state
        .db
        .get_session(&missing)
        .expect("session loads")
        .expect("session exists");
    assert_eq!(session.title.as_deref(), Some("Hello World"));
    assert_eq!(session.status, SessionStatus::Idle);
    assert!(
        state
            .active_cancellations
            .read()
            .expect("lock not poisoned")
            .get(&missing)
            .is_none()
    );

    // SessionCreated was published for the new session.
    let event = next_event(&mut rx).await;
    assert!(matches!(
        event,
        SystemEvent::SessionCreated { session_id } if session_id == missing
    ));
}

#[tokio::test]
async fn dispatch_rejects_requests_when_no_models_are_configured() {
    let (mut state, bus) = test_state();
    state.models.clear();
    state.default_model = None;
    let mut rx = bus.subscribe();
    let session_id = SessionId::new();

    dispatch_turn(
        state.clone(),
        session_id,
        "first unanswered message".to_string(),
        None,
    )
    .await;

    let events = collect_events(&mut rx).await;
    assert!(events.iter().any(|event| matches!(
        event,
        SystemEvent::ErrorOccurred { message, .. }
            if message.contains("no model configured")
    )));
    let error_index = events.iter().position(|event| matches!(event, SystemEvent::ErrorOccurred { message, .. } if message.contains("no model configured"))).unwrap();
    assert_eq!(error_index, events.len() - 1, "error is the terminal event");
    let session = state
        .db
        .get_session(&session_id)
        .expect("session lookup succeeds")
        .expect("session is created before model validation");
    assert_eq!(session.status, SessionStatus::Faulted);
    let messages = state.db.list_messages(&session_id).expect("messages load");
    assert_eq!(messages.len(), 1);
    assert_eq!(messages[0].role, Role::User);
    assert_eq!(messages[0].content, "first unanswered message");

    // After model configuration is restored, the next turn receives both
    // user messages as separate entries in its completion history.
    let provider = Arc::new(ScriptedProvider::new(vec![vec![
        StreamChunk::Content("response".to_string()),
        StreamChunk::Done(None),
    ]]));
    state.provider = Some(provider.clone());
    state.models.insert(
        "wirellm/main".to_string(),
        crate::routes::ConfiguredModel {
            name: Some("Main".to_string()),
            context_window_tokens: None,
            vision: None,
        },
    );
    state.default_model = Some("wirellm/main".to_string());

    dispatch_turn(
        state.clone(),
        session_id,
        "second message".to_string(),
        None,
    )
    .await;

    let requests = provider.requests();
    let user_messages: Vec<_> = requests[0]
        .messages
        .iter()
        .filter(|message| message.role == Role::User)
        .map(|message| message.content.as_str())
        .collect();
    assert_eq!(
        user_messages,
        vec!["first unanswered message", "second message"]
    );
}

#[tokio::test]
async fn background_titling_renames_lazily_created_session() {
    struct TitlingAwareProvider;

    #[async_trait]
    impl LlmProvider for TitlingAwareProvider {
        fn provider_name(&self) -> &'static str {
            "titling-aware"
        }

        async fn stream(&self, req: &CompletionRequest) -> Result<BoxStreamChunk, ProviderError> {
            let is_titling = req
                .messages
                .iter()
                .any(|m| m.content.starts_with("Generate a concise 3 to 5 word title"));
            let reply = if is_titling { "My Session" } else { "ok. " };
            Ok(Box::pin(iter(vec![
                Ok(StreamChunk::Content(reply.to_string())),
                Ok(StreamChunk::Done(None)),
            ])) as BoxStreamChunk)
        }
    }

    let Fixture { mut state, bus, .. } = fixture();
    let mut rx = bus.subscribe();
    let new_id = SessionId::new();

    state.provider = Some(Arc::new(TitlingAwareProvider));

    dispatch_turn(state.clone(), new_id, "hello world".to_string(), None).await;

    // Wait for the detached background titling task to publish SessionRenamed.
    let mut renamed = None;
    for _ in 0..500 {
        if let Ok(Ok(event)) = tokio::time::timeout(Duration::from_millis(20), rx.recv()).await {
            if matches!(
                event,
                SystemEvent::SessionRenamed { session_id, .. }
                    if session_id == new_id
            ) {
                renamed = Some(event);
                break;
            }
        }
    }
    let SystemEvent::SessionRenamed { session_id, title } =
        renamed.expect("SessionRenamed event from background titling")
    else {
        panic!("expected SessionRenamed event");
    };
    assert_eq!(session_id, new_id);
    assert_eq!(title, "My Session");

    // The title was persisted to the database.
    let session = state
        .db
        .get_session(&new_id)
        .expect("session loads")
        .expect("session exists");
    assert_eq!(session.title.as_deref(), Some("My Session"));
}

#[tokio::test]
async fn echo_mode_runs_full_turn_and_persists_messages() {
    with_provider_env_removed(|| async {
        let Fixture {
            state,
            bus,
            session_id,
            ..
        } = fixture();
        let mut rx = bus.subscribe();

        dispatch_turn(state.clone(), session_id, "help".to_string(), None).await;

        // Session finished idle and released its cancellation token.
        let session = state
            .db
            .get_session(&session_id)
            .expect("session loads")
            .expect("session exists");
        assert_eq!(session.status, SessionStatus::Idle);
        assert!(
            state
                .active_cancellations
                .read()
                .expect("lock not poisoned")
                .get(&session_id)
                .is_none()
        );

        // Lifecycle events: running, then idle.
        let events = collect_events(&mut rx).await;
        let statuses: Vec<SessionStatus> = events
            .iter()
            .filter_map(|event| match event {
                SystemEvent::SessionStatusChanged { status, .. } => Some(*status),
                _ => None,
            })
            .collect();
        assert_eq!(statuses, vec![SessionStatus::Running, SessionStatus::Idle]);

        // Persisted transcript: user message followed by the assistant's
        // helpful configuration explanation.
        let messages = state.db.list_messages(&session_id).expect("messages load");
        let roles: Vec<Role> = messages.iter().map(|message| message.role).collect();
        assert_eq!(roles, vec![Role::User, Role::Assistant]);
        let assistant = messages.last().expect("assistant message");
        assert!(
            assistant.content.contains("ANTHROPIC_API_KEY")
                || assistant.content.contains("WireLLM"),
            "assistant should explain how to configure a provider, got: {}",
            assistant.content,
        );
    })
    .await;
}

#[tokio::test]
async fn tool_call_is_executed_and_persisted() {
    let Fixture {
        mut state,
        bus,
        session_id,
        _temp_dir,
    } = fixture();
    let mut rx = bus.subscribe();

    // A workspace file the `read` tool can actually read.
    std::fs::write(
        _temp_dir.path().join("README.md"),
        "hello from the workspace\n",
    )
    .expect("workspace file writes");

    let provider = Arc::new(ScriptedProvider::new(vec![
        vec![
            StreamChunk::Content("I will read the README file. ".to_string()),
            StreamChunk::ToolCall(ToolCallDelta {
                index: 0,
                id: Some("call_read_1".to_string()),
                name: Some("read".to_string()),
                arguments_delta: r#"{"path": "README.md"}"#.to_string(),
            }),
            StreamChunk::Usage(TokenUsage {
                cost_nanos: 0,
                list_cost_nanos: 0,
                input_tokens: 12,
                output_tokens: 6,
                ..Default::default()
            }),
            StreamChunk::Done(None),
        ],
        vec![
            StreamChunk::Content("The README says: hello from the workspace.".to_string()),
            StreamChunk::Done(None),
        ],
    ]));
    state.provider = Some(provider.clone());

    dispatch_turn(
        state.clone(),
        session_id,
        "read the readme".to_string(),
        None,
    )
    .await;

    let session = state
        .db
        .get_session(&session_id)
        .expect("session loads")
        .expect("session exists");
    assert_eq!(session.status, SessionStatus::Idle);
    assert!(
        state
            .active_cancellations
            .read()
            .expect("lock not poisoned")
            .get(&session_id)
            .is_none()
    );

    let events = collect_events(&mut rx).await;
    let event_types: Vec<String> = events
        .iter()
        .map(|event| match event {
            SystemEvent::ToolStarted { .. } => "tool_started".to_string(),
            SystemEvent::ToolCompleted { .. } => "tool_completed".to_string(),
            SystemEvent::TokenDelta { .. } => "token_delta".to_string(),
            SystemEvent::SessionStatusChanged { .. } => "status_changed".to_string(),
            other => format!("{other:?}"),
        })
        .collect();
    assert!(
        event_types.iter().any(|t| t == "tool_started"),
        "expected a ToolStarted event, got: {events:?}"
    );
    assert!(
        event_types.iter().any(|t| t == "tool_completed"),
        "expected a ToolCompleted event, got: {events:?}"
    );

    // Persisted transcript: user, assistant (with tool call), tool result,
    // final assistant.
    let messages = state.db.list_messages(&session_id).expect("messages load");
    let roles: Vec<Role> = messages.iter().map(|message| message.role).collect();
    assert_eq!(
        roles,
        vec![Role::User, Role::Assistant, Role::Tool, Role::Assistant],
        "roles: {roles:?}"
    );

    // The tool call row is persisted, linked to the assistant message.
    let assistant_id = messages
        .iter()
        .find(|message| message.role == Role::Assistant)
        .expect("assistant message")
        .id;
    let tool_calls = state
        .db
        .list_tool_calls(&session_id)
        .expect("tool calls load");
    assert_eq!(tool_calls.len(), 1);
    assert_eq!(tool_calls[0].tool_name, "read");
    assert_eq!(tool_calls[0].message_id, Some(assistant_id));
    assert!(!tool_calls[0].is_error);

    // One provider request per runner step.
    assert_eq!(provider.requests().len(), 2);
}

#[tokio::test]
async fn provider_error_marks_session_faulted() {
    let Fixture {
        mut state,
        bus,
        session_id,
        ..
    } = fixture();
    let mut rx = bus.subscribe();

    state.provider = Some(Arc::new(FailingProvider));

    dispatch_turn(state.clone(), session_id, "crash me".to_string(), None).await;

    let session = state
        .db
        .get_session(&session_id)
        .expect("session loads")
        .expect("session exists");
    assert_eq!(session.status, SessionStatus::Faulted);
    assert!(
        state
            .active_cancellations
            .read()
            .expect("lock not poisoned")
            .get(&session_id)
            .is_none()
    );

    let events = collect_events(&mut rx).await;
    assert!(
        events.iter().any(|event| matches!(event, SystemEvent::ErrorOccurred { session_id: Some(id), message } if *id == session_id && message.contains("boom"))),
        "expected an ErrorOccurred(boom) event, got: {events:?}"
    );
    assert!(
        matches!(events.last(), Some(SystemEvent::ErrorOccurred { .. })),
        "failure terminal event is last"
    );
}

#[tokio::test]
async fn step_progress_is_published_to_event_bus() {
    with_provider_env_removed(|| async {
        let Fixture {
            mut state,
            bus,
            session_id,
            ..
        } = fixture();
        let mut rx = bus.subscribe();

        let provider = Arc::new(ScriptedProvider::new(vec![vec![
            StreamChunk::Content("done. ".to_string()),
            StreamChunk::Usage(TokenUsage {
                cost_nanos: 0,
                list_cost_nanos: 0,
                input_tokens: 12,
                output_tokens: 6,
                ..Default::default()
            }),
            StreamChunk::Done(None),
        ]]));
        state.provider = Some(provider);

        dispatch_turn(state.clone(), session_id, "say done".to_string(), None).await;

        let events = collect_events(&mut rx).await;
        assert!(
            events.iter().any(|event| matches!(
                event,
                SystemEvent::StepProgress { token_usage, .. }
                    if *token_usage
                        == TokenUsage {
                            cost_nanos: 0,
                            list_cost_nanos: 0,
                            input_tokens: 12,
                            output_tokens: 6,
                            context_tokens: Some(12),
                            ..Default::default()
                        }
            )),
            "expected a StepProgress event carrying token usage, got: {events:?}"
        );
    })
    .await;
}

#[tokio::test]
async fn wirellm_url_resolves_to_openai_provider() {
    with_provider_env_removed(|| async {
        let (state, _bus) = test_state();
        let mut state = state;
        state.wirellm_url = Some("http://127.0.0.1:8765/v1".to_string());

        let provider = super::resolve_provider(&state);
        assert_eq!(provider.provider_name(), "openai");
    })
    .await;
}

#[test]
fn chatgpt_model_prefix_precedes_injected_provider() {
    let (mut state, _bus) = test_state();
    state.provider = Some(Arc::new(ScriptedProvider::new(Vec::new())));
    let provider = super::resolve_provider_for_model(&state, "chatgpt/account-model");
    assert_eq!(provider.provider_name(), "chatgpt");
}

#[tokio::test]
async fn wirellm_prefix_is_stripped_from_client_model() {
    // A client-supplied `wirellm/main` model id must be normalized to `main`
    // before it reaches the provider as `CompletionRequest::model`, while a
    // non-prefixed model id passes through unchanged.
    let Fixture {
        mut state,
        bus,
        session_id,
        ..
    } = fixture();
    let mut rx = bus.subscribe();

    let provider = Arc::new(ScriptedProvider::new(vec![vec![
        StreamChunk::Content("ok".to_string()),
        StreamChunk::Done(None),
    ]]));
    state.provider = Some(provider.clone());

    dispatch_turn(
        state.clone(),
        session_id,
        "say ok".to_string(),
        Some("wirellm/main".to_string()),
    )
    .await;

    let session = state
        .db
        .get_session(&session_id)
        .expect("session loads")
        .expect("session exists");
    assert_eq!(session.status, SessionStatus::Idle);

    // Session finished idle and released its cancellation token.
    assert!(
        state
            .active_cancellations
            .read()
            .expect("lock not poisoned")
            .get(&session_id)
            .is_none()
    );

    // Lifecycle events: running, then idle.
    let events = collect_events(&mut rx).await;
    let statuses: Vec<SessionStatus> = events
        .iter()
        .filter_map(|event| match event {
            SystemEvent::SessionStatusChanged { status, .. } => Some(*status),
            _ => None,
        })
        .collect();
    assert_eq!(statuses, vec![SessionStatus::Running, SessionStatus::Idle]);

    // The provider received exactly one request carrying the normalized model
    // id (`wirellm/main` -> `main`), with the guard dropped before any await.
    let requests = provider.requests();
    assert_eq!(requests.len(), 1);
    assert_eq!(requests[0].model, "main");
    assert!(requests[0].inference_session_id.is_some());
}

#[tokio::test]
async fn subagent_tool_is_registered_in_tool_registry() {
    // The `subagent` tool must be present in the tool registry handed to the
    // runner so the model can request it via `CompletionRequest::tools`.
    let Fixture {
        mut state,
        session_id,
        ..
    } = fixture();

    let provider = Arc::new(ScriptedProvider::new(vec![vec![
        StreamChunk::Content("ok".to_string()),
        StreamChunk::Done(None),
    ]]));
    state.provider = Some(provider.clone());

    dispatch_turn(state.clone(), session_id, "say ok".to_string(), None).await;

    let session = state
        .db
        .get_session(&session_id)
        .expect("session loads")
        .expect("session exists");
    assert_eq!(session.status, SessionStatus::Idle);

    let requests = provider.requests();
    assert_eq!(requests.len(), 1);
    assert!(
        requests[0]
            .tools
            .iter()
            .any(|definition| definition.name == "subagent"),
        "expected `subagent` in registered tool definitions, got: {:?}",
        requests[0]
            .tools
            .iter()
            .map(|definition| definition.name.as_str())
            .collect::<Vec<&str>>()
    );
}

#[tokio::test]
async fn recognized_skill_body_is_injected_into_provider_system_context() {
    let Fixture {
        mut state,
        session_id,
        _temp_dir,
        ..
    } = fixture();
    let skill_dir = _temp_dir.path().join(".mc/skills/review");
    std::fs::create_dir_all(&skill_dir).unwrap();
    std::fs::write(
        skill_dir.join("SKILL.md"),
        "---\nname: review\ndescription: Review code\n---\nUse the test review rubric.",
    )
    .unwrap();
    let provider = Arc::new(ScriptedProvider::new(vec![vec![
        StreamChunk::Content("ok".to_string()),
        StreamChunk::Done(None),
    ]]));
    state.provider = Some(provider.clone());

    dispatch_turn(
        state,
        session_id,
        "Please apply @review to this change.".to_string(),
        None,
    )
    .await;

    let requests = provider.requests();
    assert!(requests[0].tools.iter().any(|tool| tool.name == "skill"));
    let system = requests[0]
        .messages
        .iter()
        .find(|message| message.role == Role::System)
        .expect("system message is present");
    assert!(system.content.contains("Use the test review rubric."));
    let user = requests[0]
        .messages
        .iter()
        .find(|message| message.role == Role::User)
        .expect("original user message is retained");
    assert_eq!(user.content, "Please apply @review to this change.");
}

#[tokio::test]
async fn second_turn_reconstructs_tool_calls_and_results_in_history() {
    let Fixture {
        mut state,
        session_id,
        _temp_dir,
        ..
    } = fixture();

    std::fs::write(_temp_dir.path().join("note.txt"), "important note\n")
        .expect("workspace file writes");

    let provider = Arc::new(ScriptedProvider::new(vec![
        // Turn 1, Step 1: assistant calls `read`
        vec![
            StreamChunk::ToolCall(ToolCallDelta {
                index: 0,
                id: Some("call_note_1".to_string()),
                name: Some("read".to_string()),
                arguments_delta: r#"{"path": "note.txt"}"#.to_string(),
            }),
            StreamChunk::Done(None),
        ],
        // Turn 1, Step 2: assistant replies
        vec![
            StreamChunk::Content("Read note.txt.".to_string()),
            StreamChunk::Done(None),
        ],
        // Turn 2, Step 1: assistant replies to follow-up
        vec![
            StreamChunk::Content("Still remember note.txt.".to_string()),
            StreamChunk::Done(None),
        ],
    ]));
    state.provider = Some(provider.clone());

    dispatch_turn(state.clone(), session_id, "read note".to_string(), None).await;
    dispatch_turn(
        state.clone(),
        session_id,
        "what did you read?".to_string(),
        None,
    )
    .await;

    let requests = provider.requests();
    assert_eq!(requests.len(), 3);
    // In Turn 2 (request index 2), the reconstructed history must include both
    // the assistant message's `tool_calls` and the paired `Role::Tool` message
    // with its `call_id` ("call_note_1").
    let turn2_msgs = &requests[2].messages;
    assert!(
        turn2_msgs.iter().any(|m| m.role == Role::Assistant
            && m.tool_calls
                .iter()
                .any(|tc| tc.id == "call_note_1" && tc.name == "read")),
        "expected reconstructed assistant tool_calls in Turn 2 history, got: {turn2_msgs:?}"
    );
    assert!(
        turn2_msgs.iter().any(|m| m.role == Role::Tool
            && m.tool_results
                .iter()
                .any(|tr| tr.call_id == "call_note_1" && tr.output.contains("important note"))),
        "expected reconstructed tool_results with call_id in Turn 2 history, got: {turn2_msgs:?}"
    );
}

/// Regression: a turn started without a per-message model (MCP / API
/// `send_message`) must use the session's selected model, not fall back to
/// `default_model` and overwrite the session's choice.
#[tokio::test]
async fn turn_without_message_model_uses_session_selected_model() {
    let Fixture { mut state, session_id, .. } = fixture();
    state.models.insert(
        "opencode-go/glm-5.3-flash".to_string(),
        crate::routes::ConfiguredModel { name: None, context_window_tokens: None, vision: None },
    );
    state
        .db
        .update_session_selected_model(&session_id, Some("opencode-go/glm-5.3-flash#high"))
        .expect("selected model saved");
    let provider = Arc::new(ScriptedProvider::new(vec![vec![
        StreamChunk::Content("ok".to_string()),
        StreamChunk::Done(None),
    ]]));
    state.provider = Some(provider.clone());

    dispatch_turn(state.clone(), session_id, "hi".to_string(), None).await;

    assert_eq!(provider.requests()[0].model, "glm-5.3-flash");
    let session = state.db.get_session(&session_id).expect("loads").expect("exists");
    assert_eq!(session.selected_model.as_deref(), Some("opencode-go/glm-5.3-flash#high"));
}

/// `/compact` on an external-engine session must not run mahcode's summariser
/// against the engine's `cli://` endpoint (it failed with an HTTP builder
/// error); Antigravity gets a clear unsupported message instead.
#[tokio::test]
async fn compact_on_antigravity_session_reports_unsupported() {
    let Fixture { state, bus, session_id, .. } = fixture();
    let mut rx = bus.subscribe();
    state
        .db
        .update_session_selected_model(&session_id, Some("antigravity/gemini-4-hydrogen-high"))
        .expect("selected model saved");

    crate::dispatch_compact::dispatch_compact(state.clone(), session_id, None).await;

    let events = collect_events(&mut rx).await;
    assert!(
        events.iter().any(|e| matches!(e, SystemEvent::ErrorOccurred { message, .. } if message.contains("manages its own context"))),
        "expected an unsupported-compaction error, got: {events:?}"
    );
    assert!(!events.iter().any(|e| matches!(e, SystemEvent::ErrorOccurred { message, .. } if message.contains("builder error"))));
}
