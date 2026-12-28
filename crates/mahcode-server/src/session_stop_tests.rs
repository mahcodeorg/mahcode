//! Acceptance tests for [`super::stop_session`] and the MCP / HTTP cancel
//! paths that route through it (docs/tasks/mcp-cancel-does-not-stop-session.md).

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use async_trait::async_trait;
use axum::body::Body;
use axum::http::{Method, Request, StatusCode};
use chrono::Utc;
use futures_util::stream;
use mahcode_core::{Role, Session, SessionId, SessionStatus, SystemEvent};
use mahcode_provider::{
    BoxStreamChunk, CompletionRequest, LlmProvider, ProviderError, StreamChunk, ToolCallDelta,
};
use serde_json::Value;
use tempfile::TempDir;
use tower::ServiceExt;

use crate::db::{Database, ProjectRecord, SessionStopSource};
use crate::mcp::JsonRpcRequest;
use crate::{AppState, TranscriptManager};

/// One scripted provider reply, by call index.
#[derive(Clone, Copy)]
enum Step {
    /// Never yields: the turn runs until it is cancelled.
    Hang,
    /// Foreground `spawn_agent` call for the `rust-coder` profile.
    Spawn,
}

struct ScriptedProvider {
    calls: AtomicUsize,
    script: Vec<Step>,
}

impl ScriptedProvider {
    fn new(script: Vec<Step>) -> Arc<Self> {
        Arc::new(Self {
            calls: AtomicUsize::new(0),
            script,
        })
    }

    fn calls(&self) -> usize {
        self.calls.load(Ordering::SeqCst)
    }
}

#[async_trait]
impl LlmProvider for ScriptedProvider {
    fn provider_name(&self) -> &'static str {
        "session-stop-test"
    }

    async fn stream(&self, _: &CompletionRequest) -> Result<BoxStreamChunk, ProviderError> {
        let index = self.calls.fetch_add(1, Ordering::SeqCst);
        let chunks = match self.script.get(index) {
            Some(Step::Hang) => return Ok(Box::pin(stream::pending())),
            Some(Step::Spawn) => vec![StreamChunk::ToolCall(ToolCallDelta {
                index: 0,
                id: Some("spawn-1".into()),
                name: Some("spawn_agent".into()),
                arguments_delta: r#"{"agent":"rust-coder","task":"review this"}"#.into(),
            })],
            None => vec![StreamChunk::Content("done".into())],
        };
        let chunks = chunks.into_iter().chain([StreamChunk::Done(None)]);
        Ok(Box::pin(stream::iter(chunks.map(Ok))))
    }
}

struct Fixture {
    _dir: TempDir,
    state: AppState,
    root: SessionId,
    provider: Arc<ScriptedProvider>,
}

fn fixture(script: Vec<Step>, watchdog: bool) -> Fixture {
    let dir = TempDir::new().unwrap();
    let project_root = dir.path().join("project");
    let agents = project_root.join(".mc/agents");
    std::fs::create_dir_all(&agents).unwrap();
    std::fs::write(
        agents.join("rust-coder.md"),
        "---\nname: rust-coder\ndescription: Reviews code\n---\nReview carefully.",
    )
    .unwrap();
    if watchdog {
        std::fs::write(
            project_root.join(".mc/watchdog.md"),
            "---\nenabled: true\n---\nKeep working until the task is done.\n",
        )
        .unwrap();
    }
    let db = Arc::new(Database::open_in_memory().unwrap());
    db.insert_project(&ProjectRecord {
        id: "stop-project".into(),
        path: project_root.to_string_lossy().into_owned(),
        name: "stop".into(),
        created_at: Utc::now(),
    })
    .unwrap();
    let session = Session::new("test-agent", "stop-project", None);
    let root = session.id;
    db.insert_session(&session).unwrap();
    let provider = ScriptedProvider::new(script);
    let state = AppState {
        db,
        transcript_mgr: Arc::new(TranscriptManager::new(dir.path().join("transcripts"))),
        active_cancellations: Arc::default(),
        child_controls: Default::default(),
        todo_tools: Arc::default(),
        active_steers: Arc::default(),
        active_migrations: Default::default(),
        permission_service: Arc::new(crate::PermissionCoordinator::new()),
        provider: Some(provider.clone()),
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
        default_model: Some("wirellm/main".into()),
        max_provider_retries: 0,
        event_bus: Default::default(),
        relay: Default::default(),
        web_provider: Arc::new(crate::web_provider::WebProvider::unavailable_for_tests()),
        antigravity_quota: crate::antigravity_quota::AntigravityQuotaCache::new(),
        opencode_quota: crate::opencode_quota::OpenCodeQuotaCache::new(),
        processes: crate::process_registry::ProcessRegistry::in_memory_for_tests(),
        terminals: std::sync::Arc::new(crate::terminals::TerminalRegistry::in_memory_for_tests()),
    };
    Fixture {
        _dir: dir,
        state,
        root,
        provider,
    }
}

