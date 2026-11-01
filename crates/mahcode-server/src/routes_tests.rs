//! Integration-style tests for the Axum REST router.
//!
//! Exercises [`crate::routes::build_router`] directly via
//! [`tower::ServiceExt::oneshot`] without binding any network port, so the
//! suite is hermetic and fast.

use std::collections::HashMap;
use std::str::FromStr;
use std::sync::{Arc, RwLock};

use axum::Router;
use axum::body::{Body, to_bytes};
use axum::http::{Method, Request, StatusCode, header::CONTENT_TYPE};
use chrono::Utc;
use mahcode_agent::CancellationToken;
use mahcode_core::tool::AsyncTool;
use mahcode_core::{Message, MessageId, Role, SessionId, SessionStatus, ToolContext};
use serde_json::{Value, json};
use tempfile::TempDir;
use tower::ServiceExt;

use super::routes::{CreateProjectRequest, CreateSessionRequest, HealthResponse, ModelInfo};

#[path = "routes_subagent_tests.rs"]
mod subagent_tests;
use super::{
    AppState, Database, OverseerRunRecord, TranscriptEntry, TranscriptManager, build_router,
};
use crate::SessionRecord;

const UNKNOWN_ID: &str = "11111111-1111-1111-1111-111111111111";
const BODY_LIMIT: usize = 16 * 1024 * 1024;
#[test]
fn web_search_metadata_fills_source_type_and_null_consensus_is_omitted() {
    let results = vec![json!({
        "title":"Go docs",
        "url":"https://go.dev/doc/",
        "snippet":"Official documentation",
        "source":null,
        "consensus":null,
    })];
    let metadata = json!({"results":[{
        "url":"https://go.dev/doc/",
        "source_type":"official",
    }]});
    let normalized = crate::routes::normalized_search_results(&results, &metadata);
    assert_eq!(normalized[0]["source_type"], "official");
    assert!(normalized[0].get("consensus").is_none());
}

#[test]
fn web_fetch_omits_null_continuations_and_falls_back_from_null_url() {
    let normalized = crate::routes::normalized_web_fetch_response(
        json!({
            "url":null,
            "title":"Example",
            "markdown":"Page text",
            "content_complete":true,
            "read_status":"complete",
            "next_offset":null,
            "next_cursor":null,
        }),
        "https://example.com/page".into(),
    );
    assert_eq!(normalized["url"], "https://example.com/page");
    assert!(normalized.get("next_offset").is_none());
    assert!(normalized.get("next_cursor").is_none());
}

// ---------------------------------------------------------------------------
// Harness
// ---------------------------------------------------------------------------

/// In-router test fixture: the [`Router`] plus handles the tests need to
/// seed state directly (the database handle, transcript manager, and
/// cancellation map).
struct Harness {
    router: Router,
    db: Arc<Database>,
    transcript_mgr: Arc<TranscriptManager>,
    _temp_dir: TempDir, // keeps the transcript base directory alive
    cancellations: Arc<RwLock<HashMap<SessionId, CancellationToken>>>,
}

async fn harness() -> Harness {
    harness_with_models(Default::default()).await
}

