use serde_json::json;

use super::tool_label::{ToolLineIcon, run_sentence, tool_line_label};
use super::types::ToolCall;

fn call(name: &str, args: serde_json::Value, result: Option<&str>, is_error: bool) -> ToolCall {
    ToolCall {
        id: "c1".to_owned(),
        tool_name: name.to_owned(),
        arguments: args,
        result: result.map(str::to_owned),
        is_error,
        duration_ms: None,
        child_session_id: None,
        child_status: None,
    }
}

#[test]
fn read_uses_short_path_and_read_icon() {
    let c = call(
        "read_file",
        json!({ "Path": "/Users/me/work/proj/src/lib/main.rs" }),
        Some("fn main() {}"),
        false,
    );
    let label = tool_line_label(&c, false);
    assert_eq!(label.verb, "Read");
    assert_eq!(label.target, "…/src/lib/main.rs");
    assert_eq!(label.icon, ToolLineIcon::Read);
    assert!(label.mono);
}

#[test]
fn shell_with_multiple_lines_uses_first_line_only() {
    let c = call(
        "run_command",
        json!({ "CommandLine": "cargo test --workspace\necho done\necho more" }),
        Some("ok"),
        false,
    );
    let label = tool_line_label(&c, false);
    assert_eq!(label.verb, "Ran");
    assert_eq!(label.target, "cargo test --workspace");
    assert_eq!(label.icon, ToolLineIcon::Shell);
    assert!(label.mono);
}

#[test]
fn grep_with_path_formats_pattern_in_short_path() {
    let c = call(
        "grep_search",
        json!({ "Query": "QuietToolRow", "SearchPath": "/a/b/c/d/src/ui" }),
        Some("hit"),
        false,
    );
    let label = tool_line_label(&c, false);
    assert_eq!(label.verb, "Searched");
    assert_eq!(label.target, "QuietToolRow in …/d/src/ui");
    assert_eq!(label.icon, ToolLineIcon::Search);
    assert!(label.mono);
}

#[test]
fn mcp_tools_handle_prefix_and_call_mcp_tool() {
    let prefixed = call("mcp__github__list_issues", json!({}), Some("[]"), false);
    let l1 = tool_line_label(&prefixed, false);
    assert_eq!(l1.verb, "Ran");
    assert_eq!(l1.target, "github/list_issues");
    assert_eq!(l1.icon, ToolLineIcon::Mcp);
    assert!(l1.mono);

    let wrapped = call(
        "call_mcp_tool",
        json!({ "ServerName": "docs", "ToolName": "search" }),
        Some("ok"),
        false,
    );
    let l2 = tool_line_label(&wrapped, false);
    assert_eq!(l2.verb, "Ran");
    assert_eq!(l2.target, "docs/search");
    assert_eq!(l2.icon, ToolLineIcon::Mcp);
    assert!(l2.mono);
}

#[test]
fn unknown_tool_uses_raw_name_and_summary() {
    let c = call(
        "custom_widget",
        json!({ "name": "alpha" }),
        Some("ok"),
        false,
    );
    let label = tool_line_label(&c, false);
    assert_eq!(label.verb, "custom_widget");
    assert_eq!(label.target, "alpha");
    assert_eq!(label.icon, ToolLineIcon::Other);
    assert!(!label.mono);
}

#[test]
fn running_and_failed_pick_phase_verbs() {
    let running = call("read", json!({ "path": "a.rs" }), None, false);
    let lr = tool_line_label(&running, true);
    assert_eq!(lr.verb, "Reading");
    assert_eq!(lr.target, "a.rs");

    let failed = call("shell", json!({ "command": "false" }), Some("exit 1"), true);
    let lf = tool_line_label(&failed, false);
    assert_eq!(lf.verb, "Couldn't run");
    assert_eq!(lf.target, "false");
    assert_eq!(lf.icon, ToolLineIcon::Shell);
}

#[test]
fn run_sentence_formats_commands_mixed_running_and_failed() {
    let seven: Vec<_> = (0..7)
        .map(|_| {
            (
                call("shell", json!({ "command": "ls" }), Some("ok"), false),
                false,
            )
        })
        .collect();
    assert_eq!(run_sentence(&seven), "Ran 7 commands");

    let mixed = vec![
        (
            call("read", json!({ "path": "a.rs" }), Some("a"), false),
            false,
        ),
        (
            call("read", json!({ "path": "b.rs" }), Some("b"), false),
            false,
        ),
        (
            call(
                "shell",
                json!({ "command": "cargo test" }),
                Some("ok"),
                false,
            ),
            false,
        ),
    ];
    assert_eq!(run_sentence(&mixed), "Read 2 files, ran 1 command");

    let running = vec![
        (
            call("read", json!({ "path": "a.rs" }), Some("a"), false),
            false,
        ),
        (
            call("shell", json!({ "command": "sleep 1" }), None, false),
            true,
        ),
    ];
    assert_eq!(run_sentence(&running), "Running 1 command…");

    let failed = vec![
        (
            call("shell", json!({ "command": "ls" }), Some("ok"), false),
            false,
        ),
        (
            call("shell", json!({ "command": "false" }), Some("err"), true),
            false,
        ),
    ];
    assert_eq!(run_sentence(&failed), "Ran 2 commands");
}
