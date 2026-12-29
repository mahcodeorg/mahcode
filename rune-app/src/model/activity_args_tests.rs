//! Unit tests for JSON-string args, `mcp__server__` prefixes, `summarize_tool_args`,
//! `running_tools_from_messages`, and background subagents/processes.

use serde_json::json;

use super::activity::{
    ActivityKind, ActivitySource, BackgroundProcess, BackgroundSubagent, RunningTool, command_of,
    derive_activity, display_name, strip_mcp_prefix, summarize_tool_args,
};
use super::activity_args::{pretty_json, running_tools_from_messages};
use super::types::{Message, Role, ToolCall};

#[test]
fn strips_mcp_server_prefix() {
    assert_eq!(
        strip_mcp_prefix("mcp__github__search_issues"),
        "search_issues"
    );
    assert_eq!(display_name("mcp__github__search_issues"), "Search_issues");
    assert_eq!(display_name("mcp__shell__exec_command"), "command");
    assert_eq!(strip_mcp_prefix("plain_tool"), "plain_tool");
}

#[test]
fn parses_json_string_arguments_for_label_and_details() {
    let tool = RunningTool {
        call_id: "c1".into(),
        name: "mcp__shell__exec_command".into(),
        args: json!("{\"command\":\"cargo   test --lib\"}"),
        started_at_ms: Some(1_000),
        is_subagent: false,
        subagent_name: None,
    };
    assert_eq!(command_of(&tool).as_deref(), Some("cargo   test --lib"));
    let src = ActivitySource {
        running: true,
        running_tools: &[tool],
        ..Default::default()
    };
    let act = derive_activity(&src, 2_000).unwrap();
    assert_eq!(act.kind, ActivityKind::Tool);
    assert_eq!(act.label, "Running command");
    assert_eq!(act.detail.as_deref(), Some("cargo test --lib"));
    assert!(pretty_json(&json!("{\"a\":1}")).contains("\n  \"a\": 1"));
}

#[test]
fn summarize_tool_args_falls_back_through_keys_then_string_then_json() {
    assert_eq!(
        summarize_tool_args(&json!({"description": "Scan garden sensors"}), 96),
        "Scan garden sensors"
    );
    assert_eq!(
        summarize_tool_args(&json!({"custom_note": "Check greenhouse vents"}), 96),
        "Check greenhouse vents"
    );
    assert_eq!(
        summarize_tool_args(&json!({"count": 42, "ok": true}), 96),
        "{\"count\":42,\"ok\":true}"
    );
    assert_eq!(
        summarize_tool_args(&json!("{\"path\":\"src/main.rs\"}"), 96),
        "src/main.rs"
    );
}

#[test]
fn running_tools_from_messages_keeps_current_and_steered_calls() {
    let messages = vec![
        Message {
            id: "u1".into(),
            role: Role::User,
            content: "First task".into(),
            ..Default::default()
        },
        Message {
            id: "a1".into(),
            role: Role::Assistant,
            created_at: "2026-03-01T10:00:00Z".into(),
            tool_calls: vec![
                ToolCall {
                    id: "done-old".into(),
                    tool_name: "shell".into(),
                    arguments: json!({"command": "echo done"}),
                    result: Some("done".into()),
                    ..Default::default()
                },
                ToolCall {
                    id: "steered-open".into(),
                    tool_name: "shell".into(),
                    arguments: json!({"command": "sleep 60"}),
                    result: None,
                    ..Default::default()
                },
            ],
            ..Default::default()
        },
        Message {
            id: "u2".into(),
            role: Role::User,
            content: "Steered follow-up".into(),
            ..Default::default()
        },
        Message {
            id: "a2".into(),
            role: Role::Assistant,
            created_at: "2026-03-01T10:00:10Z".into(),
            tool_calls: vec![ToolCall {
                id: "current-open".into(),
                tool_name: "read".into(),
                arguments: json!({"path": "README.md"}),
                result: None,
                ..Default::default()
            }],
            ..Default::default()
        },
    ];
    let existing = vec![RunningTool {
        call_id: "current-open".into(),
        name: "read".into(),
        args: json!({"path": "README.md"}),
        started_at_ms: Some(123_456),
        is_subagent: false,
        subagent_name: None,
    }];
    let running = running_tools_from_messages(&messages, &existing);
    let ids: Vec<_> = running.iter().map(|t| t.call_id.as_str()).collect();
    assert_eq!(ids, vec!["steered-open", "current-open"]);
    assert_eq!(running[1].started_at_ms, Some(123_456));
    assert!(running[0].started_at_ms.is_some());
}

