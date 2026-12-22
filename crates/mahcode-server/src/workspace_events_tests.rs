//! Workspace / UI-state routes publish live events for every client (§4.1, §4.7).

use super::*;
use mahcode_core::SystemEvent;
use tokio::sync::broadcast::Receiver;

fn drain(rx: &mut Receiver<SystemEvent>) -> Vec<SystemEvent> {
    let mut out = Vec::new();
    while let Ok(event) = rx.try_recv() {
        out.push(event);
    }
    out
}

async fn seeded(h: &Harness) -> (String, String) {
    let project_id = seed_project(&h.router, "/tmp/ws-events", "Events").await;
    let ws = h.db.ensure_primary_workspace(&project_id).unwrap();
    (project_id, ws.id)
}

#[tokio::test]
async fn patch_workspace_publishes_updated_with_full_record() {
    let h = harness().await;
    let (_, ws_id) = seeded(&h).await;
    let mut rx = h.state.event_bus.subscribe();
    let body = response_json(
        &h.router,
        Method::PATCH,
        &format!("/api/workspaces/{ws_id}"),
        Some(json!({ "note": "hello", "pinned": true }).to_string()),
    )
    .await;
    assert_eq!(body["note"], "hello");
    let events = drain(&mut rx);
    let updated: Vec<_> = events
        .iter()
        .filter_map(|e| match e {
            SystemEvent::WorkspaceUpdated { workspace } => Some(workspace),
            _ => None,
        })
        .collect();
    assert_eq!(updated.len(), 1);
    assert_eq!(updated[0]["id"], json!(ws_id));
    assert_eq!(updated[0]["note"], "hello");
    let wire = serde_json::to_value(&events[0]).unwrap();
    assert_eq!(wire["type"], "workspace_updated");
}

#[tokio::test]
async fn ui_state_and_layout_puts_publish_changed_events() {
    let h = harness().await;
    let (_, ws_id) = seeded(&h).await;
    let mut rx = h.state.event_bus.subscribe();
    let doc = response_json(&h.router, Method::GET, "/api/ui-state", None).await;
    let rev = doc["revision"].as_u64().unwrap();
    let put = response_json(
        &h.router,
        Method::PUT,
        "/api/ui-state",
        Some(json!({ "base_revision": rev, "patch": { "active_workspace_id": ws_id } }).to_string()),
    )
    .await;
    assert_eq!(put["revision"].as_u64().unwrap(), rev + 1);
    let events = drain(&mut rx);
    assert!(matches!(
        events.as_slice(),
        [SystemEvent::UiStateChanged { revision, state: Some(_) }] if *revision == rev + 1
    ));
    assert_eq!(serde_json::to_value(&events[0]).unwrap()["type"], "ui_state_changed");

    // A stale revision conflicts and publishes nothing.
    let conflict = response_json(
        &h.router,
        Method::PUT,
        "/api/ui-state",
        Some(json!({ "base_revision": rev, "patch": {} }).to_string()),
    )
    .await;
    assert_eq!(conflict["error"], "revision_conflict");
    assert!(drain(&mut rx).is_empty());

    let layout_doc = response_json(
        &h.router,
        Method::GET,
        &format!("/api/workspaces/{ws_id}/layout"),
        None,
    )
    .await;
    let layout_rev = layout_doc["revision"].as_u64().unwrap();
    let layout = json!({
        "tabs": { "t1": { "id": "t1", "kind": "session", "ref": "s1", "created_at": 1700000000 } },
        "groups": { "g1": { "id": "g1", "tab_ids": ["t1"], "active_tab_id": "t1", "mru": ["t1"] } },
        "root": { "type": "leaf", "group_id": "g1" },
        "active_group_id": "g1"
    });
    let _ = response_json(
        &h.router,
        Method::PUT,
        &format!("/api/workspaces/{ws_id}/layout"),
        Some(json!({ "base_revision": layout_rev, "layout": layout }).to_string()),
    )
    .await;
    let events = drain(&mut rx);
    assert!(matches!(
        events.as_slice(),
        [SystemEvent::WorkspaceLayoutChanged { workspace_id, revision, layout: Some(_) }]
            if *workspace_id == ws_id && *revision == layout_rev + 1
    ));
}

