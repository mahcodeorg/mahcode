//! Tests for refreshing session metadata and status from the daemon.

use super::*;
use mahcode_core::{SessionId, SessionStatus, SystemEvent};
use mahcode_tui::WsServerMessage;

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