#[test]
fn background_subagents_and_processes_match_web_precedence() {
    let subagents = vec![BackgroundSubagent {
        child_session_id: "child-1".into(),
        agent: "reviewer".into(),
        started_at_ms: Some(1_000),
    }];
    let running_src = ActivitySource {
        running: true,
        last_event_at_ms: Some(2_000),
        background_subagents: &subagents,
        ..Default::default()
    };
    let act = derive_activity(&running_src, 30_000).unwrap();
    assert_eq!(act.kind, ActivityKind::Subagent);
    assert_eq!(act.label, "Waiting for subagent reviewer");

    let processes = vec![BackgroundProcess {
        id: "bp_1".into(),
        command: "npm   run dev".into(),
        started_at_ms: Some(5_000),
        tool_call_id: None,
        detached: false,
    }];
    let idle_src = ActivitySource {
        running: false,
        background_processes: &processes,
        ..Default::default()
    };
    let act_idle = derive_activity(&idle_src, 10_000).unwrap();
    assert_eq!(act_idle.kind, ActivityKind::Background);
    assert_eq!(act_idle.label, "Waiting on 1 background process");
    assert_eq!(act_idle.detail.as_deref(), Some("npm run dev"));
}

#[test]
fn background_process_waiting_vs_detached_and_quiet_threshold() {
    let p1 = BackgroundProcess {
        id: "bp_1".into(),
        command: "cargo test".into(),
        started_at_ms: Some(10_000),
        tool_call_id: Some("c1".into()),
        detached: false,
    };
    let p2 = BackgroundProcess {
        id: "bp_2".into(),
        command: "cargo check".into(),
        started_at_ms: Some(4_000),
        tool_call_id: Some("c2".into()),
        detached: false,
    };
    let detached = BackgroundProcess {
        id: "bp_d".into(),
        command: "tail -f app.log".into(),
        started_at_ms: Some(1_000),
        tool_call_id: Some("c3".into()),
        detached: true,
    };

    // 1 and 2 non-detached processes while idle; earliest start among counted, newest command.
    let one = [p1.clone()];
    let act = derive_activity(
        &ActivitySource {
            running: false,
            background_processes: &one,
            ..Default::default()
        },
        15_000,
    )
    .unwrap();
    assert_eq!(act.label, "Waiting on 1 background process");
    assert_eq!(act.since_ms, Some(10_000));
    assert_eq!(act.detail.as_deref(), Some("cargo test"));

    let two = [p1.clone(), p2.clone()];
    let act = derive_activity(
        &ActivitySource {
            running: false,
            background_processes: &two,
            ..Default::default()
        },
        15_000,
    )
    .unwrap();
    assert_eq!(act.label, "Waiting on 2 background processes");
    assert_eq!(act.since_ms, Some(4_000));
    assert_eq!(act.detail.as_deref(), Some("cargo test"));

    // Only detached: idle keeps the old "running" words; running turn stays Working.
    let only_detached = [detached.clone()];
    let act_idle = derive_activity(
        &ActivitySource {
            running: false,
            background_processes: &only_detached,
            ..Default::default()
        },
        15_000,
    )
    .unwrap();
    assert_eq!(act_idle.label, "1 background process running");
    assert_eq!(act_idle.since_ms, Some(1_000));
    let act_run = derive_activity(
        &ActivitySource {
            running: true,
            last_event_at_ms: Some(10_000),
            background_processes: &only_detached,
            ..Default::default()
        },
        15_000,
    )
    .unwrap();
    assert_eq!(act_run.kind, ActivityKind::Working);

    // Mixed: only non-detached counted for label, detail, and earliest start.
    let mixed = [detached.clone(), p1.clone(), p2.clone()];
    let act_mixed = derive_activity(
        &ActivitySource {
            running: false,
            background_processes: &mixed,
            ..Default::default()
        },
        15_000,
    )
    .unwrap();
    assert_eq!(act_mixed.label, "Waiting on 2 background processes");
    assert_eq!(act_mixed.since_ms, Some(4_000));
    assert_eq!(act_mixed.detail.as_deref(), Some("cargo test"));

    // Running turn: 2.9 s stays Working, 3.0 s switches to Waiting on.
    let at_2900 = derive_activity(
        &ActivitySource {
            running: true,
            last_event_at_ms: Some(10_000),
            background_processes: &one,
            ..Default::default()
        },
        12_900,
    )
    .unwrap();
    assert_eq!(at_2900.kind, ActivityKind::Working);

    let at_3000 = derive_activity(
        &ActivitySource {
            running: true,
            last_event_at_ms: Some(10_000),
            background_processes: &one,
            ..Default::default()
        },
        13_000,
    )
    .unwrap();
    assert_eq!(at_3000.kind, ActivityKind::Background);
    assert_eq!(at_3000.label, "Waiting on 1 background process");

    // A running tool wins even past 3 s.
    let tool = RunningTool {
        call_id: "t1".into(),
        name: "shell".into(),
        args: json!({"command": "ls"}),
        started_at_ms: Some(10_000),
        is_subagent: false,
        subagent_name: None,
    };
    let tool_wins = derive_activity(
        &ActivitySource {
            running: true,
            last_event_at_ms: Some(10_000),
            running_tools: &[tool],
            background_processes: &one,
            ..Default::default()
        },
        20_000,
    )
    .unwrap();
    assert_eq!(tool_wins.kind, ActivityKind::Tool);
}