#[tokio::test]
async fn web_api_reports_unavailable_and_validates_bounded_inputs() {
    let harness = harness().await;
    let status = response_json(&harness.router, Method::GET, "/api/web/status", None).await;
    assert_eq!(status["status"], "unavailable");
    assert!(
        status["message"]
            .as_str()
            .unwrap_or_default()
            .contains("disabled in test")
    );

    let bad_query = request_status(
        &harness.router,
        Method::POST,
        "/api/web/search",
        Some(r#"{"query":"   "}"#.to_string()),
    )
    .await;
    assert_eq!(bad_query, StatusCode::BAD_REQUEST);

    let unsafe_url = request_status(
        &harness.router,
        Method::POST,
        "/api/web/fetch",
        Some(r#"{"url":"file:///etc/passwd"}"#.to_string()),
    )
    .await;
    assert_eq!(unsafe_url, StatusCode::BAD_REQUEST);

    let unavailable = request_status(
        &harness.router,
        Method::POST,
        "/api/web/search",
        Some(r#"{"query":"Go best practices","limit":5}"#.to_string()),
    )
    .await;
    assert_eq!(unavailable, StatusCode::SERVICE_UNAVAILABLE);
}

#[test]
fn web_provider_is_disabled_for_non_loopback_listeners() {
    assert!(crate::daemon::web_tools_enabled_for_bind_host("127.0.0.1"));
    assert!(crate::daemon::web_tools_enabled_for_bind_host("::1"));
    assert!(!crate::daemon::web_tools_enabled_for_bind_host("0.0.0.0"));
    assert!(!crate::daemon::web_tools_enabled_for_bind_host(
        "192.168.1.20"
    ));
}

async fn harness_with_models(
    models: std::collections::BTreeMap<String, crate::routes::ConfiguredModel>,
) -> Harness {
    let db = Arc::new(Database::open_in_memory().expect("in-memory database opens"));
    let temp_dir = TempDir::new().expect("transcript base directory is created");
    let transcript_mgr = Arc::new(TranscriptManager::new(temp_dir.path()));
    let cancellations: Arc<RwLock<HashMap<SessionId, CancellationToken>>> = Arc::default();

    let state = AppState {
        db: Arc::clone(&db),
        transcript_mgr: Arc::clone(&transcript_mgr),
        active_cancellations: Arc::clone(&cancellations),
        child_controls: Default::default(),
        todo_tools: Arc::default(),
        active_steers: Arc::default(),
        permission_service: Arc::new(crate::PermissionCoordinator::new()),
        provider: None,
        wirellm_url: None,
        wirellm_key: None,
        models,
        discovered_models: Arc::default(),
        default_model: None,
        max_provider_retries: 10,
        event_bus: Default::default(),
        web_provider: Arc::new(crate::web_provider::WebProvider::unavailable_for_tests()),
    };

    Harness {
        router: build_router(state),
        db,
        transcript_mgr,
        _temp_dir: temp_dir,
        cancellations,
    }
}

#[tokio::test]
async fn session_todo_tool_is_shared_across_turn_registries() {
    let db = Arc::new(Database::open_in_memory().expect("in-memory database opens"));
    let temp_dir = TempDir::new().expect("transcript base directory is created");
    let state = AppState {
        db,
        transcript_mgr: Arc::new(TranscriptManager::new(temp_dir.path())),
        active_cancellations: Arc::default(),
        child_controls: Default::default(),
        todo_tools: Arc::default(),
        active_steers: Arc::default(),
        permission_service: Arc::new(crate::PermissionCoordinator::new()),
        provider: None,
        wirellm_url: None,
        wirellm_key: None,
        models: Default::default(),
        discovered_models: Arc::default(),
        default_model: None,
        max_provider_retries: 10,
        event_bus: Default::default(),
        web_provider: Arc::new(crate::web_provider::WebProvider::unavailable_for_tests()),
    };
    let session_id = SessionId::new();
    let workspace = temp_dir.path().to_path_buf();
    let first_turn_tool = state.todo_tool_for_session(&session_id);
    first_turn_tool
        .execute(
            &ToolContext::new(session_id, MessageId::new(), workspace.clone()),
            "add-task",
            json!({"action":"add", "title":"Keep this task"}),
        )
        .await
        .expect("task is added");

    let next_turn_tool = state.todo_tool_for_session(&session_id);
    let result = next_turn_tool
        .execute(
            &ToolContext::new(session_id, MessageId::new(), workspace),
            "list-tasks",
            json!({"action":"list"}),
        )
        .await
        .expect("task list is returned");
    assert_eq!(result.output, "[ ] 1 Keep this task");
}

/// Issue a request and return only the status code.
async fn request_status(
    router: &Router,
    method: Method,
    path: &str,
    json: Option<String>,
) -> StatusCode {
    let mut builder = Request::builder().method(method).uri(path);
    let body = match json {
        Some(text) => {
            builder = builder.header(CONTENT_TYPE, "application/json");
            Body::from(text)
        }
        None => Body::empty(),
    };
    let response = router
        .clone()
        .oneshot(builder.body(body).expect("valid request"))
        .await
        .expect("router is live");
    response.status()
}

/// Issue a request and return the decoded JSON body.
/// Every endpoint (including error responses) returns JSON.
async fn response_json(router: &Router, method: Method, path: &str, json: Option<String>) -> Value {
    let mut builder = Request::builder().method(method).uri(path);
    let body = match json {
        Some(text) => {
            builder = builder.header(CONTENT_TYPE, "application/json");
            Body::from(text)
        }
        None => Body::empty(),
    };
    let response = router
        .clone()
        .oneshot(builder.body(body).expect("valid request"))
        .await
        .expect("router is live");
    let bytes = to_bytes(response.into_body(), BODY_LIMIT)
        .await
        .expect("response body is readable");
    serde_json::from_slice(&bytes).unwrap_or_else(|_| panic!("response is JSON: {bytes:?}"))
}

/// POST a project and return its id.
async fn seed_project(router: &Router, path: &str, name: &str) -> String {
    let payload = serde_json::to_string(&CreateProjectRequest {
        path: path.to_string(),
        name: name.to_string(),
    })
    .expect("project payload serializes");
    let body = response_json(router, Method::POST, "/api/projects", Some(payload)).await;
    assert_eq!(body.get("path").and_then(Value::as_str), Some(path));
    assert_eq!(body.get("name").and_then(Value::as_str), Some(name));
    body.get("id")
        .and_then(Value::as_str)
        .expect("project creation returns an id")
        .to_string()
}

/// POST a session under `project_id` and return its id.
async fn seed_session(router: &Router, project_id: &str, title: &str) -> String {
    let payload = serde_json::to_string(&CreateSessionRequest {
        project_id: project_id.to_string(),
        agent: "claude".to_string(),
        title: Some(title.to_string()),
        parent_session_id: None,
    })
    .expect("session payload serializes");
    let body = response_json(router, Method::POST, "/api/sessions", Some(payload)).await;
    body.get("id")
        .and_then(Value::as_str)
        .expect("session creation returns an id")
        .to_string()
}

// ---------------------------------------------------------------------------
// Health
// ---------------------------------------------------------------------------

#[tokio::test]
async fn health_endpoint_returns_ok_and_version() {
    let harness = harness().await;
    let body = response_json(&harness.router, Method::GET, "/api/health", None).await;
    assert_eq!(
        body.get("status").and_then(Value::as_str),
        Some("ok"),
        "health reports ok"
    );
    assert_eq!(
        body.get("version").and_then(Value::as_str),
        Some(env!("CARGO_PKG_VERSION")),
        "version matches crate version"
    );
}

// ---------------------------------------------------------------------------
// Projects
// ---------------------------------------------------------------------------

#[tokio::test]
async fn project_registration_and_retrieval() {
    let harness = harness().await;
    let payload = serde_json::to_string(&CreateProjectRequest {
        path: "/tmp/mahcode-demo".to_string(),
        name: "demo".to_string(),
    })
    .expect("payload serializes");

    let body = response_json(
        &harness.router,
        Method::POST,
        "/api/projects",
        Some(payload.clone()),
    )
    .await;
    let id = body
        .get("id")
        .and_then(Value::as_str)
        .expect("project creation returns an id")
        .to_string();
    assert_eq!(
        body.get("path").and_then(Value::as_str),
        Some("/tmp/mahcode-demo")
    );
    assert_eq!(body.get("name").and_then(Value::as_str), Some("demo"));

    // Registering the same path again conflicts.
    let status = request_status(
        &harness.router,
        Method::POST,
        "/api/projects",
        Some(payload),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "duplicate path conflicts");

    // Listing contains the project exactly once.
    let body = response_json(&harness.router, Method::GET, "/api/projects", None).await;
    let list = body.as_array().expect("projects response is an array");
    assert_eq!(list.len(), 1);
    assert_eq!(list[0].get("id").and_then(Value::as_str), Some(&*id));

    // Get by id.
    let body = response_json(
        &harness.router,
        Method::GET,
        &format!("/api/projects/{id}"),
        None,
    )
    .await;
    assert_eq!(body.get("id").and_then(Value::as_str), Some(&*id));

    // Unknown project is 404.
    let status = request_status(
        &harness.router,
        Method::GET,
        &format!("/api/projects/{UNKNOWN_ID}"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

// ---------------------------------------------------------------------------
// Sessions
// ---------------------------------------------------------------------------

#[tokio::test]
async fn session_lifecycle() {
    let harness = harness().await;
    let project_id = seed_project(&harness.router, "/tmp/proj-alpha", "Alpha").await;

    let payload = serde_json::to_string(&CreateSessionRequest {
        project_id: project_id.clone(),
        agent: "claude".to_string(),
        title: Some("first session".to_string()),
        parent_session_id: None,
    })
    .expect("payload serializes");

    let body = response_json(
        &harness.router,
        Method::POST,
        "/api/sessions",
        Some(payload),
    )
    .await;
    let session_id = body
        .get("id")
        .and_then(Value::as_str)
        .expect("session creation returns an id")
        .to_string();
    assert_eq!(body.get("agent").and_then(Value::as_str), Some("claude"));
    assert_eq!(
        body.get("title").and_then(Value::as_str),
        Some("first session")
    );
    assert_eq!(body.get("status").and_then(Value::as_str), Some("idle"));
    assert_eq!(
        body.get("project_id").and_then(Value::as_str),
        Some(&*project_id)
    );

    // Listing contains the session.
    let body = response_json(&harness.router, Method::GET, "/api/sessions", None).await;
    let list = body.as_array().expect("sessions response is an array");
    assert_eq!(list.len(), 1);
    assert_eq!(
        list[0].get("id").and_then(Value::as_str),
        Some(&*session_id)
    );

    // Get by id.
    let body = response_json(
        &harness.router,
        Method::GET,
        &format!("/api/sessions/{session_id}"),
        None,
    )
    .await;
    assert_eq!(body.get("id").and_then(Value::as_str), Some(&*session_id));

    // Patch the title.
    let body = response_json(
        &harness.router,
        Method::PATCH,
        &format!("/api/sessions/{session_id}"),
        Some(r#"{"title":"renamed"}"#.to_string()),
    )
    .await;
    assert_eq!(
        body.get("title").and_then(Value::as_str),
        Some("renamed"),
        "patch updates title"
    );

    // Patching an unknown status is rejected (axum reports 422 for a body
    // that fails JSON deserialization).
    let status = request_status(
        &harness.router,
        Method::PATCH,
        &format!("/api/sessions/{session_id}"),
        Some(r#"{"status":"mystical"}"#.to_string()),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);

    // Delete the session.
    let status = request_status(
        &harness.router,
        Method::DELETE,
        &format!("/api/sessions/{session_id}"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT, "delete returns 204");

    // The session is gone.
    let status = request_status(
        &harness.router,
        Method::GET,
        &format!("/api/sessions/{session_id}"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    // Unknown session is 404.
    let status = request_status(
        &harness.router,
        Method::GET,
        &format!("/api/sessions/{UNKNOWN_ID}"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn session_model_patch_persists_only_explicitly_configured_models() {
    let mut models = std::collections::BTreeMap::new();
    models.insert(
        "openai/gpt-4o".to_string(),
        crate::routes::ConfiguredModel {
            name: Some("GPT-4o".to_string()),
        },
    );
    let harness = harness_with_models(models).await;
    let project_id = seed_project(&harness.router, "/tmp/model-proj", "Model project").await;
    let session = response_json(
        &harness.router,
        Method::POST,
        "/api/sessions",
        Some(json!({ "project_id": project_id, "agent": "Code" }).to_string()),
    )
    .await;
    let session_id = session["id"].as_str().unwrap();
    assert_eq!(session["selected_model"], Value::Null);

    let updated = response_json(
        &harness.router,
        Method::PATCH,
        &format!("/api/sessions/{session_id}"),
        Some(json!({ "selected_model": "openai/gpt-4o" }).to_string()),
    )
    .await;
    assert_eq!(updated["selected_model"], "openai/gpt-4o");

    let invalid_status = request_status(
        &harness.router,
        Method::PATCH,
        &format!("/api/sessions/{session_id}"),
        Some(json!({ "selected_model": "unconfigured/model" }).to_string()),
    )
    .await;
    assert_eq!(invalid_status, StatusCode::BAD_REQUEST);

    let stored = response_json(
        &harness.router,
        Method::GET,
        &format!("/api/sessions/{session_id}"),
        None,
    )
    .await;
    assert_eq!(stored["selected_model"], "openai/gpt-4o");
    let sessions = response_json(&harness.router, Method::GET, "/api/sessions", None).await;
    assert_eq!(sessions[0]["selected_model"], "openai/gpt-4o");
}

#[tokio::test]
async fn session_creation_validates_project_and_parent() {
    let harness = harness().await;

    // Referencing a missing project is 404.
    let payload = serde_json::to_string(&CreateSessionRequest {
        project_id: UNKNOWN_ID.to_string(),
        agent: "claude".to_string(),
        title: None,
        parent_session_id: None,
    })
    .expect("payload serializes");
    let status = request_status(
        &harness.router,
        Method::POST,
        "/api/sessions",
        Some(payload),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    // A malformed parent_session_id is 400.
    let project_id = seed_project(&harness.router, "/tmp/proj", "Proj").await;
    let payload = serde_json::to_string(&CreateSessionRequest {
        project_id,
        agent: "claude".to_string(),
        title: None,
        parent_session_id: Some("not-a-uuid".to_string()),
    })
    .expect("payload serializes");
    let status = request_status(
        &harness.router,
        Method::POST,
        "/api/sessions",
        Some(payload),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn session_list_filters_by_project_id() {
    let harness = harness().await;
    let alpha = seed_project(&harness.router, "/tmp/alpha", "Alpha").await;
    let beta = seed_project(&harness.router, "/tmp/beta", "Beta").await;

    let id_a1 = seed_session(&harness.router, &alpha, "alpha one").await;
    seed_session(&harness.router, &alpha, "alpha two").await;
    let id_b1 = seed_session(&harness.router, &beta, "beta one").await;

    // Only alpha's sessions.
    let body = response_json(
        &harness.router,
        Method::GET,
        &format!("/api/sessions?project_id={alpha}"),
        None,
    )
    .await;
    let list = body.as_array().expect("sessions response is an array");
    assert_eq!(list.len(), 2);
    assert!(
        list.iter()
            .any(|item| item.get("id").and_then(Value::as_str) == Some(&*id_a1))
    );
    assert!(
        !list
            .iter()
            .any(|item| item.get("id").and_then(Value::as_str) == Some(&*id_b1))
    );

    // No filtering returns everything.
    let body = response_json(&harness.router, Method::GET, "/api/sessions", None).await;
    let list = body.as_array().expect("sessions response is an array");
    assert_eq!(list.len(), 3);

    // A missing project yields an empty list.
    let body = response_json(
        &harness.router,
        Method::GET,
        &format!("/api/sessions?project_id={UNKNOWN_ID}"),
        None,
    )
    .await;
    assert!(body.as_array().expect("array").is_empty());
}

// ---------------------------------------------------------------------------
// Messages & transcript
// ---------------------------------------------------------------------------

#[tokio::test]
async fn message_listing_for_session() {
    let harness = harness().await;
    let project_id = seed_project(&harness.router, "/tmp/proj", "Proj").await;
    let session_id = seed_session(&harness.router, &project_id, "messages").await;

    let session_id = SessionId::from_str(&session_id).expect("session id is a uuid");
    let message = Message::user(session_id, "hello, world");
    harness
        .db
        .insert_message(&message)
        .expect("message is inserted");

    let body = response_json(
        &harness.router,
        Method::GET,
        &format!("/api/sessions/{session_id}/messages"),
        None,
    )
    .await;
    let list = body.as_array().expect("messages response is an array");
    assert_eq!(list.len(), 1);
    assert_eq!(list[0].get("role").and_then(Value::as_str), Some("user"));
    assert_eq!(
        list[0].get("content").and_then(Value::as_str),
        Some("hello, world")
    );

    // Messages of an unknown session are 404.
    let status = request_status(
        &harness.router,
        Method::GET,
        &format!("/api/sessions/{UNKNOWN_ID}/messages"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn transcript_endpoint_reads_jsonl_steps() {
    let harness = harness().await;
    let project_id = seed_project(&harness.router, "/tmp/proj", "Proj").await;
    let session_id = seed_session(&harness.router, &project_id, "transcript").await;
    let session_id = SessionId::from_str(&session_id).expect("session id is a uuid");

    // No transcript file yet: empty list.
    let body = response_json(
        &harness.router,
        Method::GET,
        &format!("/api/sessions/{session_id}/transcript"),
        None,
    )
    .await;
    assert!(
        body.as_array().expect("array").is_empty(),
        "empty transcript"
    );

    // Append a step and read it back.
    let entry = TranscriptEntry {
        step_index: 0,
        timestamp: Utc::now(),
        role: Role::User,
        content: "step one".to_string(),
        thinking: None,
        tool_calls: Vec::new(),
        token_usage: None,
        duration_ms: None,
    };
    harness
        .transcript_mgr
        .append_step(&session_id, &entry)
        .expect("step is appended");

    let body = response_json(
        &harness.router,
        Method::GET,
        &format!("/api/sessions/{session_id}/transcript"),
        None,
    )
    .await;
    let list = body.as_array().expect("transcript response is an array");
    assert_eq!(list.len(), 1);
    assert_eq!(
        list[0].get("content").and_then(Value::as_str),
        Some("step one")
    );
    assert_eq!(list[0].get("step_index").and_then(Value::as_u64), Some(0));
}

// ---------------------------------------------------------------------------
// Session control
// ---------------------------------------------------------------------------

#[tokio::test]
async fn cancel_endpoint_triggers_registered_cancellation() {
    let harness = harness().await;
    let project_id = seed_project(&harness.router, "/tmp/proj", "Proj").await;
    let session_id = seed_session(&harness.router, &project_id, "cancellable").await;
    let session_id = SessionId::from_str(&session_id).expect("session id is a uuid");

    let token = CancellationToken::new();
    harness
        .cancellations
        .write()
        .expect("cancellation lock not poisoned")
        .insert(session_id, token.clone());

    let body = response_json(
        &harness.router,
        Method::POST,
        &format!("/api/sessions/{session_id}/cancel"),
        None,
    )
    .await;
    assert_eq!(body.get("cancelled").and_then(Value::as_bool), Some(true));
    assert_eq!(
        body.get("session_id").and_then(Value::as_str),
        Some(session_id.to_string().as_str())
    );
    assert!(token.is_cancelled(), "registered token is cancelled");

    // Cancelling a session with no registered token is 404.
    let status = request_status(
        &harness.router,
        Method::POST,
        &format!("/api/sessions/{UNKNOWN_ID}/cancel"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

// ---------------------------------------------------------------------------
// Overseer runs
// ---------------------------------------------------------------------------

#[tokio::test]
async fn overseer_run_endpoint_returns_persisted_records() {
    let harness = harness().await;
    let project_id = seed_project(&harness.router, "/tmp/proj", "Proj").await;
    let session_id = seed_session(&harness.router, &project_id, "overseer").await;
    let session_id = SessionId::from_str(&session_id).expect("session id is a uuid");

    let run = OverseerRunRecord {
        id: "run-001".to_string(),
        session_id,
        recipe: "watcher".to_string(),
        trigger: "turn_completed".to_string(),
        messages_digested: 12,
        thinking: Some("weighing options".to_string()),
        action_taken: "none".to_string(),
        tool_calls: Vec::new(),
        duration_ms: 42,
        created_at: Utc::now(),
    };
    harness
        .db
        .insert_overseer_run(&run)
        .expect("run is inserted");

    let body = response_json(
        &harness.router,
        Method::GET,
        &format!("/api/sessions/{session_id}/overseer/runs"),
        None,
    )
    .await;
    let list = body.as_array().expect("overseer runs response is an array");
    assert_eq!(list.len(), 1);
    assert_eq!(list[0].get("id").and_then(Value::as_str), Some("run-001"));
    assert_eq!(
        list[0].get("recipe").and_then(Value::as_str),
        Some("watcher")
    );
    assert_eq!(
        list[0].get("trigger").and_then(Value::as_str),
        Some("turn_completed")
    );
    assert_eq!(
        list[0].get("messages_digested").and_then(Value::as_u64),
        Some(12)
    );

    // The `limit` query param caps the result set.
    let body = response_json(
        &harness.router,
        Method::GET,
        &format!("/api/sessions/{session_id}/overseer/runs?limit=0"),
        None,
    )
    .await;
    assert!(
        body.as_array().expect("array").is_empty(),
        "limit 0 is empty"
    );

    // Overseer runs of an unknown session are 404.
    let status = request_status(
        &harness.router,
        Method::GET,
        &format!("/api/sessions/{UNKNOWN_ID}/overseer/runs"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

// ---------------------------------------------------------------------------
// Models & agents
// ---------------------------------------------------------------------------

#[tokio::test]
async fn models_endpoint_returns_configured_providers() {
    let harness = harness().await;
    let body = response_json(&harness.router, Method::GET, "/api/models", None).await;
    let list = body.as_array().expect("models response is an array");
    assert!(list.is_empty(), "no provider configured => empty list");
}
#[test]
fn model_context_window_metadata_serializes_as_camel_case() {
    let model = ModelInfo {
        id: "opencode/example".into(),
        provider: "opencode".into(),
        name: "Example".into(),
        status: "discovered".into(),
        is_active: false,
        context_window_tokens: Some(128_000),
    };
    let value = serde_json::to_value(model).unwrap();
    assert_eq!(value["contextWindowTokens"], 128_000);
}
#[tokio::test]
async fn agents_endpoint_returns_empty_when_no_registry_is_configured() {
    let harness = harness().await;
    let body = response_json(&harness.router, Method::GET, "/api/agents", None).await;
    let list = body.as_array().expect("agents response is an array");
    assert!(list.is_empty(), "no project context was requested");
}
#[tokio::test]
async fn session_skills_endpoint_returns_metadata_from_db_resolved_project() {
    let harness = harness().await;
    let workspace = TempDir::new().unwrap();
    let skill_dir = workspace.path().join(".mc/skills/review");
    std::fs::create_dir_all(&skill_dir).unwrap();
    std::fs::write(
        skill_dir.join("SKILL.md"),
        "---\nname: review\ndescription: Review code\n---\nprivate skill body",
    )
    .unwrap();
    let project_id =
        seed_project(&harness.router, workspace.path().to_str().unwrap(), "test").await;
    let session_id = seed_session(&harness.router, &project_id, "skills").await;
    let body = response_json(
        &harness.router,
        Method::GET,
        &format!("/api/sessions/{session_id}/skills"),
        None,
    )
    .await;
    let skill = body
        .as_array()
        .unwrap()
        .iter()
        .find(|skill| skill["name"] == "review")
        .expect("project-local review skill is discoverable alongside global skills");
    assert_eq!(skill["name"], "review");
    assert_eq!(skill["description"], "Review code");
    assert_eq!(skill["source_dir"], skill_dir.to_str().unwrap());
    assert!(!body.to_string().contains("private skill body"));
}
#[tokio::test]
async fn unknown_endpoints_return_404() {
    let harness = harness().await;
    let status = request_status(&harness.router, Method::GET, "/api/no-such-route", None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}
#[test]
fn unknown_id_is_a_valid_uuid() {
    // Sanity check: UNKNOWN_ID must parse so the 404 tests below exercise
    // "not found" rather than "malformed id".
    assert!(SessionId::from_str(UNKNOWN_ID).is_ok());
}
// ---------------------------------------------------------------------------
// Import/use guards
// ---------------------------------------------------------------------------
#[allow(dead_code)]
fn _record_type_guard() {
    let _: SessionRecord = SessionRecord {
        id: SessionId::new(),
        project_id: String::new(),
        parent_session_id: None,
        agent: String::new(),
        title: None,
        status: SessionStatus::Idle,
        selected_model: None,
        opencode_session_id: None,
        created_at: Utc::now(),
        updated_at: Utc::now(),
        status_changed_at: None,
    };
    let _: HealthResponse = HealthResponse {
        status: String::new(),
        version: String::new(),
    };
}
#[tokio::test]
async fn deleting_a_running_session_returns_conflict_and_preserves_it() {
    let harness = harness().await;
    let project_id = seed_project(&harness.router, "/tmp/running-delete", "Running delete").await;
    let session = response_json(
        &harness.router,
        Method::POST,
        "/api/sessions",
        Some(json!({ "project_id": project_id, "agent": "Code" }).to_string()),
    )
    .await;
    let session_id = session["id"].as_str().unwrap();
    let parsed_id = SessionId::from_str(session_id).expect("created session id is valid");
    harness
        .db
        .update_session_status(&parsed_id, SessionStatus::Running)
        .expect("runtime can mark session running");
    let patch_status = request_status(
        &harness.router,
        Method::PATCH,
        &format!("/api/sessions/{session_id}"),
        Some(json!({ "status": "idle" }).to_string()),
    )
    .await;
    assert_eq!(patch_status, StatusCode::BAD_REQUEST);
    let status = request_status(
        &harness.router,
        Method::DELETE,
        &format!("/api/sessions/{session_id}"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT);
    let stored = response_json(
        &harness.router,
        Method::GET,
        &format!("/api/sessions/{session_id}"),
        None,
    )
    .await;
    assert_eq!(stored["status"], "running");
}
