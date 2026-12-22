use std::sync::Arc;
use std::time::Duration;

use chrono::{DateTime, TimeZone, Utc};
use mahcode_core::{Message, Session, SessionId, SessionStatus, SystemEvent};
use serde_json::{Value, json};
use tempfile::TempDir;

use super::*;
use crate::mcp::JsonRpcRequest;
use crate::{Database, ProjectRecord, TranscriptManager};

const PROJECT: &str = "ttl-project";

struct Harness {
    state: AppState,
    dir: TempDir,
}

fn harness() -> Harness {
    let dir = TempDir::new().unwrap();
    let db = Arc::new(Database::open_in_memory().unwrap());
    db.insert_project(&ProjectRecord {
        id: PROJECT.into(),
        path: "/tmp/ttl-project".into(),
        name: "ttl".into(),
        created_at: Utc::now(),
    })
    .unwrap();
    let state = AppState {
        db,
        transcript_mgr: Arc::new(TranscriptManager::new(dir.path().join("transcripts"))),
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
        event_bus: Default::default(),
        relay: Default::default(),
        web_provider: Arc::new(crate::web_provider::WebProvider::unavailable_for_tests()),
        antigravity_quota: crate::antigravity_quota::AntigravityQuotaCache::new(),
        opencode_quota: crate::opencode_quota::OpenCodeQuotaCache::new(),
        processes: crate::process_registry::ProcessRegistry::in_memory_for_tests(),
        terminals: std::sync::Arc::new(crate::terminals::TerminalRegistry::in_memory_for_tests()),
    };
    Harness { state, dir }
}

fn base() -> DateTime<Utc> {
    Utc.with_ymd_and_hms(2026, 1, 1, 0, 0, 0).unwrap()
}

/// Insert a session whose timestamps are all `at`.
fn insert(
    state: &AppState,
    parent: Option<SessionId>,
    status: SessionStatus,
    at: DateTime<Utc>,
    ttl: Option<i64>,
) -> SessionId {
    let session = Session {
        status,
        created_at: at,
        updated_at: at,
        ..Session::new("Code", PROJECT, parent)
    };
    state.db.insert_session(&session).unwrap();
    state.db.set_session_ttl(&session.id, ttl).unwrap();
    session.id
}

fn exists(state: &AppState, id: SessionId) -> bool {
    state.db.get_session(&id).unwrap().is_some()
}

fn args(value: Value) -> serde_json::Map<String, Value> {
    value.as_object().unwrap().clone()
}

// ---------------------------------------------------------------------------
// Validation and MCP tools
// ---------------------------------------------------------------------------

#[test]
fn parse_ttl_enforces_bounds_and_types() {
    assert_eq!(parse_ttl(None), Ok(None));
    assert_eq!(parse_ttl(Some(&Value::Null)), Ok(None));
    assert_eq!(parse_ttl(Some(&json!(300))), Ok(Some(300)));
    assert_eq!(parse_ttl(Some(&json!(7_776_000))), Ok(Some(7_776_000)));
    assert_eq!(parse_ttl(Some(&json!(3600.0))), Ok(Some(3600)));
    for bad in [json!(299), json!(7_776_001), json!(-5), json!(0)] {
        let error = parse_ttl(Some(&bad)).unwrap_err();
        assert!(error.contains("between 300"), "{error}");
    }
    for bad in [json!("3600"), json!(3600.5), json!(true)] {
        assert!(parse_ttl(Some(&bad)).unwrap_err().contains("integer"));
    }
}

#[test]
fn sweep_interval_defaults_and_clamps() {
    assert_eq!(sweep_interval_from(None), DEFAULT_SWEEP_INTERVAL);
    assert_eq!(sweep_interval_from(Some("junk")), DEFAULT_SWEEP_INTERVAL);
    assert_eq!(sweep_interval_from(Some("5")), MIN_SWEEP_INTERVAL);
    assert_eq!(sweep_interval_from(Some(" 600 ")), Duration::from_secs(600));
}

