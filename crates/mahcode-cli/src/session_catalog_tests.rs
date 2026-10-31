//! Tests for applying session-catalog refreshes without losing live status events.

use super::*;
use mahcode_core::SessionId;

fn summary(status: &str) -> SessionSummary {
    SessionSummary {
        id: SessionId::new(),
        title: "session".into(),
        project: "/work/project".into(),
        status: status.into(),
    }
}

#[test]
fn metadata_refresh_keeps_newer_websocket_status_for_existing_sessions() {
    let mut fetched = summary("idle");
    let live = SessionSummary {
        id: fetched.id,
        status: "running".into(),
        ..summary("running")
    };
    preserve_live_statuses(std::slice::from_mut(&mut fetched), &[live]);
    assert_eq!(fetched.status, "running");
}

#[test]
fn metadata_refresh_keeps_status_for_new_sessions_from_the_catalog() {
    let fetched = summary("running");
    let mut refreshed = vec![fetched.clone()];
    preserve_live_statuses(&mut refreshed, &[]);
    assert_eq!(refreshed, vec![fetched]);
}
