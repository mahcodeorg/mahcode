//! Internal session metadata tests for display-name handling.

use super::{AgentProfile, build_child_session, resolve_display_name};
use mahcode_core::SessionId;

#[path = "subagent_control_tests.rs"]
mod control_tests;

fn profile() -> AgentProfile {
    AgentProfile {
        name: "rust-coder".to_string(),
        description: "Writes Rust code".to_string(),
        model: None,
        mode: None,
        tools: None,
        disallowed_tools: None,
        system_prompt: "The canonical coding persona".to_string(),
    }
}

#[test]
fn display_name_sets_session_title_without_changing_profile_identity_or_persona() {
    let profile = profile();
    let display_name = resolve_display_name(Some("Todo List Builder"), &profile.name);
    let session = build_child_session(&profile, &display_name, SessionId::new());

    assert_eq!(session.title.as_deref(), Some("Todo List Builder"));
    assert_eq!(session.agent, "rust-coder");
    assert_eq!(profile.system_prompt, "The canonical coding persona");
}

#[test]
fn missing_blank_or_control_only_display_name_uses_profile_name() {
    let profile = profile();

    for requested in [None, Some("  \t\n "), Some("\u{1b}\u{7f}")] {
        assert_eq!(resolve_display_name(requested, &profile.name), "rust-coder");
    }
}