#[tokio::test]
async fn create_session_stores_ttl_and_rejects_out_of_range() {
    let h = harness();
    let dir = h.dir.path().to_string_lossy().into_owned();
    let created = crate::mcp_tools::handle_create_session(
        &h.state,
        &args(json!({ "directory": dir, "ttl_seconds": 3600 })),
    )
    .await
    .unwrap();
    assert_eq!(created["ttl_seconds"], 3600);
    let id: SessionId = serde_json::from_value(created["id"].clone()).unwrap();
    assert_eq!(h.state.db.get_session(&id).unwrap().unwrap().ttl_seconds, Some(3600));

    let plain =
        crate::mcp_tools::handle_create_session(&h.state, &args(json!({ "directory": dir })))
            .await
            .unwrap();
    assert_eq!(plain["ttl_seconds"], Value::Null);

    let before = h.state.db.list_sessions(None).unwrap().len();
    let (code, message, _) = crate::mcp_tools::handle_create_session(
        &h.state,
        &args(json!({ "directory": dir, "ttl_seconds": 60 })),
    )
    .await
    .unwrap_err();
    assert_eq!(code, crate::mcp::ERR_INVALID_PARAMS);
    assert!(message.contains("ttl_seconds"), "{message}");
    assert_eq!(h.state.db.list_sessions(None).unwrap().len(), before, "nothing created");
}

#[test]
fn set_session_ttl_sets_clears_and_rejects_unknown_or_child() {
    let h = harness();
    let root = insert(&h.state, None, SessionStatus::Idle, base(), None);
    let child = insert(&h.state, Some(root), SessionStatus::Idle, base(), None);

    let set = handle_set_session_ttl(
        &h.state,
        &args(json!({ "session_id": root.to_string(), "ttl_seconds": 900 })),
    )
    .unwrap();
    assert_eq!(set["ttl_seconds"], 900);
    assert!(set["expires_at"].is_string());
    assert_eq!(h.state.db.get_session(&root).unwrap().unwrap().ttl_seconds, Some(900));

    let cleared = handle_set_session_ttl(
        &h.state,
        &args(json!({ "session_id": root.to_string(), "ttl_seconds": null })),
    )
    .unwrap();
    assert_eq!(cleared["ttl_seconds"], Value::Null);
    assert_eq!(h.state.db.get_session(&root).unwrap().unwrap().ttl_seconds, None);

    let unknown = handle_set_session_ttl(
        &h.state,
        &args(json!({ "session_id": SessionId::new().to_string(), "ttl_seconds": 900 })),
    )
    .unwrap_err();
    assert!(unknown.1.contains("session not found"), "{}", unknown.1);
    for bad in [
        json!({ "session_id": root.to_string(), "ttl_seconds": 10 }),
        json!({ "session_id": root.to_string() }),
        json!({ "session_id": child.to_string(), "ttl_seconds": 900 }),
    ] {
        assert!(handle_set_session_ttl(&h.state, &args(bad)).is_err());
    }
    assert_eq!(h.state.db.get_session(&child).unwrap().unwrap().ttl_seconds, None);
}

#[tokio::test]
async fn set_session_ttl_is_routed_through_tools_call() {
    let h = harness();
    let root = insert(&h.state, None, SessionStatus::Idle, base(), None);
    let response = crate::handle_mcp_request(
        &h.state,
        JsonRpcRequest {
            jsonrpc: "2.0".into(),
            id: Some(Value::from(1)),
            method: "tools/call".into(),
            params: Some(json!({
                "name": "set_session_ttl",
                "arguments": { "session_id": root.to_string(), "ttl_seconds": 600 }
            })),
        },
    )
    .await;
    assert!(response.error.is_none(), "{:?}", response.error);
    assert_eq!(response.result.unwrap()["isError"], false);
    assert_eq!(h.state.db.get_session(&root).unwrap().unwrap().ttl_seconds, Some(600));
}

// ---------------------------------------------------------------------------
// Sweeper
// ---------------------------------------------------------------------------

