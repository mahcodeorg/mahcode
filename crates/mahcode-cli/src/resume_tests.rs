//! Tests for the session resume command and exit hint.

use mahcode_core::SessionId;

use super::*;

#[test]
fn resume_command_for_local_daemon() {
    let id = SessionId::new();
    assert_eq!(
        resume_command("mac", None, id),
        ["mac", "tui", "--session", &id.to_string()]
    );
}

#[test]
fn resume_command_keeps_remote_address() {
    let id = SessionId::new();
    assert_eq!(
        resume_command("mahcode", Some("http://10.0.0.5:4040"), id),
        ["mahcode", "tui", "--address", "http://10.0.0.5:4040", "--session", &id.to_string()]
    );
}

#[test]
fn resume_hint_is_a_copyable_command() {
    let id = SessionId::new();
    assert_eq!(
        resume_hint("mac", None, id),
        format!("Resume this session with: mac tui --session {id}")
    );
}
