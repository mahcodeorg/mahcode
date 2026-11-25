use std::collections::BTreeMap;
use std::sync::Arc;

use axum::body::{Body, to_bytes};
use axum::http::{
    Method, Request, StatusCode,
    header::{AUTHORIZATION, CONTENT_TYPE},
};
use chrono::Utc;
use mahcode_core::{Message, MessageId, Session, SessionStatus};
use serde_json::{Value, json};
use tempfile::TempDir;
use tower::ServiceExt;

use crate::routes::{AppState, ConfiguredModel, build_router_with_api_security};
use crate::{Database, ToolCallRecord, TranscriptManager};

struct Harness {
    router: axum::Router,
    state: AppState,
    _directory: TempDir,
}

fn harness() -> Harness {
    let directory = TempDir::new().unwrap();
    let db = Arc::new(Database::open_in_memory().unwrap());
    let state = AppState {
        db,
        transcript_mgr: Arc::new(TranscriptManager::new(directory.path().join("transcripts"))),
        active_cancellations: Arc::default(),
        child_controls: Default::default(),
        todo_tools: Arc::default(),
        active_steers: Arc::default(),
        active_migrations: Default::default(),
        permission_service: Arc::new(crate::PermissionCoordinator::new()),
        provider: None,
        wirellm_url: None,
        wirellm_key: None,
        models: BTreeMap::from([(
            "openai/test-model".into(),
            ConfiguredModel {
                name: Some("Test model".into()),
                context_window_tokens: None,
                vision: None,
            },
        )]),
        discovered_models: Arc::default(),
        default_model: Some("openai/test-model".into()),
        max_provider_retries: 0,
        event_bus: Default::default(),
        relay: Default::default(),
        web_provider: Arc::new(crate::web_provider::WebProvider::unavailable_for_tests()),
        antigravity_quota: crate::antigravity_quota::AntigravityQuotaCache::new(),
        opencode_quota: crate::opencode_quota::OpenCodeQuotaCache::new(),
        processes: crate::process_registry::ProcessRegistry::in_memory_for_tests(),
        terminals: std::sync::Arc::new(crate::terminals::TerminalRegistry::in_memory_for_tests()),
    };
    Harness {
        router: build_router_with_api_security(
            state.clone(),
            Some("test-bearer-token".into()),
            false,
        ),
        state,
        _directory: directory,
    }
}