#[tokio::test]
async fn sweep_deletes_expired_tree_including_children_and_broadcasts() {
    let h = harness();
    let mut events = h.state.event_bus.subscribe();
    let root = insert(&h.state, None, SessionStatus::Idle, base(), Some(3600));
    let child = insert(&h.state, Some(root), SessionStatus::Completed, base(), None);
    let grandchild = insert(&h.state, Some(child), SessionStatus::Completed, base(), None);
    h.state.db.insert_message(&Message::user(root, "hi")).ok();
    let mut old = Message::assistant(root, "done");
    old.created_at = base();
    h.state.db.insert_message(&old).unwrap();
    // The `hi` message was stamped with the real clock; sweep far enough ahead.
    let now = Utc::now() + chrono::Duration::seconds(3601);

    let report = sweep_expired_sessions(&h.state, now).await;
    assert_eq!(report.deleted.len(), 3);
    assert!(report.skipped_busy.is_empty() && report.failed == 0);
    for id in [root, child, grandchild] {
        assert!(!exists(&h.state, id), "{id} deleted");
    }
    let mut deleted_events = Vec::new();
    while let Ok(event) = events.try_recv() {
        if let SystemEvent::SessionDeleted { session_id } = event {
            deleted_events.push(session_id);
        }
    }
    assert_eq!(deleted_events, vec![grandchild, child, root], "descendants first");
}

#[tokio::test]
async fn sweep_keeps_unexpired_untimed_busy_and_recently_active_trees() {
    let h = harness();
    let now = base() + chrono::Duration::hours(2);
    let fresh = insert(&h.state, None, SessionStatus::Idle, now, Some(3600));
    let forever = insert(&h.state, None, SessionStatus::Idle, base(), None);
    let running = insert(&h.state, None, SessionStatus::Running, base(), Some(300));
    let locked = insert(&h.state, None, SessionStatus::Idle, base(), Some(300));
    let _lock = h.state.db.turn_lock(locked).try_lock_owned().unwrap();
    let busy_parent = insert(&h.state, None, SessionStatus::Idle, base(), Some(300));
    let busy_child = insert(&h.state, Some(busy_parent), SessionStatus::Running, base(), None);
    let active_parent = insert(&h.state, None, SessionStatus::Idle, base(), Some(3600));
    let active_child = insert(&h.state, Some(active_parent), SessionStatus::Idle, base(), None);
    let mut recent = Message::assistant(active_child, "still working");
    recent.created_at = now - chrono::Duration::minutes(5);
    h.state.db.insert_message(&recent).unwrap();

    let report = sweep_expired_sessions(&h.state, now).await;
    assert!(report.deleted.is_empty(), "{:?}", report.deleted);
    let mut busy = report.skipped_busy.clone();
    busy.sort_by_key(ToString::to_string);
    let mut expected = vec![running, locked, busy_parent];
    expected.sort_by_key(ToString::to_string);
    assert_eq!(busy, expected);
    for id in [fresh, forever, running, locked, busy_parent, busy_child, active_parent, active_child] {
        assert!(exists(&h.state, id), "{id} kept");
    }

    // Once the lock is released and the clock passes the child's activity,
    // the previously busy and recently active trees are swept.
    drop(_lock);
    let later = now + chrono::Duration::hours(2);
    let report = sweep_expired_sessions(&h.state, later).await;
    assert!(!exists(&h.state, locked));
    assert!(!exists(&h.state, active_parent) && !exists(&h.state, active_child));
    assert!(exists(&h.state, forever) && exists(&h.state, running));
    assert!(report.skipped_busy.contains(&running));
}

#[tokio::test]
async fn sweep_skips_tree_with_registered_runner() {
    let h = harness();
    let root = insert(&h.state, None, SessionStatus::Idle, base(), Some(300));
    let child = insert(&h.state, Some(root), SessionStatus::Idle, base(), None);
    h.state
        .active_cancellations
        .write()
        .unwrap()
        .insert(child, Default::default());
    let now = base() + chrono::Duration::days(1);
    let report = sweep_expired_sessions(&h.state, now).await;
    assert_eq!(report.skipped_busy, vec![root]);
    assert!(exists(&h.state, root) && exists(&h.state, child));
}

