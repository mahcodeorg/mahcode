//! HTTP integration tests for [`crate::routes_bots`].

use std::sync::Arc;

use axum::Router;
use axum::body::{Body, to_bytes};
use axum::http::{Method, Request, StatusCode};
use mahcode_core::{EventBus, SessionId, SessionStatus};
use serde_json::{Value, json};
use tempfile::TempDir;
use tower::ServiceExt;

use crate::routes::{AppState, build_router};
use crate::terminals::TerminalRegistry;
use crate::{Database, ProjectRecord, TranscriptManager};

pub(crate) fn build_test_state(data_dir: &std::path::Path) -> AppState {
    let db = Arc::new(Database::open_in_memory().expect("database opens"));
    let terminals = Arc::new(TerminalRegistry::new(Some(data_dir.join("terminals"))));
    AppState {
        db,
        transcript_mgr: Arc::new(TranscriptManager::new(data_dir.join("transcripts"))),
        active_cancellations: Arc::default(),
        child_controls: Default::default(),
        todo_tools: Arc::default(),
        active_steers: Arc::default(),
        active_migrations: Default::default(),
        permission_service: Arc::new(crate::PermissionCoordinator::new()),
        provider: None,
        wirellm_url: None,
        wirellm_key: None,
        models: Default::default(),
        discovered_models: Arc::default(),
        default_model: None,
        max_provider_retries: 10,
        event_bus: EventBus::default(),
        relay: Default::default(),
        web_provider: Arc::new(crate::web_provider::WebProvider::unavailable_for_tests()),
        antigravity_quota: crate::antigravity_quota::AntigravityQuotaCache::new(),
        opencode_quota: crate::opencode_quota::OpenCodeQuotaCache::new(),
        processes: crate::process_registry::ProcessRegistry::in_memory_for_tests(),
        terminals,
    }
}

fn fixture(projects: &[&str]) -> (AppState, Router, TempDir) {
    let dir = TempDir::new().expect("temp dir");
    let state = build_test_state(dir.path());
    for id in projects {
        state
            .db
            .insert_project(&ProjectRecord {
                id: (*id).to_string(),
                path: format!("{}/{id}", dir.path().display()),
                name: (*id).to_string(),
                created_at: chrono::Utc::now(),
            })
            .expect("insert project");
    }
    let router = build_router(state.clone());
    (state, router, dir)
}

async fn send_json(
    router: &Router,
    method: Method,
    uri: &str,
    body: Option<Value>,
) -> (StatusCode, Value) {
    let mut builder = Request::builder().method(method).uri(uri);
    let body = if let Some(json_body) = body {
        builder = builder.header("content-type", "application/json");
        Body::from(json_body.to_string())
    } else {
        Body::empty()
    };
    let response = router
        .clone()
        .oneshot(builder.body(body).unwrap())
        .await
        .expect("request executes");
    let status = response.status();
    let bytes = to_bytes(response.into_body(), usize::MAX)
        .await
        .expect("read body");
    let json: Value = serde_json::from_slice(&bytes).expect("valid json response");
    (status, json)
}