async fn request_json(
    router: &axum::Router,
    method: Method,
    uri: &str,
    value: Value,
) -> (StatusCode, Value) {
    let response = router
        .clone()
        .oneshot(
            Request::builder()
                .method(method)
                .uri(uri)
                .header(CONTENT_TYPE, "application/json")
                .header(AUTHORIZATION, "Bearer test-bearer-token")
                .body(Body::from(value.to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    let status = response.status();
    let bytes = to_bytes(response.into_body(), 1024 * 1024).await.unwrap();
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}

async fn get_json(router: &axum::Router, uri: &str) -> (StatusCode, Value) {
    let response = router
        .clone()
        .oneshot(
            Request::builder()
                .uri(uri)
                .header(AUTHORIZATION, "Bearer test-bearer-token")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    let status = response.status();
    let bytes = to_bytes(response.into_body(), 1024 * 1024).await.unwrap();
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}

#[tokio::test]
async fn create_session_is_idle_and_scoped_to_the_requested_directory() {
    let harness = harness();
    let (status, report) = request_json(
        &harness.router,
        Method::POST,
        "/api/v1/sessions",
        json!({"directory": harness._directory.path(), "model": "openai/test-model"}),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    assert_eq!(report["status"], "idle");
    assert_eq!(report["processing"], false);
    assert_eq!(report["agents"]["total"], 1);
    assert_eq!(report["session"]["selected_model"], "openai/test-model");
    let project = harness
        .state
        .db
        .get_project_by_id(report["session"]["project_id"].as_str().unwrap())
        .unwrap()
        .unwrap();
    assert_eq!(
        project.path,
        harness
            ._directory
            .path()
            .canonicalize()
            .unwrap()
            .to_string_lossy()
    );
}

#[tokio::test]
async fn wait_counts_watchdog_evaluation_as_processing() {
    let harness = harness();
    let (status, created) = request_json(
        &harness.router,
        Method::POST,
        "/api/v1/sessions",
        json!({"directory": harness._directory.path()}),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let id = created["session"]["id"].as_str().unwrap();
    let session_id = id.parse::<mahcode_core::SessionId>().unwrap();
    assert!(harness.state.db.begin_watchdog_processing(&session_id).unwrap());

    let (status, report) = get_json(
        &harness.router,
        &format!("/api/v1/sessions/{id}/wait?timeout_ms=20"),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(report["timed_out"], true);
    assert_eq!(report["processing"], true);
    assert_eq!(report["status"], "running");

    harness.state.db.finish_watchdog_processing(&session_id).unwrap();
    let (_, finished) = get_json(
        &harness.router,
        &format!("/api/v1/sessions/{id}/wait?timeout_ms=20"),
    )
    .await;
    assert_eq!(finished["processing"], false);
    assert_eq!(finished["status"], "idle");
}

#[tokio::test]
async fn manual_interrupt_latch_blocks_late_background_child_reaction() {
    let harness = harness();
    let (status, created) = request_json(
        &harness.router,
        Method::POST,
        "/api/v1/sessions",
        json!({"directory": harness._directory.path()}),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let parent_id = created["session"]["id"].as_str().unwrap().parse::<mahcode_core::SessionId>().unwrap();
    let parent = harness.state.db.get_session(&parent_id).unwrap().unwrap();
    let child = Session::new("Worker", parent.project_id.clone(), Some(parent_id));
    let child_id = child.id;
    harness.state.db.insert_session(&child).unwrap();
    harness.state.db.store_pending_subagent_result(&crate::db::PendingSubagentResult {
        parent_session_id: parent_id,
        child_session_id: child_id,
        agent: "Worker".into(),
        success: true,
        summary: "late child report".into(),
    }).unwrap();
    harness.state.db.set_stop_latch(&parent_id, crate::db::SessionStopSource::ManualUser).unwrap();

    crate::background_reaction::dispatch_background_reaction(harness.state.clone(), parent_id).await;

    assert_eq!(harness.state.db.get_session(&parent_id).unwrap().unwrap().status, SessionStatus::Idle);
    assert!(harness.state.db.parents_needing_reaction().unwrap().contains(&parent_id));
}

#[tokio::test]
async fn send_message_acknowledges_runner_start_and_waits_for_full_completion() {
    let harness = harness();
    let (status, created) = request_json(
        &harness.router,
        Method::POST,
        "/api/v1/sessions",
        json!({"directory": harness._directory.path()}),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let id = created["session"]["id"].as_str().unwrap();
    let (status, accepted) = request_json(
        &harness.router,
        Method::POST,
        &format!("/api/v1/sessions/{id}/messages"),
        json!({"content": "Say hello"}),
    )
    .await;
    assert_eq!(status, StatusCode::ACCEPTED);
    assert_eq!(accepted["session_id"], id);
    assert!(accepted["message_id"].as_str().is_some());
    assert!(matches!(
        accepted["status"].as_str(),
        Some("running" | "completed")
    ));

    let (status, report) = get_json(
        &harness.router,
        &format!("/api/v1/sessions/{id}/wait?timeout_ms=5000"),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(report["timed_out"], false);
    assert_eq!(report["status"], "completed");
    assert_eq!(report["processing"], false);
    assert!(
        report["result"]
            .as_str()
            .is_some_and(|result| !result.is_empty())
    );

    let (status, next_accepted) = request_json(
        &harness.router,
        Method::POST,
        &format!("/api/v1/sessions/{id}/messages"),
        json!({"content": "Continue in the same session"}),
    )
    .await;
    assert_eq!(status, StatusCode::ACCEPTED);
    assert_eq!(next_accepted["session_id"], id);
    let (status, next_report) = get_json(
        &harness.router,
        &format!("/api/v1/sessions/{id}/wait?timeout_ms=5000"),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(next_report["status"], "completed");
}

#[tokio::test]
async fn send_message_reopens_a_previously_faulted_session() {
    let harness = harness();
    let (status, created) = request_json(
        &harness.router,
        Method::POST,
        "/api/v1/sessions",
        json!({"directory": harness._directory.path()}),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let id = created["session"]["id"].as_str().unwrap();
    let session_id = id.parse::<mahcode_core::SessionId>().unwrap();
    harness
        .state
        .db
        .update_session_status(&session_id, SessionStatus::Faulted)
        .unwrap();

    let (status, accepted) = request_json(
        &harness.router,
        Method::POST,
        &format!("/api/v1/sessions/{id}/messages"),
        json!({"content": "Retry the work after the earlier fault"}),
    )
    .await;
    assert_eq!(status, StatusCode::ACCEPTED);
    assert_eq!(accepted["session_id"], id);
    assert!(accepted["message_id"].as_str().is_some());
    assert!(matches!(
        accepted["status"].as_str(),
        Some("running" | "completed")
    ));

    let (status, report) = get_json(
        &harness.router,
        &format!("/api/v1/sessions/{id}/wait?timeout_ms=5000"),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(report["timed_out"], false);
    assert_eq!(report["status"], "completed");
}

#[tokio::test]
async fn stable_message_id_reconciles_retries_without_dispatching_twice() {
    let harness = harness();
    let (status, created) = request_json(
        &harness.router,
        Method::POST,
        "/api/v1/sessions",
        json!({"directory": harness._directory.path()}),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let id = created["session"]["id"].as_str().unwrap();
    let message_id = MessageId::new();
    let body = json!({
        "content": "echo exactly once",
        "message_id": message_id
    });
    let (status, first) = request_json(
        &harness.router,
        Method::POST,
        &format!("/api/v1/sessions/{id}/messages"),
        body.clone(),
    )
    .await;
    assert_eq!(status, StatusCode::ACCEPTED);
    assert_eq!(first["message_id"], message_id.to_string());
    let (status, _) = get_json(
        &harness.router,
        &format!("/api/v1/sessions/{id}/wait?timeout_ms=5000"),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let count_before = harness
        .state
        .db
        .list_messages(&id.parse().unwrap())
        .unwrap()
        .iter()
        .filter(|message| message.id == message_id)
        .count();
    assert_eq!(count_before, 1);

    let (status, retry) = request_json(
        &harness.router,
        Method::POST,
        &format!("/api/v1/sessions/{id}/messages"),
        body,
    )
    .await;
    assert_eq!(status, StatusCode::ACCEPTED);
    assert_eq!(retry["message_id"], message_id.to_string());
    assert_eq!(retry["status"], "completed");
    let count_after = harness
        .state
        .db
        .list_messages(&id.parse().unwrap())
        .unwrap()
        .iter()
        .filter(|message| message.id == message_id)
        .count();
    assert_eq!(count_after, 1);

    let (status, _) = request_json(
        &harness.router,
        Method::POST,
        &format!("/api/v1/sessions/{id}/messages"),
        json!({"content": "different content", "message_id": message_id}),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT);
}

#[tokio::test]
async fn status_counts_running_descendants_when_main_session_is_idle() {
    let harness = harness();
    let project = crate::ProjectRecord {
        id: "project-status".into(),
        path: harness._directory.path().to_string_lossy().into_owned(),
        name: "status".into(),
        created_at: Utc::now(),
    };
    harness.state.db.insert_project(&project).unwrap();
    let parent = Session::new("Code", &project.id, None);
    let mut child = Session::new("reviewer", &project.id, Some(parent.id));
    child.status = SessionStatus::Running;
    harness.state.db.insert_session(&parent).unwrap();
    harness.state.db.insert_session(&child).unwrap();
    harness
        .state
        .db
        .update_session_status(&parent.id, SessionStatus::Idle)
        .unwrap();

    let (status, report) = get_json(
        &harness.router,
        &format!("/api/v1/sessions/{}/wait?timeout_ms=0", parent.id),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(report["status"], "running");
    assert_eq!(report["processing"], true);
    assert_eq!(report["agents"]["total"], 2);
    assert_eq!(report["agents"]["active"], 1);
    assert_eq!(report["agents"]["active_subagents"], 1);
    assert_eq!(report["timed_out"], true);
}

#[tokio::test]
async fn wait_stays_running_until_a_pending_child_reaction_is_acknowledged() {
    let harness = harness();
    let project = crate::ProjectRecord {
        id: "project-reaction-wait".into(),
        path: harness._directory.path().to_string_lossy().into_owned(),
        name: "reaction wait".into(),
        created_at: Utc::now(),
    };
    harness.state.db.insert_project(&project).unwrap();
    let parent = Session::new("Code", &project.id, None);
    harness.state.db.insert_session(&parent).unwrap();
    harness
        .state
        .db
        .update_session_status(&parent.id, SessionStatus::Idle)
        .unwrap();
    harness
        .state
        .db
        .insert_message(&Message::user(parent.id, "run child work"))
        .unwrap();
    harness
        .state
        .db
        .insert_message(&Message::assistant(parent.id, "Child work is underway"))
        .unwrap();
    let child = Session::new("reviewer", &project.id, Some(parent.id));
    harness
        .state
        .db
        .store_pending_subagent_result(&crate::db::PendingSubagentResult {
            parent_session_id: parent.id,
            child_session_id: child.id,
            agent: "reviewer".into(),
            success: true,
            summary: "review finished".into(),
        })
        .unwrap();
    harness
        .state
        .db
        .deliver_pending_subagent_results(&parent.id)
        .unwrap();

    let (status, waiting) = get_json(
        &harness.router,
        &format!("/api/v1/sessions/{}/wait?timeout_ms=0", parent.id),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(waiting["timed_out"], true);
    assert_eq!(waiting["status"], "running");
    assert_eq!(waiting["processing"], true);

    let reports = harness.state.db.reaction_snapshot(&parent.id).unwrap();
    assert_eq!(reports.len(), 1);
    harness
        .state
        .db
        .acknowledge_reactions(
            &parent.id,
            &reports
                .into_iter()
                .map(|(report, _)| report)
                .collect::<Vec<_>>(),
        )
        .unwrap();
    let (status, completed) = get_json(
        &harness.router,
        &format!("/api/v1/sessions/{}/wait?timeout_ms=0", parent.id),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(completed["timed_out"], false);
    assert_eq!(completed["status"], "completed");
}

#[tokio::test]
async fn pending_question_is_reported_and_must_be_answered_explicitly() {
    let harness = harness();
    let project = crate::ProjectRecord {
        id: "project-question-api".into(),
        path: harness._directory.path().to_string_lossy().into_owned(),
        name: "question api".into(),
        created_at: Utc::now(),
    };
    harness.state.db.insert_project(&project).unwrap();
    let session = Session::new("Code", &project.id, None);
    harness.state.db.insert_session(&session).unwrap();
    let user_message = Message::user(session.id, "Choose an option");
    harness.state.db.insert_message(&user_message).unwrap();
    let assistant_message = Message::assistant(session.id, "I need a choice.");
    harness.state.db.insert_message(&assistant_message).unwrap();
    harness
        .state
        .db
        .insert_tool_call(&ToolCallRecord {
            id: format!("{}:choose", assistant_message.id),
            session_id: session.id,
            message_id: Some(assistant_message.id),
            tool_name: "question".into(),
            arguments: json!({
                "question": "Which option?",
                "options": ["Alpha", {"label": "Beta", "recommended": true}],
                "is_multi_select": false
            }),
            result: None,
            is_error: false,
            duration_ms: None,
            created_at: Utc::now(),
        })
        .unwrap();
    let child = Session::new("reviewer", &project.id, Some(session.id));
    harness
        .state
        .db
        .store_pending_subagent_result(&crate::db::PendingSubagentResult {
            parent_session_id: session.id,
            child_session_id: child.id,
            agent: "reviewer".into(),
            success: true,
            summary: "waiting for parent reaction".into(),
        })
        .unwrap();
    harness
        .state
        .db
        .finish_session_run(&session.id, SessionStatus::Idle, "input_required")
        .unwrap();

    let (status, report) =
        get_json(&harness.router, &format!("/api/v1/sessions/{}", session.id)).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(report["status"], "input_required");
    assert_eq!(report["question"]["question"], "Which option?");
    assert_eq!(report["question"]["options"][1]["recommended"], true);
    let (status, waiting) = get_json(
        &harness.router,
        &format!("/api/v1/sessions/{}/wait?timeout_ms=0", session.id),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(waiting["timed_out"], false);
    assert_eq!(waiting["status"], "input_required");

    let (status, _) = request_json(
        &harness.router,
        Method::POST,
        &format!("/api/v1/sessions/{}/messages", session.id),
        json!({"content": "Beta"}),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(
        harness
            .state
            .db
            .list_messages(&session.id)
            .unwrap()
            .iter()
            .filter(|message| message.role == mahcode_core::Role::User)
            .count(),
        1,
        "a generic message cannot be persisted as an answer to a pending question"
    );

    let (status, accepted) = request_json(
        &harness.router,
        Method::POST,
        &format!("/api/v1/sessions/{}/answer", session.id),
        json!({
            "message_id": assistant_message.id,
            "call_id": "choose",
            "answer": "Beta"
        }),
    )
    .await;
    assert_eq!(status, StatusCode::ACCEPTED);
    assert_eq!(accepted["status"], "running");
    let (status, completed) = get_json(
        &harness.router,
        &format!("/api/v1/sessions/{}/wait?timeout_ms=5000", session.id),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(completed["status"], "completed");
    assert_eq!(completed["question"], Value::Null);
}

#[tokio::test]
async fn cancellation_is_not_reported_as_successful_completion() {
    let harness = harness();
    let project = crate::ProjectRecord {
        id: "project-cancel-api".into(),
        path: harness._directory.path().to_string_lossy().into_owned(),
        name: "cancel api".into(),
        created_at: Utc::now(),
    };
    harness.state.db.insert_project(&project).unwrap();
    let session = Session::new("Code", &project.id, None);
    harness.state.db.insert_session(&session).unwrap();
    harness
        .state
        .db
        .insert_message(&Message::user(session.id, "work that will be cancelled"))
        .unwrap();
    harness
        .state
        .db
        .finish_session_run(&session.id, SessionStatus::Idle, "cancelled")
        .unwrap();
    let (status, report) = get_json(
        &harness.router,
        &format!("/api/v1/sessions/{}/wait?timeout_ms=0", session.id),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(report["status"], "cancelled");
    assert_eq!(report["timed_out"], false);
}

#[test]
fn latest_model_uses_explicit_root_selection_not_child_or_status_timestamps() {
    let mut harness = harness();
    harness.state.models.insert(
        "anthropic/child-model".into(),
        ConfiguredModel {
            name: Some("Child model".into()),
            context_window_tokens: None,
            vision: None,
        },
    );
    let project = crate::ProjectRecord {
        id: "project-model-selection".into(),
        path: harness._directory.path().to_string_lossy().into_owned(),
        name: "model selection".into(),
        created_at: Utc::now(),
    };
    harness.state.db.insert_project(&project).unwrap();
    let root = Session::new("Code", &project.id, None);
    harness.state.db.insert_session(&root).unwrap();
    harness
        .state
        .db
        .update_session_selected_model(&root.id, Some("openai/test-model"))
        .unwrap();
    harness
        .state
        .db
        .update_session_status(&root.id, SessionStatus::Idle)
        .unwrap();
    let child = Session::new("reviewer", &project.id, Some(root.id));
    harness.state.db.insert_session(&child).unwrap();
    harness
        .state
        .db
        .update_session_inherited_model(&child.id, "anthropic/child-model")
        .unwrap();

    assert_eq!(
        super::helpers::resolve_requested_model(&harness.state, None).unwrap(),
        "openai/test-model"
    );
}

#[tokio::test]
async fn session_search_respects_bounded_limit_and_offset() {
    let harness = harness();
    for _ in 0..3 {
        let (status, _) = request_json(
            &harness.router,
            Method::POST,
            "/api/v1/sessions",
            json!({"directory": harness._directory.path()}),
        )
        .await;
        assert_eq!(status, StatusCode::CREATED);
    }
    let (status, reports) = get_json(&harness.router, "/api/v1/sessions?limit=1&offset=1").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(reports.as_array().unwrap().len(), 1);
    let (status, oversized_page) =
        get_json(&harness.router, "/api/v1/sessions?limit=1000&offset=0").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(oversized_page.as_array().unwrap().len(), 3);
}

#[tokio::test]
async fn historical_child_failure_is_reported_without_poisoning_a_successful_root_run() {
    let harness = harness();
    let project = crate::ProjectRecord {
        id: "project-historical-child-failure".into(),
        path: harness._directory.path().to_string_lossy().into_owned(),
        name: "historical child failure".into(),
        created_at: Utc::now(),
    };
    harness.state.db.insert_project(&project).unwrap();
    let parent = Session::new("Code", &project.id, None);
    harness.state.db.insert_session(&parent).unwrap();
    harness
        .state
        .db
        .finish_session_run(&parent.id, SessionStatus::Idle, "completed")
        .unwrap();
    let child = Session::new("reviewer", &project.id, Some(parent.id));
    harness
        .state
        .db
        .store_pending_subagent_result(&crate::db::PendingSubagentResult {
            parent_session_id: parent.id,
            child_session_id: child.id,
            agent: "reviewer".into(),
            success: false,
            summary: "review failed".into(),
        })
        .unwrap();
    harness
        .state
        .db
        .deliver_pending_subagent_results(&parent.id)
        .unwrap();
    let reports = harness.state.db.reaction_snapshot(&parent.id).unwrap();
    harness
        .state
        .db
        .acknowledge_reactions(
            &parent.id,
            &reports
                .into_iter()
                .map(|(report, _)| report)
                .collect::<Vec<_>>(),
        )
        .unwrap();

    let (status, report) =
        get_json(&harness.router, &format!("/api/v1/sessions/{}", parent.id)).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(report["status"], "completed");
    assert_eq!(report["agents"]["details"][1]["status"], "failed");
}

#[tokio::test]
async fn pending_reaction_does_not_keep_a_non_resumable_faulted_parent_running() {
    let harness = harness();
    let project = crate::ProjectRecord {
        id: "project-faulted-pending-reaction".into(),
        path: harness._directory.path().to_string_lossy().into_owned(),
        name: "faulted pending reaction".into(),
        created_at: Utc::now(),
    };
    harness.state.db.insert_project(&project).unwrap();
    let parent = Session::new("Code", &project.id, None);
    harness.state.db.insert_session(&parent).unwrap();
    harness
        .state
        .db
        .finish_session_run(&parent.id, SessionStatus::Faulted, "failed")
        .unwrap();
    let child = Session::new("reviewer", &project.id, Some(parent.id));
    harness
        .state
        .db
        .store_pending_subagent_result(&crate::db::PendingSubagentResult {
            parent_session_id: parent.id,
            child_session_id: child.id,
            agent: "reviewer".into(),
            success: true,
            summary: "reaction cannot resume the failed parent".into(),
        })
        .unwrap();

    let (status, report) = get_json(
        &harness.router,
        &format!("/api/v1/sessions/{}/wait?timeout_ms=0", parent.id),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(report["timed_out"], false);
    assert_eq!(report["processing"], false);
    assert_eq!(report["status"], "failed");
}

#[tokio::test]
async fn delete_removes_parent_descendant_messages_and_transcript_files() {
    let harness = harness();
    let project = crate::ProjectRecord {
        id: "project-delete".into(),
        path: harness._directory.path().to_string_lossy().into_owned(),
        name: "delete".into(),
        created_at: Utc::now(),
    };
    harness.state.db.insert_project(&project).unwrap();
    let mut parent = Session::new("Code", &project.id, None);
    parent.status = SessionStatus::Idle;
    let mut child = Session::new("reviewer", &project.id, Some(parent.id));
    child.status = SessionStatus::Completed;
    harness.state.db.insert_session(&parent).unwrap();
    harness.state.db.insert_session(&child).unwrap();
    let message = Message::user(parent.id, "old work");
    harness.state.db.insert_message(&message).unwrap();
    harness
        .state
        .transcript_mgr
        .append_step(
            &parent.id,
            &crate::TranscriptEntry {
                step_index: 0,
                timestamp: Utc::now(),
                role: mahcode_core::Role::User,
                content: "old work".into(),
                thinking: None,
                tool_calls: Vec::new(),
                token_usage: None,
                duration_ms: None,
            },
        )
        .unwrap();
    assert!(
        harness
            .state
            .transcript_mgr
            .session_path(&parent.id)
            .exists()
    );

    let (status, body) = request_json(
        &harness.router,
        Method::DELETE,
        &format!("/api/v1/sessions/{}", parent.id),
        json!({}),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["deleted_sessions"], 2);
    assert!(harness.state.db.get_session(&parent.id).unwrap().is_none());
    assert!(harness.state.db.get_session(&child.id).unwrap().is_none());
    assert!(
        !harness
            .state
            .transcript_mgr
            .session_path(&parent.id)
            .exists()
    );
}

#[path = "routes_session_api_watchdog_tests.rs"]
mod watchdog_tests;

#[tokio::test]
async fn child_sessions_are_view_only_and_deletion_waits_for_every_tree_lock() {
    let harness = harness();
    let project = crate::ProjectRecord {
        id: "project-child-view-only".into(),
        path: harness._directory.path().to_string_lossy().into_owned(),
        name: "child view only".into(),
        created_at: Utc::now(),
    };
    harness.state.db.insert_project(&project).unwrap();
    let parent = Session::new("Code", &project.id, None);
    let mut child = Session::new("reviewer", &project.id, Some(parent.id));
    child.status = SessionStatus::Completed;
    let mut parent = parent;
    parent.status = SessionStatus::Idle;
    harness.state.db.insert_session(&parent).unwrap();
    harness.state.db.insert_session(&child).unwrap();

    let (status, _) = request_json(
        &harness.router,
        Method::POST,
        &format!("/api/v1/sessions/{}/messages", child.id),
        json!({"content": "direct child input"}),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT);

    let child_guard = harness
        .state
        .db
        .turn_lock(child.id)
        .try_lock_owned()
        .expect("test holds child turn lock");
    let (status, _) = request_json(
        &harness.router,
        Method::DELETE,
        &format!("/api/v1/sessions/{}", parent.id),
        json!({}),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert!(harness.state.db.get_session(&parent.id).unwrap().is_some());
    drop(child_guard);

    let transcript_path = harness.state.transcript_mgr.session_path(&parent.id);
    std::fs::create_dir_all(transcript_path.parent().unwrap()).unwrap();
    std::fs::create_dir(&transcript_path).unwrap();
    let (status, _) = request_json(
        &harness.router,
        Method::DELETE,
        &format!("/api/v1/sessions/{}", parent.id),
        json!({}),
    )
    .await;
    assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR);
    assert!(harness.state.db.get_session(&parent.id).unwrap().is_some());
    std::fs::remove_dir(&transcript_path).unwrap();

    let (status, deleted) = request_json(
        &harness.router,
        Method::DELETE,
        &format!("/api/v1/sessions/{}", parent.id),
        json!({}),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(deleted["deleted_sessions"], 2);
}

#[tokio::test]
async fn sends_are_rejected_while_any_descendant_is_processing() {
    let harness = harness();
    let project = crate::ProjectRecord {
        id: "project-busy".into(),
        path: harness._directory.path().to_string_lossy().into_owned(),
        name: "busy".into(),
        created_at: Utc::now(),
    };
    harness.state.db.insert_project(&project).unwrap();
    let parent = Session::new("Code", &project.id, None);
    let mut child = Session::new("coder", &project.id, Some(parent.id));
    child.status = SessionStatus::Running;
    harness.state.db.insert_session(&parent).unwrap();
    harness.state.db.insert_session(&child).unwrap();
    harness
        .state
        .db
        .update_session_status(&parent.id, SessionStatus::Idle)
        .unwrap();

    let (status, _) = request_json(
        &harness.router,
        Method::POST,
        &format!("/api/v1/sessions/{}/messages", parent.id),
        json!({"content": "new work"}),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert!(
        harness
            .state
            .db
            .list_messages(&parent.id)
            .unwrap()
            .is_empty()
    );
}