async fn wait_until(what: &str, mut condition: impl FnMut() -> bool) {
    tokio::time::timeout(Duration::from_secs(5), async {
        while !condition() {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .unwrap_or_else(|_| panic!("timed out waiting for {what}"));
}

fn turn_idle(state: &AppState, id: SessionId) -> bool {
    state.db.turn_lock(id).try_lock().is_ok()
        && state.db.get_session(&id).unwrap().unwrap().status != SessionStatus::Running
}

async fn mcp_tool(state: &AppState, name: &str, arguments: Value) -> Value {
    let response = crate::handle_mcp_request(
        state,
        JsonRpcRequest {
            jsonrpc: "2.0".into(),
            id: Some(Value::from(1)),
            method: "tools/call".into(),
            params: Some(serde_json::json!({ "name": name, "arguments": arguments })),
        },
    )
    .await;
    let result = response.result.expect("tool call succeeds");
    result.get("structuredContent").cloned().unwrap_or(result)
}

async fn mcp_send(state: &AppState, id: SessionId, content: &str) {
    let args = serde_json::json!({ "session_id": id.to_string(), "content": content });
    mcp_tool(state, "send_message", args).await;
}

async fn mcp_cancel(state: &AppState, id: SessionId) -> Value {
    let args = serde_json::json!({ "session_id": id.to_string() });
    mcp_tool(state, "debug_cancel_subagent", args).await
}

fn user_messages(state: &AppState, id: SessionId) -> Vec<String> {
    state
        .db
        .list_messages(&id)
        .unwrap()
        .into_iter()
        .filter(|message| message.role == Role::User)
        .map(|message| message.content)
        .collect()
}

/// Start a hanging root turn and queue three more MCP messages behind it.
async fn running_root_with_queue(fixture: &Fixture) {
    let Fixture { state, root, .. } = fixture;
    mcp_send(state, *root, "first").await;
    wait_until("the first turn to reach the provider", || {
        fixture.provider.calls() == 1
    })
    .await;
    for content in ["queued 1", "queued 2", "queued 3"] {
        let args = serde_json::json!({
            "session_id": root.to_string(),
            "content": content,
            "mode": "queue",
        });
        mcp_tool(state, "send_message", args).await;
    }
    // Let the spawned turns reach the turn lock.
    tokio::time::sleep(Duration::from_millis(50)).await;
}

#[tokio::test]
async fn cancel_discards_queued_turns_and_session_ends_idle() {
    let fixture = fixture(vec![Step::Hang], false);
    let (state, root) = (&fixture.state, fixture.root);
    running_root_with_queue(&fixture).await;

    let result = mcp_cancel(state, root).await;
    assert_eq!(result["cancelled"], Value::Bool(true));
    let sessions = result["sessions"].as_array().expect("sessions list");
    assert_eq!(sessions[0]["session_id"], Value::String(root.to_string()));
    assert_eq!(sessions[0]["was_running"], Value::Bool(true));
    assert_eq!(sessions[0]["discarded_turns"], Value::from(3));

    wait_until("the root to settle", || turn_idle(state, root)).await;
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert!(
        turn_idle(state, root),
        "no queued turn started after the stop"
    );
    assert_eq!(
        fixture.provider.calls(),
        1,
        "queued turns never reach the model"
    );
    assert_eq!(
        user_messages(state, root),
        ["first", "queued 1", "queued 2", "queued 3"],
        "queued messages are kept, unanswered"
    );
    let record = state.db.get_session(&root).unwrap().unwrap();
    assert_eq!(record.status, SessionStatus::Idle);
    assert_eq!(record.last_outcome.as_deref(), Some("cancelled"));
    assert_eq!(
        state.db.stop_latch_source(&root).unwrap(),
        Some(SessionStopSource::ManualUser),
        "the stop latch survives the discarded turns"
    );
}

#[tokio::test]
async fn message_sent_after_cancel_runs() {
    let fixture = fixture(vec![Step::Hang], false);
    let (state, root) = (&fixture.state, fixture.root);
    running_root_with_queue(&fixture).await;
    mcp_cancel(state, root).await;
    wait_until("the root to settle", || turn_idle(state, root)).await;

    mcp_send(state, root, "after stop").await;
    wait_until("the new turn to finish", || {
        fixture.provider.calls() == 2 && turn_idle(state, root)
    })
    .await;
    assert_eq!(
        user_messages(state, root),
        ["first", "queued 1", "queued 2", "queued 3", "after stop"]
    );
    assert!(
        !state.db.has_stop_latch(&root).unwrap(),
        "a new message clears the latch"
    );
    let record = state.db.get_session(&root).unwrap().unwrap();
    assert_eq!(record.last_outcome.as_deref(), Some("completed"));
}

/// Root spawns a foreground child whose provider call hangs.
async fn root_with_running_child(fixture: &Fixture) -> SessionId {
    let Fixture { state, root, .. } = fixture;
    mcp_send(state, *root, "delegate").await;
    wait_until("the child turn to reach the provider", || {
        fixture.provider.calls() == 2
    })
    .await;
    let tree = state.db.list_session_tree(root).unwrap();
    assert_eq!(tree.len(), 2, "the child session is persisted");
    let child = tree[1].id;
    wait_until("the child runner to be active", || {
        state
            .child_controls
            .get_authorized(*root, child)
            .is_ok_and(|handle| crate::routes_session_meta::child_is_active(handle.state()))
    })
    .await;
    child
}

fn child_settled_cancelled(state: &AppState, child: SessionId) -> bool {
    let record = state.db.get_session(&child).unwrap().unwrap();
    record.status == SessionStatus::Idle && record.last_outcome.as_deref() == Some("cancelled")
}

#[tokio::test]
async fn cancel_on_root_cancels_running_child_as_cancelled() {
    let fixture = fixture(vec![Step::Spawn, Step::Hang], false);
    let (state, root) = (&fixture.state, fixture.root);
    let mut events = state.event_bus.subscribe();
    let child = root_with_running_child(&fixture).await;

    let result = mcp_cancel(state, root).await;
    assert_eq!(result["cancelled"], Value::Bool(true));
    wait_until("root and child to settle", || {
        turn_idle(state, root) && child_settled_cancelled(state, child)
    })
    .await;
    let tree = state.db.list_session_tree(&root).unwrap();
    assert!(
        tree.iter()
            .all(|session| session.status != SessionStatus::Running),
        "the root's subagent list shows no running children"
    );
    let child_record = state.db.get_session(&child).unwrap().unwrap();
    assert_ne!(child_record.status, SessionStatus::Faulted);
    let mut child_status_events = Vec::new();
    while let Ok(event) = events.try_recv() {
        if let SystemEvent::SessionStatusChanged { session_id, status } = event
            && session_id == child
        {
            child_status_events.push(status);
        }
    }
    assert!(
        child_status_events.contains(&SessionStatus::Idle),
        "the UI is told the child stopped: {child_status_events:?}"
    );
    assert!(!child_status_events.contains(&SessionStatus::Faulted));
}

#[tokio::test]
async fn cancel_on_child_only_stops_that_subtree() {
    let fixture = fixture(vec![Step::Spawn, Step::Hang], false);
    let (state, root) = (&fixture.state, fixture.root);
    let child = root_with_running_child(&fixture).await;

    let result = mcp_cancel(state, child).await;
    assert_eq!(result["cancelled"], Value::Bool(true));
    let sessions = result["sessions"].as_array().unwrap();
    assert_eq!(sessions.len(), 1, "only the child subtree is stopped");
    assert_eq!(sessions[0]["session_id"], Value::String(child.to_string()));

    // The parent sees the child's cancellation as a tool result and finishes.
    wait_until("the root turn to finish", || {
        turn_idle(state, root) && fixture.provider.calls() == 3
    })
    .await;
    assert!(child_settled_cancelled(state, child));
    assert!(
        !state.db.has_stop_latch(&root).unwrap(),
        "the root is not latched"
    );
    let record = state.db.get_session(&root).unwrap().unwrap();
    assert_eq!(record.last_outcome.as_deref(), Some("completed"));
}

#[tokio::test]
async fn cancel_latches_and_watchdog_does_not_resume() {
    let fixture = fixture(vec![Step::Hang], true);
    let (state, root) = (&fixture.state, fixture.root);
    mcp_send(state, root, "long task").await;
    wait_until("the turn to reach the provider", || {
        fixture.provider.calls() == 1
    })
    .await;

    mcp_cancel(state, root).await;
    assert_eq!(
        state.db.stop_latch_source(&root).unwrap(),
        Some(SessionStopSource::ManualUser)
    );
    wait_until("the root to settle", || turn_idle(state, root)).await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(
        fixture.provider.calls(),
        1,
        "the watchdog never resumes the session"
    );
    assert!(!state.db.watchdog_processing(&root).unwrap());
    assert!(turn_idle(state, root));
}

#[tokio::test]
async fn http_cancel_also_discards_queued_turns() {
    let fixture = fixture(vec![Step::Hang], false);
    let (state, root) = (&fixture.state, fixture.root);
    running_root_with_queue(&fixture).await;

    let response = crate::build_router(state.clone())
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri(format!("/api/sessions/{root}/cancel"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let body = axum::body::to_bytes(response.into_body(), usize::MAX)
        .await
        .unwrap();
    let body: Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(body["cancelled"], Value::Bool(true));
    assert_eq!(body["session_id"], Value::String(root.to_string()));

    wait_until("the root to settle", || turn_idle(state, root)).await;
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert_eq!(fixture.provider.calls(), 1);
    assert_eq!(user_messages(state, root), ["first", "queued 1", "queued 2", "queued 3"]);
}

#[tokio::test]
async fn stop_settles_orphaned_running_rows() {
    let fixture = fixture(Vec::new(), false);
    let (state, root) = (&fixture.state, fixture.root);
    let child = Session::new("rust-coder", "stop-project", Some(root));
    state.db.insert_session(&child).unwrap();
    state
        .db
        .update_session_status(&child.id, SessionStatus::Running)
        .unwrap();

    let outcome = super::stop_session(state, root).await.unwrap();
    assert!(outcome.cancelled(), "a running row counts as running");
    assert!(child_settled_cancelled(state, child.id));
}