#[tokio::test]
async fn create_list_get_patch_delete_bot() {
    let (state, router, _dir) = fixture(&["proj-a", "proj-b"]);

    let (st, created) = send_json(
        &router,
        Method::POST,
        "/api/projects/proj-a/bots",
        Some(json!({
            "name": "  Ops Bot  ",
            "instructions": "Keep builds green",
            "model": "test-model",
            "keep_recent_turns": 7
        })),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED);
    assert_eq!(created["name"], "Ops Bot");
    assert_eq!(created["icon"], "bot");
    assert_eq!(created["color"], "purple");
    assert_eq!(created["keep_recent_turns"], 7);
    assert_eq!(created["selected_model"], "test-model");
    let bot_id = created["id"].as_str().unwrap().to_string();
    let session_id: SessionId = created["session_id"].as_str().unwrap().parse().unwrap();

    let (st, all) = send_json(&router, Method::GET, "/api/bots", None).await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(all.as_array().unwrap().len(), 1);

    let (st, filtered) =
        send_json(&router, Method::GET, "/api/bots?project_id=proj-b", None).await;
    assert_eq!(st, StatusCode::OK);
    assert!(filtered.as_array().unwrap().is_empty());

    let (st, fetched) =
        send_json(&router, Method::GET, &format!("/api/bots/{bot_id}"), None).await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(fetched["id"], bot_id);

    // Patch name + clear nullable field.
    let (st, patched) = send_json(
        &router,
        Method::PATCH,
        &format!("/api/bots/{bot_id}"),
        Some(json!({
            "name": "Release Manager",
            "auto_compact_tokens": null
        })),
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(patched["name"], "Release Manager");
    assert!(patched["auto_compact_tokens"].is_null());

    // Backing session title stays in sync.
    let session = state.db.get_session(&session_id).unwrap().expect("session");
    assert_eq!(session.title.as_deref(), Some("Release Manager"));

    let (st, deleted) = send_json(
        &router,
        Method::DELETE,
        &format!("/api/bots/{bot_id}"),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(deleted["deleted"], true);
    assert!(state.db.get_bot(&bot_id).unwrap().is_none());
    assert!(state.db.get_session(&session_id).unwrap().is_none());
}

#[tokio::test]
async fn creates_and_lists_many_bots_in_one_project() {
    let (_state, router, _dir) = fixture(&["proj-a"]);

    for i in 0..20 {
        let (st, _) = send_json(
            &router,
            Method::POST,
            "/api/projects/proj-a/bots",
            Some(json!({ "name": format!("Bot {i}") })),
        )
        .await;
        assert_eq!(st, StatusCode::CREATED);
    }

    for path in ["/api/projects/proj-a/bots", "/api/bots?project_id=proj-a", "/api/bots"] {
        let (st, listed) = send_json(&router, Method::GET, path, None).await;
        assert_eq!(st, StatusCode::OK);
        assert_eq!(listed.as_array().unwrap().len(), 20, "{path}");
    }
}

#[tokio::test]
async fn rejects_invalid_inputs_and_missing_project() {
    let (_state, router, _dir) = fixture(&["proj-a"]);

    let (st, _) = send_json(
        &router,
        Method::POST,
        "/api/projects/missing/bots",
        Some(json!({ "name": "Bot" })),
    )
    .await;
    assert_eq!(st, StatusCode::NOT_FOUND);

    let (st, body) = send_json(
        &router,
        Method::POST,
        "/api/projects/proj-a/bots",
        Some(json!({ "name": "   " })),
    )
    .await;
    assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(body["error"], "invalid_name");

    let (st, body) = send_json(
        &router,
        Method::POST,
        "/api/projects/proj-a/bots",
        Some(json!({ "name": "a".repeat(49) })),
    )
    .await;
    assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(body["error"], "invalid_name");

    let (st, body) = send_json(
        &router,
        Method::POST,
        "/api/projects/proj-a/bots",
        Some(json!({ "name": "Bot", "keep_recent_turns": 0 })),
    )
    .await;
    assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(body["error"], "invalid_keep_recent_turns");

    let (st, body) = send_json(
        &router,
        Method::POST,
        "/api/projects/proj-a/bots",
        Some(json!({ "name": "Bot", "auto_compact_tokens": -1 })),
    )
    .await;
    assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(body["error"], "invalid_auto_compact_tokens");

    let (st, body) = send_json(
        &router,
        Method::POST,
        "/api/projects/proj-a/bots",
        Some(json!({ "name": "Bot", "icon": "   " })),
    )
    .await;
    assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(body["error"], "invalid_icon");

    let (st, body) = send_json(
        &router,
        Method::POST,
        "/api/projects/proj-a/bots",
        Some(json!({ "name": "Bot", "color": "x".repeat(33) })),
    )
    .await;
    assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(body["error"], "invalid_color");

    let (st, body) = send_json(
        &router,
        Method::POST,
        "/api/projects/proj-a/bots",
        Some(json!({ "name": "Bot", "instructions": "x".repeat(20_001) })),
    )
    .await;
    assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(body["error"], "invalid_instructions");

    // Whitespace-only optional text and auto_compact_tokens: 0 normalize to null.
    let (st, created) = send_json(
        &router,
        Method::POST,
        "/api/projects/proj-a/bots",
        Some(json!({
            "name": "Normalized Bot",
            "icon": "  star  ",
            "color": "  blue  ",
            "compactor_model": "   ",
            "compactor_prompt": "\t\n",
            "auto_compact_tokens": 0
        })),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED);
    assert_eq!(created["icon"], "star");
    assert_eq!(created["color"], "blue");
    assert!(created["compactor_model"].is_null());
    assert!(created["compactor_prompt"].is_null());
    assert!(created["auto_compact_tokens"].is_null());
}

#[tokio::test]
async fn description_is_normalized_validated_and_clearable() {
    let (_state, router, _dir) = fixture(&["proj-a"]);
    let uri = "/api/projects/proj-a/bots";

    let (st, plain) = send_json(&router, Method::POST, uri, Some(json!({ "name": "Plain" }))).await;
    assert_eq!(st, StatusCode::CREATED);
    assert_eq!(plain["description"], "");

    let (st, created) = send_json(
        &router,
        Method::POST,
        uri,
        Some(json!({ "name": "Ops", "description": "  Ships\r\n\tbuilds  " })),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED);
    assert_eq!(created["description"], "Ships builds");
    let bot_uri = format!("/api/bots/{}", created["id"].as_str().unwrap());

    // The cap counts characters, not bytes.
    let max = "é".repeat(160);
    let (st, patched) =
        send_json(&router, Method::PATCH, &bot_uri, Some(json!({ "description": max }))).await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(patched["description"], max);

    for (method, target) in [(Method::PATCH, bot_uri.as_str()), (Method::POST, uri)] {
        let body = json!({ "name": "Long", "description": "é".repeat(161) });
        let (st, err) = send_json(&router, method, target, Some(body)).await;
        assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(err["error"], "invalid_description");
    }

    // Omitting the field leaves it unchanged; an empty string clears it.
    let (_, kept) =
        send_json(&router, Method::PATCH, &bot_uri, Some(json!({ "name": "Ops 2" }))).await;
    assert_eq!(kept["description"], max);
    let (st, cleared) =
        send_json(&router, Method::PATCH, &bot_uri, Some(json!({ "description": "  " }))).await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(cleared["description"], "");
}

#[tokio::test]
async fn refuses_delete_while_bot_session_is_running() {
    let (state, router, _dir) = fixture(&["proj-a"]);

    let (st, created) = send_json(
        &router,
        Method::POST,
        "/api/projects/proj-a/bots",
        Some(json!({ "name": "Busy Bot" })),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED);
    let bot_id = created["id"].as_str().unwrap().to_string();
    let session_id: SessionId = created["session_id"].as_str().unwrap().parse().unwrap();

    state
        .db
        .update_session_status(&session_id, SessionStatus::Running)
        .unwrap();

    let (st, body) = send_json(
        &router,
        Method::DELETE,
        &format!("/api/bots/{bot_id}"),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::CONFLICT);
    assert_eq!(body["error"], "bot_running");
    assert!(state.db.get_bot(&bot_id).unwrap().is_some());
}

/// Calls an MCP tool and returns its structured result.
async fn mcp_call(state: &AppState, name: &str, arguments: Value) -> Value {
    let request = crate::mcp::JsonRpcRequest {
        jsonrpc: "2.0".into(),
        id: Some(json!(1)),
        method: "tools/call".into(),
        params: Some(json!({ "name": name, "arguments": arguments })),
    };
    let response = crate::mcp::handle_mcp_request_scoped(state, request, None, None).await;
    response.result.expect("tool result")["structuredContent"].clone()
}

#[tokio::test]
async fn new_bot_gets_compaction_defaults_over_http_and_mcp() {
    let (state, router, _dir) = fixture(&["proj-a"]);
    let (st, created) = send_json(
        &router,
        Method::POST,
        "/api/projects/proj-a/bots",
        Some(json!({ "name": "Fresh" })),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED);
    assert_eq!(created["auto_compact_tokens"], 300_000);
    assert_eq!(created["keep_recent_turns"], 3);
    assert_eq!(created["auto_compact_on_idle"], true);
    assert_eq!(created["context_enabled"], true);
    assert_eq!(created["quota_resume_enabled"], true);

    let got = mcp_call(&state, "bot_get", json!({ "bot_id": created["id"] })).await;
    assert_eq!(got["auto_compact_tokens"], 300_000);
    assert_eq!(got["keep_recent_turns"], 3);
    assert_eq!(got["auto_compact_on_idle"], true);
    assert_eq!(got["context_enabled"], true);
    assert_eq!(got["quota_resume_enabled"], true);

    // Explicitly passing false persists false for each flag.
    let (st, opted_out) = send_json(
        &router,
        Method::POST,
        "/api/projects/proj-a/bots",
        Some(json!({
            "name": "Opt Out",
            "auto_compact_on_idle": false,
            "context_enabled": false,
            "quota_resume_enabled": false
        })),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED);
    assert_eq!(opted_out["auto_compact_on_idle"], false);
    assert_eq!(opted_out["context_enabled"], false);
    assert_eq!(opted_out["quota_resume_enabled"], false);
}

#[tokio::test]
async fn saved_compaction_values_survive_unrelated_updates() {
    let (state, router, _dir) = fixture(&["proj-a"]);
    for (name, tokens, turns) in [("Old", 200_000, 5), ("Low", 150_000, 4), ("Mid", 250_000, 3)] {
        let (st, created) = send_json(
            &router,
            Method::POST,
            "/api/projects/proj-a/bots",
            Some(json!({ "name": name, "auto_compact_tokens": tokens, "keep_recent_turns": turns })),
        )
        .await;
        assert_eq!(st, StatusCode::CREATED);
        let id = created["id"].as_str().unwrap().to_string();
        let uri = format!("/api/bots/{id}");

        let patch = json!({ "instructions": "Changed over HTTP" });
        let (st, _) = send_json(&router, Method::PATCH, &uri, Some(patch)).await;
        assert_eq!(st, StatusCode::OK);
        mcp_call(&state, "bot_update", json!({ "bot_id": id, "description": "Via MCP" })).await;

        let (_, fetched) = send_json(&router, Method::GET, &uri, None).await;
        assert_eq!(fetched["description"], "Via MCP", "{name}");
        assert_eq!(fetched["auto_compact_tokens"], tokens, "{name}");
        assert_eq!(fetched["keep_recent_turns"], turns, "{name}");
    }
}

#[tokio::test]
async fn compacted_since_read_tracks_checkpoint_and_read_at() {
    let (state, router, _dir) = fixture(&["proj-a"]);
    let (st, created) = send_json(
        &router,
        Method::POST,
        "/api/projects/proj-a/bots",
        Some(json!({ "name": "Compactor Bot" })),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED);
    assert_eq!(created["compacted_since_read"], false);
    let bot_id = created["id"].as_str().unwrap().to_string();
    let session_id: SessionId = created["session_id"].as_str().unwrap().parse().unwrap();
    let bot_uri = format!("/api/bots/{bot_id}");

    // Checkpoint with no last_read_at => compacted_since_read is true.
    state
        .db
        .set_session_read_at(session_id, None)
        .expect("clear last_read_at");
    let cp_time = chrono::Utc::now() - chrono::Duration::seconds(5);
    state
        .db
        .insert_bot_checkpoint(&crate::db_bots::BotCheckpointRecord {
            id: "cp-1".to_string(),
            bot_id: Some(bot_id.clone()),
            session_id,
            summary: "Compacted summary".to_string(),
            tail_start_message_id: None,
            divider_message_id: None,
            compactor_model: "test-model".to_string(),
            context_tokens_before: Some(120_000),
            pending_external_seed: false,
            created_at: cp_time.timestamp_millis(),
        })
        .expect("insert checkpoint");

    let (st, fetched) = send_json(&router, Method::GET, &bot_uri, None).await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(fetched["compacted_since_read"], true);

    // last_read_at earlier than checkpoint => still true.
    state
        .db
        .set_session_read_at(session_id, Some(cp_time - chrono::Duration::seconds(10)))
        .expect("set earlier last_read_at");
    let (st, fetched) = send_json(&router, Method::GET, &bot_uri, None).await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(fetched["compacted_since_read"], true);

    // POST /api/sessions/{id}/read advances last_read_at >= checkpoint.created_at => false.
    let (st, _) = send_json(
        &router,
        Method::POST,
        &format!("/api/sessions/{session_id}/read"),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    let (st, fetched) = send_json(&router, Method::GET, &bot_uri, None).await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(fetched["compacted_since_read"], false);
}