#[tokio::test]
async fn get_session_status_exposes_ttl_and_expiry() {
    let h = harness();
    let root = insert(&h.state, None, SessionStatus::Idle, base(), Some(600));
    let status = crate::mcp_tools::handle_get_session_status(
        &h.state,
        &args(json!({ "session_id": root.to_string() })),
    )
    .unwrap();
    assert_eq!(status["ttl_seconds"], 600);
    assert_eq!(status["session"]["ttl_seconds"], 600);
    let expires: DateTime<Utc> = serde_json::from_value(status["expires_at"].clone()).unwrap();
    assert_eq!(expires, base() + chrono::Duration::seconds(600));
}

#[tokio::test]
async fn cleanup_empty_managed_workspaces_guards_primary_and_nonempty() {
    use crate::db_workspaces::{NewWorkspace, WorkspaceKind, WorkspaceSetupState};

    let h = harness();
    let data_root = h.dir.path().join("data");
    let wt_root = data_root.join("worktrees").join(PROJECT);
    std::fs::create_dir_all(&wt_root).unwrap();

    // Primary workspace must never be deleted even when empty.
    let primary = h.state.db.ensure_primary_workspace(PROJECT).unwrap();
    // Non-empty managed workspace must never be deleted.
    let nonempty_path = wt_root.join("nonempty");
    let nonempty = h
        .state
        .db
        .insert_workspace(&NewWorkspace {
            project_id: PROJECT,
            path: nonempty_path.to_str().unwrap(),
            kind: WorkspaceKind::Managed,
            name: "nonempty",
            display_name: None,
            base_ref: Some("HEAD"),
            parent_workspace_id: Some(&primary.id),
            created_by_session_id: None,
            note: "",
            setup_state: WorkspaceSetupState::None,
            sort_order: None,
        })
        .unwrap();
    let survivor = insert(&h.state, None, SessionStatus::Idle, base(), None);
    h.state.db.assign_session_to_workspace(&survivor, &nonempty.id).unwrap();

    // Empty managed workspace (vanished dir under managed root) should be deleted.
    let empty_path = wt_root.join("empty");
    let empty = h
        .state
        .db
        .insert_workspace(&NewWorkspace {
            project_id: PROJECT,
            path: empty_path.to_str().unwrap(),
            kind: WorkspaceKind::Managed,
            name: "empty",
            display_name: None,
            base_ref: Some("HEAD"),
            parent_workspace_id: Some(&primary.id),
            created_by_session_id: None,
            note: "",
            setup_state: WorkspaceSetupState::None,
            sort_order: None,
        })
        .unwrap();

    crate::routes_workspaces::cleanup_empty_managed_workspaces_in(
        &h.state,
        &data_root,
        vec![primary.id.clone(), nonempty.id.clone(), empty.id.clone()],
    )
    .await;

    assert!(h.state.db.get_workspace(&primary.id).unwrap().is_some(), "primary kept");
    assert!(h.state.db.get_workspace(&nonempty.id).unwrap().is_some(), "nonempty kept");
    assert!(h.state.db.get_workspace(&empty.id).unwrap().is_none(), "empty managed deleted");
}

#[tokio::test]
async fn sweep_deletes_session_in_primary_without_deleting_primary_workspace() {
    let h = harness();
    let primary = h.state.db.ensure_primary_workspace(PROJECT).unwrap();
    let root = insert(&h.state, None, SessionStatus::Idle, base(), Some(300));
    h.state.db.assign_session_to_workspace(&root, &primary.id).unwrap();

    let report = sweep_expired_sessions(&h.state, base() + chrono::Duration::hours(1)).await;
    assert_eq!(report.deleted, vec![root]);
    assert!(!exists(&h.state, root));
    assert!(h.state.db.get_workspace(&primary.id).unwrap().is_some());
}
