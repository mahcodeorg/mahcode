//! Tests for permission request routing and explicit TUI decisions.

use super::app_tests::{enter, esc, ws_sender};
use super::*;
use crate::{PermissionPromptState, TuiModal};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use mahcode_core::{PermissionCapability, PermissionDecision, SessionId};
use std::path::PathBuf;

fn permission_request(
    session_id: SessionId,
    prompt_session_id: SessionId,
) -> WsServerMessage {
    WsServerMessage::PermissionRequested {
        request_id: "permission-17".into(),
        session_id,
        prompt_session_id,
        message_id: mahcode_core::MessageId::new(),
        call_id: "call-2".into(),
        tool_name: "read".into(),
        canonical_target: PathBuf::from("/outside/private.txt"),
        suggested_directory: PathBuf::from("/outside"),
        capability: PermissionCapability::Read,
        detail: None,
    }
}

#[test]
fn permission_request_from_child_routes_to_parent_and_exposes_only_safe_fields() {
    let mut app = App::new();
    let parent = SessionId::new();
    let child = SessionId::new();
    app.active_session_id = Some(parent);

    app.handle_server_message(permission_request(child, parent), &ws_sender());

    let Some(TuiModal::Permission(prompt)) = &app.active_modal else {
        panic!("permission modal should open for its parent conversation");
    };
    assert_eq!(prompt.session_id, child);
    assert_eq!(prompt.prompt_session_id, parent);
    assert_eq!(prompt.request_id, "permission-17");
    assert_eq!(prompt.tool_name, "read");
    assert_eq!(prompt.canonical_target, "/outside/private.txt");
    assert_eq!(prompt.suggested_directory, "/outside");
    assert_eq!(prompt.capability, PermissionCapability::Read);
    assert_eq!(prompt.decision(), PermissionDecision::Deny);
}

#[test]
fn permission_prompt_ignores_requests_for_another_parent_session() {
    let mut app = App::new();
    app.active_session_id = Some(SessionId::new());
    app.handle_server_message(
        permission_request(SessionId::new(), SessionId::new()),
        &ws_sender(),
    );
    assert!(app.active_modal.is_none());
}

#[test]
fn permission_prompt_opens_when_active_session_is_child() {
    let mut app = App::new();
    let parent = SessionId::new();
    let child = SessionId::new();
    app.active_session_id = Some(child);

    app.handle_server_message(permission_request(child, parent), &ws_sender());

    let Some(TuiModal::Permission(prompt)) = &app.active_modal else {
        panic!("permission modal should open when active session is the child");
    };
    assert_eq!(prompt.session_id, child);
    assert_eq!(prompt.prompt_session_id, parent);
}

#[test]
fn permission_prompt_submits_selected_scope_with_child_session_id() {
    let mut app = App::new();
    let parent = SessionId::new();
    let child = SessionId::new();
    app.active_session_id = Some(parent);
    app.active_modal = Some(TuiModal::Permission(PermissionPromptState::new(
        child,
        parent,
        "permission-17",
        "read",
        "/outside/private.txt",
        "/outside",
        PermissionCapability::Read,
    )));

    // The initial focus is Deny; one Up selects the directory-scoped grant.
    app.handle_key_event(
        KeyEvent::new(KeyCode::Up, KeyModifiers::NONE),
        &ws_sender(),
    );
    app.handle_key_event(enter(), &ws_sender());

    assert!(app.active_modal.is_none());
    assert_eq!(
        app.take_pending_permission_answer(),
        Some((child, "permission-17".into(), PermissionDecision::AllowDirectory))
    );
}

#[test]
fn permission_prompt_escape_submits_deny() {
    let mut app = App::new();
    let session_id = SessionId::new();
    let prompt_session_id = SessionId::new();
    app.active_modal = Some(TuiModal::Permission(PermissionPromptState::new(
        session_id,
        prompt_session_id,
        "permission-18",
        "write",
        "/outside/data.json",
        "/outside",
        PermissionCapability::Write,
    )));

    app.handle_key_event(esc(), &ws_sender());

    assert_eq!(
        app.take_pending_permission_answer(),
        Some((session_id, "permission-18".into(), PermissionDecision::Deny))
    );
}

#[test]
fn automation_prompt_offers_only_approve_once_or_deny_and_shows_detail() {
    let id = SessionId::new();
    let mut prompt = PermissionPromptState::new(
        id,
        id,
        "r1",
        "automations",
        "create automation \"Digest\"",
        "/project",
        PermissionCapability::Automation,
    )
    .with_detail(Some("Create automation\nName: Digest\nPrompt:\nDigest the inbox".into()));
    assert_eq!(prompt.decision(), PermissionDecision::Deny, "defaults to deny");
    prompt.move_focus(-1);
    assert_eq!(prompt.decision(), PermissionDecision::AllowOnce);
    prompt.move_focus(1);
    assert_eq!(prompt.decision(), PermissionDecision::Deny, "never allow-directory");
    assert_eq!(prompt.lines_before_focus(), 4 + 4 + 1);
}
