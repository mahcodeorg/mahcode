//! Tests for refreshing session metadata and status from the daemon.

use super::*;
use mahcode_core::{SessionId, SessionStatus, SystemEvent};
use mahcode_tui::WsServerMessage;

fn apply_refresh(
    app: &mut App,
    sessions: Vec<SessionSummary>,
    snapshot: &CatalogStatusSnapshot,
    revision: u64,
) {
    apply_refresh_with(app, sessions, snapshot, revision, |_, _| {});
}

fn summary(status: &str) -> SessionSummary {
    SessionSummary {
        id: SessionId::new(),
        title: "session".into(),
        project: "/work/project".into(),
        status: status.into(),
    }
}

#[test]
fn status_refresh_replaces_stale_running_state_with_daemon_state() {
    let mut app = App::new();
    let mut previous = summary("running");
    app.active_session_id = Some(previous.id);
    app.is_running = true;
    app.available_sessions.push(previous.clone());
    let snapshot = status_snapshot(&app, 0);
    previous.status = "faulted".into();

    apply_refresh(&mut app, vec![previous.clone()], &snapshot, 0);

    assert!(!app.is_running);
    assert_eq!(app.available_sessions, vec![previous]);
}

#[test]
fn catalog_running_status_is_not_a_locally_started_turn() {
    let mut app = App::new();
    let active = summary("running");
    app.active_session_id = Some(active.id);
    let snapshot = status_snapshot(&app, 0);
    apply_refresh(&mut app, vec![active], &snapshot, 0);
    assert!(app.is_running);
    assert!(!app.has_local_parent_turn());
}

#[test]
fn status_refresh_preserves_sidebar_browsing_selection() {
    let mut app = App::new();
    let active = summary("running");
    let selected = summary("idle");
    app.active_session_id = Some(active.id);
    app.sidebar_selected_session = Some(selected.id);
    let snapshot = status_snapshot(&app, 0);

    apply_refresh(
        &mut app,
        vec![active.clone(), selected.clone()],
        &snapshot,
        0,
    );

    assert_eq!(app.sidebar_selected_session, Some(selected.id));
    assert_eq!(app.active_session_id, Some(active.id));
}

#[test]
fn status_refresh_does_not_overwrite_websocket_updates_received_in_flight() {
    let mut app = App::new();
    let previous = summary("idle");
    app.active_session_id = Some(previous.id);
    app.available_sessions.push(previous.clone());
    let snapshot = status_snapshot(&app, 0);

    let mut live = previous.clone();
    live.status = "running".into();
    app.available_sessions[0] = live.clone();
    app.is_running = true;

    apply_refresh(&mut app, vec![previous], &snapshot, 1);

    assert_eq!(app.available_sessions, vec![live]);
    assert!(app.is_running);
}

#[test]
fn status_revision_preserves_running_after_idle_running_aba_cycle() {
    let mut app = App::new();
    let initial = summary("running");
    app.active_session_id = Some(initial.id);
    app.is_running = true;
    app.available_sessions.push(initial.clone());
    let snapshot = status_snapshot(&app, 40);

    // A completes and queued B starts while the catalog request is in flight.
    app.available_sessions[0].status = "idle".into();
    app.is_running = false;
    app.available_sessions[0].status = "running".into();
    app.is_running = true;

    // The response sampled A's Idle state. Both current values match the
    // request snapshot again, so only the event revision detects the ABA.
    let mut response = initial.clone();
    response.status = "idle".into();
    apply_refresh(&mut app, vec![response], &snapshot, 42);

    assert_eq!(app.available_sessions[0].status, "running");
    assert!(app.is_running);
}

