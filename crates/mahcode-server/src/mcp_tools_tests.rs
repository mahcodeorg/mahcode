use std::sync::Arc;

use mahcode_core::{EventBus, SessionId};
use serde_json::{Map, Value, json};
use tempfile::TempDir;

use crate::db::{Database, ProjectRecord};
use crate::mcp::ERR_INVALID_PARAMS;
use crate::mcp_tools::{handle_create_session, handle_search_sessions};
use crate::{AppState, TranscriptManager};

fn test_state() -> (AppState, TempDir) {
    let dir = TempDir::new().unwrap();
    let state = AppState {
        db: Arc::new(Database::open_in_memory().unwrap()),
        transcript_mgr: Arc::new(TranscriptManager::new(dir.path())),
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
        max_provider_retries: 0,
        event_bus: EventBus::default(),
        relay: Default::default(),
        web_provider: Arc::new(crate::web_provider::WebProvider::unavailable_for_tests()),
        antigravity_quota: crate::antigravity_quota::AntigravityQuotaCache::new(),
        opencode_quota: crate::opencode_quota::OpenCodeQuotaCache::new(),
        processes: crate::process_registry::ProcessRegistry::in_memory_for_tests(),
        terminals: Arc::new(crate::terminals::TerminalRegistry::in_memory_for_tests()),
    };
    state
        .db
        .insert_project(&ProjectRecord {
            id: "proj".into(),
            path: dir.path().to_string_lossy().into_owned(),
            name: "proj".into(),
            created_at: chrono::Utc::now(),
        })
        .unwrap();
    (state, dir)
}

fn args(value: Value) -> Map<String, Value> {
    value.as_object().unwrap().clone()
}

#[tokio::test]
async fn create_session_attaches_owner_without_setting_parent() {
    let (state, dir) = test_state();
    let dir_str = dir.path().to_string_lossy().into_owned();

    let owner = handle_create_session(&state, &args(json!({ "directory": dir_str })))
        .await
        .unwrap();
    let owner_id: SessionId = serde_json::from_value(owner["id"].clone()).unwrap();
    assert_eq!(owner["owner_session_id"], Value::Null);

    let attached = handle_create_session(
        &state,
        &args(json!({
            "directory": dir_str,
            "parent_session_id": owner_id.to_string(),
            "title": "Attached worker"
        })),
    )
    .await
    .unwrap();
    let attached_id: SessionId = serde_json::from_value(attached["id"].clone()).unwrap();
    assert_eq!(attached["owner_session_id"], owner_id.to_string());
    assert_eq!(attached["parent_session_id"], Value::Null);

    let record = state.db.get_session(&attached_id).unwrap().unwrap();
    assert_eq!(record.owner_session_id, Some(owner_id));
    assert_eq!(record.parent_session_id, None);
    // The owner's WebSocket subscription routes the attached session's events.
    assert_eq!(state.db.list_attached_session_ids(&owner_id).unwrap(), vec![attached_id]);
    assert!(state.db.list_attached_session_ids(&attached_id).unwrap().is_empty());
}

#[tokio::test]
async fn create_session_rejects_invalid_or_unknown_parent_session_id() {
    let (state, dir) = test_state();
    let dir_str = dir.path().to_string_lossy().into_owned();

    let (code, msg, _) = handle_create_session(
        &state,
        &args(json!({ "directory": dir_str, "parent_session_id": "not-a-uuid" })),
    )
    .await
    .unwrap_err();
    assert_eq!(code, ERR_INVALID_PARAMS);
    assert!(msg.contains("UUID"), "{msg}");

    let unknown = SessionId::new();
    let (code, msg, _) = handle_create_session(
        &state,
        &args(json!({ "directory": dir_str, "parent_session_id": unknown.to_string() })),
    )
    .await
    .unwrap_err();
    assert_eq!(code, ERR_INVALID_PARAMS);
    assert_eq!(msg, "parent session not found");
}

