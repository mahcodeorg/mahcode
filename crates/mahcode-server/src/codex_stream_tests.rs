//! Tests for the Codex CLI `exec --json` parser.

use super::*;

#[test]
fn thread_started_reports_conversation_id() {
    let events = parse_codex_line(r#"{"type":"thread.started","thread_id":"01a1f33f-1ad6-70c2-a368-0f9ddf0b88e5"}"#);
    assert_eq!(
        events,
        [ExternalEngineEvent::Init { conversation_id: Some("01a1f33f-1ad6-70c2-a368-0f9ddf0b88e5".into()) }]
    );
}

#[test]
fn command_execution_becomes_bash_call() {
    let started = parse_codex_line(
        r#"{"type":"item.started","item":{"id":"item_0","type":"command_execution","command":"/opt/homebrew/bin/zsh -lc 'cat a.txt'","aggregated_output":"","exit_code":null,"status":"in_progress"}}"#,
    );
    assert_eq!(
        started,
        [ExternalEngineEvent::CallStarted {
            call_id: "item_0".into(),
            tool_name: "Bash".into(),
            parameters: json!({ "command": "cat a.txt" }),
            scope: None,
        }]
    );

    let completed = parse_codex_line(
        r#"{"type":"item.completed","item":{"id":"item_0","type":"command_execution","command":"/bin/zsh -lc 'false'","aggregated_output":"boom\n","exit_code":1,"status":"failed"}}"#,
    );
    assert_eq!(completed.len(), 2);
    assert_eq!(
        completed[1],
        ExternalEngineEvent::CallFinished { call_id: "item_0".into(), output: "boom\n".into(), is_error: true, scope: None }
    );
}

#[test]
fn text_items_arrive_on_completion() {
    assert!(parse_codex_line(r#"{"type":"item.started","item":{"id":"item_1","type":"agent_message","text":""}}"#).is_empty());
    assert_eq!(
        parse_codex_line(r#"{"type":"item.completed","item":{"id":"item_1","type":"agent_message","text":"done"}}"#),
        [ExternalEngineEvent::ContentDelta { delta: "done".into() }]
    );
    assert_eq!(
        parse_codex_line(r#"{"type":"item.completed","item":{"id":"item_2","type":"reasoning","text":"**Plan**"}}"#),
        [ExternalEngineEvent::ThinkingDelta { delta: "**Plan**".into() }]
    );
}

#[test]
fn file_change_mcp_and_todo_items() {
    let change = parse_codex_line(
        r#"{"type":"item.completed","item":{"id":"item_3","type":"file_change","changes":[{"path":"src/a.rs","kind":"update"}],"status":"completed"}}"#,
    );
    assert!(matches!(&change[0], ExternalEngineEvent::CallStarted { tool_name, .. } if tool_name == "apply_patch"));
    assert_eq!(
        change[1],
        ExternalEngineEvent::CallFinished { call_id: "item_3".into(), output: "update src/a.rs".into(), is_error: false, scope: None }
    );

    let mcp = parse_codex_line(
        r#"{"type":"item.completed","item":{"id":"item_4","type":"mcp_tool_call","server":"docs","tool":"search","arguments":{"q":"x"},"result":{"content":[{"type":"text","text":"hit"}]},"error":null,"status":"completed"}}"#,
    );
    assert!(matches!(&mcp[0], ExternalEngineEvent::CallStarted { tool_name, parameters, .. }
        if tool_name == "mcp__docs__search" && parameters == &json!({ "q": "x" })));
    assert!(matches!(&mcp[1], ExternalEngineEvent::CallFinished { output, is_error: false, .. } if output == "hit"));

    let todo = parse_codex_line(
        r#"{"type":"item.started","item":{"id":"item_5","type":"todo_list","items":[{"text":"a","completed":true},{"text":"b","completed":false}]}}"#,
    );
    assert_eq!(
        todo,
        [ExternalEngineEvent::CallStarted {
            call_id: "item_5".into(),
            tool_name: "TodoWrite".into(),
            parameters: json!({ "todos": [
                { "content": "a", "status": "completed" },
                { "content": "b", "status": "pending" },
            ] }),
            scope: None,
        }]
    );
}

#[test]
fn turn_completion_and_failure() {
    let done = parse_codex_line(
        r#"{"type":"turn.completed","usage":{"input_tokens":38935,"cached_input_tokens":31616,"cache_write_input_tokens":0,"output_tokens":65,"reasoning_output_tokens":17}}"#,
    );
    let ExternalEngineEvent::Result { status, usage: Some(usage), .. } = &done[0] else {
        panic!("expected result: {done:?}");
    };
    assert_eq!(status, "SUCCESS");
    assert_eq!((usage.input_tokens, usage.cache_read_tokens, usage.output_tokens, usage.reasoning_tokens), (38935, 31616, 65, 17));

    let failed = parse_codex_line(r#"{"type":"turn.failed","error":{"message":"usage limit reached"}}"#);
    assert!(matches!(&failed[0], ExternalEngineEvent::Result { status, response, .. }
        if status == "ERROR" && response.contains("usage limit reached")));
}

#[test]
fn unwraps_login_shell_wrapper() {
    assert_eq!(unwrap_shell_command("/bin/zsh -lc 'ls -la'"), "ls -la");
    assert_eq!(unwrap_shell_command(r#"bash -lc "echo hi""#), "echo hi");
    assert_eq!(unwrap_shell_command(r"/bin/zsh -lc 'echo '\''x'\'''"), "echo 'x'");
    assert_eq!(unwrap_shell_command("cargo test"), "cargo test");
}

#[test]
fn ignores_noise() {
    assert!(parse_codex_line("not json").is_empty());
    assert!(parse_codex_line(r#"{"type":"turn.started"}"#).is_empty());
}

// Collab (multi-agent) lines: JSONL serialization of the items asserted in
// openai/codex `codex-rs/exec/tests/event_processor_with_json_output.rs`
// (`collab_spawn_begin_and_end_emit_item_events`, main @ 9f2b874), with
// UUID thread ids like real `ThreadId`s; wait/close follow the shapes built
// in `codex-rs/app-server-protocol/src/protocol/event_mapping.rs`.
const CHILD: &str = "019a6b1e-2f3c-7d4e-8a9b-0c1d2e3f4a5b";

#[test]
fn collab_spawn_becomes_agent_card_then_child() {
    let started = parse_codex_line(
        r#"{"type":"item.started","item":{"id":"item_0","type":"collab_tool_call","tool":"spawn_agent","sender_thread_id":"thread-parent","receiver_thread_ids":[],"prompt":"draft a plan","agents_states":{},"status":"in_progress"}}"#,
    );
    assert_eq!(
        started,
        [ExternalEngineEvent::CallStarted {
            call_id: "item_0".into(),
            tool_name: "Agent".into(),
            parameters: json!({ "description": "draft a plan", "prompt": "draft a plan" }),
            scope: None,
        }]
    );

    let completed = parse_codex_line(&format!(
        r#"{{"type":"item.completed","item":{{"id":"item_0","type":"collab_tool_call","tool":"spawn_agent","sender_thread_id":"thread-parent","receiver_thread_ids":["{CHILD}"],"prompt":"draft a plan","agents_states":{{"{CHILD}":{{"status":"running","message":null}}}},"status":"completed"}}}}"#
    ));
    assert_eq!(completed.len(), 3);
    assert_eq!(
        completed[1],
        ExternalEngineEvent::CodexAgentSpawned {
            call_id: "item_0".into(),
            thread_ids: vec![CHILD.into()],
            prompt: Some("draft a plan".into()),
            output: format!("Spawned Codex agent {CHILD}"),
            is_error: false,
        }
    );
    assert_eq!(
        completed[2],
        ExternalEngineEvent::CodexAgentsUpdated {
            states: vec![crate::external_stream::CodexAgentState { thread_id: CHILD.into(), status: "running".into(), message: None }],
            closed: false,
        }
    );
}

#[test]
fn failed_collab_spawn_has_no_child() {
    let events = parse_codex_line(
        r#"{"type":"item.completed","item":{"id":"item_1","type":"collab_tool_call","tool":"spawn_agent","sender_thread_id":"p","receiver_thread_ids":[],"prompt":"x","agents_states":{},"status":"failed"}}"#,
    );
    assert!(matches!(&events[1], ExternalEngineEvent::CodexAgentSpawned { thread_ids, is_error: true, .. } if thread_ids.is_empty()));
    assert_eq!(events.len(), 2, "no states to apply");
}

#[test]
fn collab_wait_reports_final_messages() {
    let events = parse_codex_line(&format!(
        r#"{{"type":"item.completed","item":{{"id":"item_2","type":"collab_tool_call","tool":"wait","sender_thread_id":"p","receiver_thread_ids":["{CHILD}"],"prompt":null,"agents_states":{{"{CHILD}":{{"status":"completed","message":"PLAN READY"}}}},"status":"completed"}}}}"#
    ));
    assert!(matches!(&events[0], ExternalEngineEvent::CallStarted { tool_name, parameters, .. }
        if tool_name == "wait" && parameters == &json!({ "receiver_thread_ids": [CHILD] })));
    assert_eq!(
        events[1],
        ExternalEngineEvent::CallFinished {
            call_id: "item_2".into(),
            output: format!("{CHILD}: completed\nPLAN READY"),
            is_error: false,
            scope: None,
        }
    );
    assert_eq!(
        events[2],
        ExternalEngineEvent::CodexAgentsUpdated {
            states: vec![crate::external_stream::CodexAgentState {
                thread_id: CHILD.into(),
                status: "completed".into(),
                message: Some("PLAN READY".into()),
            }],
            closed: false,
        }
    );
}

#[test]
fn collab_close_and_send_input_keep_codex_names() {
    let close = parse_codex_line(&format!(
        r#"{{"type":"item.completed","item":{{"id":"item_3","type":"collab_tool_call","tool":"close_agent","sender_thread_id":"p","receiver_thread_ids":["{CHILD}"],"prompt":null,"agents_states":{{"{CHILD}":{{"status":"running","message":null}}}},"status":"completed"}}}}"#
    ));
    assert!(matches!(&close[0], ExternalEngineEvent::CallStarted { tool_name, .. } if tool_name == "close_agent"));
    assert!(matches!(&close[2], ExternalEngineEvent::CodexAgentsUpdated { closed: true, .. }));

    let send = parse_codex_line(&format!(
        r#"{{"type":"item.started","item":{{"id":"item_4","type":"collab_tool_call","tool":"send_input","sender_thread_id":"p","receiver_thread_ids":["{CHILD}"],"prompt":"also add tests","agents_states":{{}},"status":"in_progress"}}}}"#
    ));
    assert_eq!(
        send,
        [ExternalEngineEvent::CallStarted {
            call_id: "item_4".into(),
            tool_name: "send_input".into(),
            parameters: json!({ "receiver_thread_ids": [CHILD], "prompt": "also add tests" }),
            scope: None,
        }]
    );
}
