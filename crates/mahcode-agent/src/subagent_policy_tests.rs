use std::collections::HashSet;

use super::effective_tool_names;
use mahcode_core::tool::ToolError;

fn tool_names(names: &[&str]) -> Vec<String> {
    names.iter().map(|name| (*name).to_string()).collect()
}

#[test]
fn claude_allowlist_maps_builtins_and_preserves_exact_mahcode_ids() {
    let available = tool_names(&["read", "shell", "question", "mcp_custom"]);
    let allow = tool_names(&["Read", "Bash", "question", "mcp_custom"]);
    let denied = tool_names(&["question"]);

    let effective = effective_tool_names(&available, Some(&allow), None, Some(&denied)).unwrap();
    assert_eq!(effective, ["read", "shell", "mcp_custom"]);
}

#[test]
fn claude_denylist_defaults_to_parent_tools_except_denied() {
    let available = tool_names(&["read", "write", "shell"]);
    let denied = tool_names(&["Write"]);

    let effective = effective_tool_names(&available, None, None, Some(&denied)).unwrap();
    assert_eq!(effective, ["read", "shell"]);
}

#[test]
fn unknown_allowlist_and_denylist_entries_fail_closed_with_actionable_errors() {
    let available = tool_names(&["read", "write"]);
    let unknown = tool_names(&["ReadFile"]);

    let error = effective_tool_names(&available, Some(&unknown), None, None).unwrap_err();
    assert!(
        matches!(error, ToolError::InvalidArguments(message) if message.contains("ReadFile") && message.contains("exact Mahcode tool ID"))
    );

    let error = effective_tool_names(&available, None, None, Some(&unknown)).unwrap_err();
    assert!(
        matches!(error, ToolError::InvalidArguments(message) if message.contains("ReadFile") && message.contains("disallowedTools"))
    );
}

#[test]
fn known_but_unavailable_claude_builtin_fails_closed() {
    let available = tool_names(&["read"]);
    let allow = tool_names(&["Bash"]);
    let error = effective_tool_names(&available, Some(&allow), None, None).unwrap_err();
    assert!(
        matches!(error, ToolError::InvalidArguments(message) if message.contains("Bash") && message.contains("shell"))
    );
}

#[test]
fn explicit_tool_argument_only_restricts_a_profile_allowlist() {
    let available = tool_names(&["read", "write", "shell"]);
    let profile_allow = tool_names(&["Read", "Write"]);
    let requested_allow = tool_names(&["Write", "Bash"]);
    let effective = effective_tool_names(
        &available,
        Some(&profile_allow),
        Some(&requested_allow),
        None,
    )
    .unwrap();
    assert_eq!(effective, ["write"]);
}

#[test]
fn profile_tool_resolution_is_case_specific_for_custom_tool_ids() {
    let available = HashSet::from(["mcp_custom".to_string()]);
    let exact = tool_names(&["mcp_custom"]);
    assert_eq!(
        super::resolve_profile_tool_names(Some(&exact), "tools", &available).unwrap(),
        Some(vec!["mcp_custom".to_string()])
    );
}

#[test]
fn shell_allowlist_brings_process_tools_but_read_only_does_not() {
    let available = tool_names(&[
        "read",
        "shell",
        "process_list",
        "process_output",
        "process_kill",
    ]);
    let allow = tool_names(&["Read", "Bash"]);
    let effective = effective_tool_names(&available, Some(&allow), None, None).unwrap();
    assert_eq!(
        effective,
        [
            "read",
            "shell",
            "process_list",
            "process_output",
            "process_kill"
        ]
    );

    let read_only = tool_names(&["Read"]);
    let effective = effective_tool_names(&available, Some(&read_only), None, None).unwrap();
    assert_eq!(effective, ["read"]);

    let denied = tool_names(&["process_kill"]);
    let effective = effective_tool_names(&available, Some(&allow), None, Some(&denied)).unwrap();
    assert_eq!(
        effective,
        ["read", "shell", "process_list", "process_output"]
    );
}

#[test]
fn retired_and_hidden_tool_names_still_resolve() {
    let available = tool_names(&[
        "read",
        "memory",
        "mcp__local-mahcode__memory_search",
        "mcp__local-mahcode__memory_remember",
        "mcp__local-mahcode__create_automation",
        "mcp__local-mahcode__create_session",
    ]);
    let allow = tool_names(&["automations", "memory", "mcp__local-mahcode__debug_inspect_session"]);
    let mut effective = effective_tool_names(&available, Some(&allow), None, None).unwrap();
    effective.sort();
    assert_eq!(
        effective,
        [
            "mcp__local-mahcode__create_automation",
            "mcp__local-mahcode__memory_remember",
            "mcp__local-mahcode__memory_search",
            "memory",
        ]
    );
    let denied = tool_names(&["automations"]);
    let effective = effective_tool_names(&available, None, None, Some(&denied)).unwrap();
    assert!(!effective.contains(&"mcp__local-mahcode__create_automation".to_string()));
    let unavailable = tool_names(&["automations"]);
    assert!(effective_tool_names(&tool_names(&["read"]), Some(&unavailable), None, None).is_err());
}