#[tokio::test]
async fn search_sessions_filters_attached_sessions() {
    let (state, dir) = test_state();
    let dir_str = dir.path().to_string_lossy().into_owned();

    let owner_a = handle_create_session(&state, &args(json!({ "directory": dir_str })))
        .await
        .unwrap();
    let owner_a_id: SessionId = serde_json::from_value(owner_a["id"].clone()).unwrap();

    let owner_b = handle_create_session(&state, &args(json!({ "directory": dir_str })))
        .await
        .unwrap();
    let owner_b_id: SessionId = serde_json::from_value(owner_b["id"].clone()).unwrap();

    let attached_a = handle_create_session(
        &state,
        &args(json!({ "directory": dir_str, "parent_session_id": owner_a_id.to_string() })),
    )
    .await
    .unwrap();
    let attached_a_id = attached_a["id"].as_str().unwrap().to_string();

    let _attached_b = handle_create_session(
        &state,
        &args(json!({ "directory": dir_str, "parent_session_id": owner_b_id.to_string() })),
    )
    .await
    .unwrap();

    // Default include_attached = true returns all 4 sessions.
    let all = handle_search_sessions(&state, &args(json!({}))).unwrap();
    assert_eq!(all["sessions"].as_array().unwrap().len(), 4);

    // include_attached = false returns only the 2 unattached sessions.
    let unattached =
        handle_search_sessions(&state, &args(json!({ "include_attached": false }))).unwrap();
    assert_eq!(unattached["sessions"].as_array().unwrap().len(), 2);

    // owner_session_id filters to sessions attached to that specific owner.
    let only_a = handle_search_sessions(
        &state,
        &args(json!({ "owner_session_id": owner_a_id.to_string() })),
    )
    .unwrap();
    let only_a_list = only_a["sessions"].as_array().unwrap();
    assert_eq!(only_a_list.len(), 1);
    assert_eq!(only_a_list[0]["id"].as_str().unwrap(), attached_a_id);
    assert_eq!(
        only_a_list[0]["owner_session_id"].as_str().unwrap(),
        owner_a_id.to_string()
    );
}

#[tokio::test]
async fn create_session_hidden_and_attached_ttl_defaults_and_overrides() {
    let (state, dir) = test_state();
    let dir_str = dir.path().to_string_lossy().into_owned();

    // Plain session: hidden=false, ttl_seconds=null.
    let owner = handle_create_session(&state, &args(json!({ "directory": dir_str })))
        .await
        .unwrap();
    let owner_id: SessionId = serde_json::from_value(owner["id"].clone()).unwrap();
    assert_eq!(owner["hidden"], false);
    assert_eq!(owner["ttl_seconds"], Value::Null);
    assert!(!state.db.get_session(&owner_id).unwrap().unwrap().hidden);

    // Attached session with omitted hidden and ttl_seconds: defaults to hidden=true, ttl_seconds=86400.
    let default_attached = handle_create_session(
        &state,
        &args(json!({ "directory": dir_str, "parent_session_id": owner_id.to_string() })),
    )
    .await
    .unwrap();
    let default_id: SessionId = serde_json::from_value(default_attached["id"].clone()).unwrap();
    assert_eq!(default_attached["hidden"], true);
    assert_eq!(default_attached["ttl_seconds"], 86400);
    let rec = state.db.get_session(&default_id).unwrap().unwrap();
    assert!(rec.hidden);
    assert_eq!(rec.ttl_seconds, Some(86400));

    // Attached session with explicit hidden=false and ttl_seconds=3600.
    let visible_attached = handle_create_session(
        &state,
        &args(json!({
            "directory": dir_str,
            "parent_session_id": owner_id.to_string(),
            "hidden": false,
            "ttl_seconds": 3600
        })),
    )
    .await
    .unwrap();
    let visible_id: SessionId = serde_json::from_value(visible_attached["id"].clone()).unwrap();
    assert_eq!(visible_attached["hidden"], false);
    assert_eq!(visible_attached["ttl_seconds"], 3600);
    let rec = state.db.get_session(&visible_id).unwrap().unwrap();
    assert!(!rec.hidden);
    assert_eq!(rec.ttl_seconds, Some(3600));

    // Attached session with explicit ttl_seconds=null clears the default.
    let forever_attached = handle_create_session(
        &state,
        &args(json!({
            "directory": dir_str,
            "parent_session_id": owner_id.to_string(),
            "ttl_seconds": null
        })),
    )
    .await
    .unwrap();
    let forever_id: SessionId = serde_json::from_value(forever_attached["id"].clone()).unwrap();
    assert_eq!(forever_attached["ttl_seconds"], Value::Null);
    assert_eq!(state.db.get_session(&forever_id).unwrap().unwrap().ttl_seconds, None);

    // Invalid hidden type rejected.
    let (code, msg, _) = handle_create_session(
        &state,
        &args(json!({ "directory": dir_str, "hidden": "yes" })),
    )
    .await
    .unwrap_err();
    assert_eq!(code, ERR_INVALID_PARAMS);
    assert!(msg.contains("boolean"), "{msg}");
}