#[tokio::test]
async fn pinned_tabs_put_persists_and_broadcasts_ui_state_changed() {
    let h = harness().await;
    let (_, ws_id) = seeded(&h).await;
    let mut rx = h.state.event_bus.subscribe();
    let doc = response_json(&h.router, Method::GET, "/api/ui-state", None).await;
    let rev = doc["revision"].as_u64().unwrap();
    let put = response_json(
        &h.router,
        Method::PUT,
        "/api/ui-state",
        Some(
            json!({
                "base_revision": rev,
                "patch": {
                    "pinned_tabs": [
                        { "id": "pt-1", "kind": "session", "ref": "s-1", "title": "First", "workspace_id": ws_id },
                        { "id": "pt-2", "kind": "memories", "ref": "memories", "title": "Memories" }
                    ]
                }
            })
            .to_string(),
        ),
    )
    .await;
    assert_eq!(put["revision"].as_u64().unwrap(), rev + 1);
    assert_eq!(put["pinned_tabs"].as_array().unwrap().len(), 2);
    assert_eq!(put["pinned_tabs"][0]["id"], "pt-1");
    assert_eq!(put["pinned_tabs"][1]["kind"], "memories");

    let events = drain(&mut rx);
    assert_eq!(events.len(), 1);
    match &events[0] {
        SystemEvent::UiStateChanged { revision, state: Some(state) } => {
            assert_eq!(*revision, rev + 1);
            assert_eq!(state["pinned_tabs"].as_array().unwrap().len(), 2);
            assert_eq!(state["pinned_tabs"][0]["ref"], "s-1");
        }
        other => panic!("unexpected event: {other:?}"),
    }
}

#[tokio::test]
async fn created_and_deleted_helpers_use_frontend_wire_shape() {
    let h = harness().await;
    let (project_id, ws_id) = seeded(&h).await;
    let record = h.db.get_workspace(&ws_id).unwrap().unwrap();
    let mut rx = h.state.event_bus.subscribe();
    crate::workspace_events::publish_workspace_created(&h.state, &record);
    crate::workspace_events::publish_workspace_deleted(&h.state, &record);
    let events = drain(&mut rx);
    let created = serde_json::to_value(&events[0]).unwrap();
    assert_eq!(created["type"], "workspace_created");
    assert_eq!(created["workspace"]["id"], json!(ws_id));
    let deleted = serde_json::to_value(&events[1]).unwrap();
    assert_eq!(
        deleted,
        json!({ "type": "workspace_deleted", "workspace_id": ws_id, "project_id": project_id })
    );
}

#[tokio::test]
async fn moving_a_session_updates_both_workspaces_and_session_metadata() {
    let h = harness().await;
    let (project_id, primary) = seeded(&h).await;
    let other = h
        .db
        .insert_workspace(&crate::db_workspaces::NewWorkspace {
            project_id: &project_id,
            path: "/tmp/ws-events-other",
            kind: crate::db_workspaces::WorkspaceKind::Managed,
            name: "other",
            display_name: None,
            base_ref: None,
            parent_workspace_id: None,
            created_by_session_id: None,
            note: "",
            setup_state: crate::db_workspaces::WorkspaceSetupState::Ok,
            sort_order: None,
        })
        .unwrap();
    let created = response_json(
        &h.router,
        Method::POST,
        "/api/sessions",
        Some(json!({ "project_id": project_id, "agent": "Code" }).to_string()),
    )
    .await;
    let sid = created["id"].as_str().unwrap().to_string();
    h.db.assign_session_to_workspace(&sid.parse().unwrap(), &primary).unwrap();
    let mut rx = h.state.event_bus.subscribe();
    let _ = response_json(
        &h.router,
        Method::PATCH,
        &format!("/api/sessions/{sid}"),
        Some(json!({ "workspace_id": other.id }).to_string()),
    )
    .await;
    let events = drain(&mut rx);
    let updated_ids: Vec<String> = events
        .iter()
        .filter_map(|e| match e {
            SystemEvent::WorkspaceUpdated { workspace } => {
                workspace["id"].as_str().map(str::to_string)
            }
            _ => None,
        })
        .collect();
    assert!(updated_ids.contains(&other.id) && updated_ids.contains(&primary));
    assert!(events.iter().any(|e| matches!(
        e,
        SystemEvent::SessionMetadataChanged { workspace_id: Some(w), .. } if *w == other.id
    )));
}