#[test]
fn catalog_refresh_is_requested_for_session_create_and_rename() {
    use mahcode_core::SystemEvent;
    use mahcode_tui::WsServerMessage;

    let session_id = SessionId::new();
    assert!(should_refresh(&WsServerMessage::Event(
        SystemEvent::SessionCreated { session_id }
    )));
    assert!(should_refresh(&WsServerMessage::Event(
        SystemEvent::SessionRenamed {
            session_id,
            title: "renamed".into(),
        }
    )));
    assert!(should_refresh(&WsServerMessage::Event(
        SystemEvent::SessionMetadataChanged {
            session_id,
            pinned_at: None,
            archived_at: Some(chrono::Utc::now()),
            workspace_id: None,
        }
    )));
    assert!(should_refresh(&WsServerMessage::Event(
        SystemEvent::SessionDeleted { session_id }
    )));
}

#[test]
fn status_event_advances_revision_without_triggering_metadata_refresh() {
    let mut revision = 10;
    let refresh_metadata = observe_message(
        &mut revision,
        &WsServerMessage::Event(SystemEvent::SessionStatusChanged {
            session_id: SessionId::new(),
            status: SessionStatus::Idle,
        }),
    );

    assert_eq!(revision, 11);
    assert!(!refresh_metadata);
}

#[test]
fn newly_created_active_session_is_selected_when_catalog_arrives() {
    let mut app = App::new();
    let old = summary("idle");
    let active = summary("idle");
    let mut other = summary("idle");
    other.project = "/work/another-project".into();
    app.active_session_id = Some(active.id);
    app.sidebar_selected_session = Some(active.id);
    app.available_sessions.push(old.clone());
    let snapshot = status_snapshot(&app, 0);
    let incoming = vec![old, other, active.clone()];

    assert_eq!(
        newly_cataloged_active(&app, &incoming).unwrap().id,
        active.id
    );
    let mut saved = Vec::new();
    apply_refresh_with(&mut app, incoming.clone(), &snapshot, 0, |project, id| {
        saved.push((project.to_string(), id));
    });
    assert_eq!(saved, vec![(active.project.clone(), active.id)]);
    assert_eq!(app.sidebar_selected_session, Some(active.id));
    assert!(newly_cataloged_active(&app, &incoming).is_none());
}

#[tokio::test]
async fn created_event_placeholder_is_resolved_and_persisted() {
    let mut app = App::new();
    let active = summary("idle");
    app.active_session_id = Some(active.id);
    app.sidebar_selected_session = Some(active.id);
    let client = mahcode_tui::TuiWsClient::connect(mahcode_tui::WsClientConfig {
        url: "ws://127.0.0.1:9".into(),
        ..Default::default()
    })
    .await
    .unwrap();
    app.handle_server_message(
        WsServerMessage::Event(SystemEvent::SessionCreated {
            session_id: active.id,
        }),
        &client.sender(),
    );
    assert_eq!(app.available_sessions[0].project, "");
    let snapshot = status_snapshot(&app, 0);
    let mut saved = Vec::new();
    apply_refresh_with(
        &mut app,
        vec![active.clone()],
        &snapshot,
        0,
        |project, id| {
            saved.push((project.to_string(), id));
        },
    );
    assert_eq!(saved, vec![(active.project.clone(), active.id)]);
    assert_eq!(app.sidebar_selected_session, Some(active.id));
    assert!(newly_cataloged_active(&app, &[active]).is_none());
}

#[test]
fn first_catalog_reveals_restored_session_without_resetting_later_scroll() {
    let mut app = App::new();
    let mut sessions = (0..25).map(|_| summary("idle")).collect::<Vec<_>>();
    let active = sessions.pop().unwrap();
    app.active_session_id = Some(active.id);
    app.sidebar_selected_session = Some(active.id);
    sessions.push(active);
    let snapshot = status_snapshot(&app, 0);
    apply_refresh(&mut app, sessions.clone(), &snapshot, 0);
    assert!(app.sidebar_scroll > 0, "restored selection must be visible");
    app.sidebar_scroll = 0;
    let snapshot = status_snapshot(&app, 0);
    apply_refresh(&mut app, sessions, &snapshot, 0);
    assert_eq!(
        app.sidebar_scroll, 0,
        "later refresh must preserve manual scroll"
    );
}
