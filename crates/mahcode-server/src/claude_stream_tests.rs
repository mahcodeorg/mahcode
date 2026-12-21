use super::*;

/// Real Claude Code 2.1.325 stream (paths sanitized): one async `Agent`
/// launch, the child's inline messages, the task notification and the
/// automatic follow-up turn.
const RECORDED: &str = include_str!("testdata/claude_subagent_stream.jsonl");
const AGENT_CALL: &str = "toolu_0196FcgDF1wJXQHs4gL6Zihv";

fn all_events() -> Vec<ExternalEngineEvent> {
    RECORDED.lines().flat_map(parse_claude_line).collect()
}

#[test]
fn recorded_stream_yields_session_id_and_agent_lifecycle() {
    let events = all_events();
    assert!(matches!(&events[0], ExternalEngineEvent::Init { conversation_id: Some(id) } if id == "3289fa83-927d-45a1-bbc7-442b46050c96"));

    let started = events
        .iter()
        .position(|e| matches!(e, ExternalEngineEvent::CallStarted { call_id, tool_name, scope: None, .. } if call_id == AGENT_CALL && tool_name == "Agent"))
        .expect("agent call started");
    let task = events
        .iter()
        .position(|e| matches!(e, ExternalEngineEvent::TaskStarted { call_id, task_id: Some(t) } if call_id == AGENT_CALL && t == "a5893d7103bacf2cb"))
        .expect("task started");
    let receipt = events
        .iter()
        .position(|e| matches!(e, ExternalEngineEvent::CallFinished { call_id, scope: None, output, .. } if call_id == AGENT_CALL && output.starts_with("Async agent launched")))
        .expect("async receipt");
    let child_text = events
        .iter()
        .position(|e| matches!(e, ExternalEngineEvent::ScopedContent { scope, delta } if scope == AGENT_CALL && delta == "BANANA"))
        .expect("child text is scoped to the agent call");
    let finished = events
        .iter()
        .position(|e| matches!(e, ExternalEngineEvent::TaskFinished { call_id, success: true, summary: Some(s), .. } if call_id == AGENT_CALL && s == "BANANA"))
        .expect("task finished with handback report");
    assert!(started < task && task < receipt && receipt < child_text && child_text < finished);

    // The child's own tool call is scoped too.
    assert!(events.iter().any(|e| matches!(e,
        ExternalEngineEvent::CallStarted { tool_name, scope: Some(scope), .. } if tool_name == "SubagentHandback" && scope == AGENT_CALL)));
    assert!(events.iter().any(|e| matches!(e,
        ExternalEngineEvent::CallFinished { scope: Some(scope), is_error: false, .. } if scope == AGENT_CALL)));
}

#[test]
fn top_level_text_comes_from_partials_only() {
    let events = all_events();
    let text: String = events
        .iter()
        .filter_map(|e| match e {
            ExternalEngineEvent::ContentDelta { delta } => Some(delta.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(
        text,
        "The subagent is still running. I'll reply with `GOT <its word>` when its completion notification arrives.GOT BANANA"
    );
    let results: Vec<_> = events
        .iter()
        .filter_map(|e| match e {
            ExternalEngineEvent::Result { response, status, usage } => Some((response.as_str(), status.as_str(), *usage)),
            _ => None,
        })
        .collect();
    assert_eq!(results.len(), 3);
    assert_eq!(results[1].0, "GOT BANANA");
    assert!(results.iter().all(|r| r.1 == "SUCCESS"));
    assert!(results[0].2.unwrap().cache_read_tokens > 0);
}

#[test]
fn errors_and_foreign_lines() {
    let failed = r#"{"type":"result","subtype":"error_during_execution","is_error":true,"result":""}"#;
    assert!(matches!(&parse_claude_line(failed)[..], [ExternalEngineEvent::Result { status, .. }] if status == "ERROR"));
    let tool_error = r#"{"type":"user","parent_tool_use_id":null,"message":{"content":[{"type":"tool_result","tool_use_id":"t1","content":"denied","is_error":true}]}}"#;
    assert!(matches!(&parse_claude_line(tool_error)[..],
        [ExternalEngineEvent::CallFinished { call_id, is_error: true, output, scope: None }] if call_id == "t1" && output == "denied"));
    assert!(parse_claude_line("not json").is_empty());
    assert!(parse_claude_line(r#"{"type":"rate_limit_event"}"#).is_empty());
    // Partials of a subagent are ignored (its complete messages are used).
    let scoped_partial = r#"{"type":"stream_event","parent_tool_use_id":"x","event":{"type":"content_block_delta","delta":{"type":"text_delta","text":"hi"}}}"#;
    assert!(parse_claude_line(scoped_partial).is_empty());
    assert!(is_claude_subagent_tool("Agent") && is_claude_subagent_tool("Task") && !is_claude_subagent_tool("Bash"));
}

#[test]
fn tool_use_block_start_reports_a_pending_call() {
    let start = r#"{"type":"stream_event","parent_tool_use_id":null,"event":{"type":"content_block_start","index":1,"content_block":{"type":"tool_use","id":"toolu_9","name":"Write","input":{}}}}"#;
    assert!(matches!(&parse_claude_line(start)[..],
        [ExternalEngineEvent::CallPending { call_id, tool_name }] if call_id == "toolu_9" && tool_name == "Write"));
    let text_start = r#"{"type":"stream_event","parent_tool_use_id":null,"event":{"type":"content_block_start","index":0,"content_block":{"type":"text","text":""}}}"#;
    assert!(parse_claude_line(text_start).is_empty());
    // A subagent's partials stay ignored.
    let scoped = start.replace(r#""parent_tool_use_id":null"#, r#""parent_tool_use_id":"x""#);
    assert!(parse_claude_line(&scoped).is_empty());
}

const RATE_LIMIT_LINE: &str = r#"{"type":"rate_limit_event","rate_limit_info":{"status":"allowed","resetsAt":1794936000,"rateLimitType":"five_hour","overageStatus":"rejected","overageDisabledReason":"org_level_disabled","isUsingOverage":false,"unifiedWindows":{"five_hour":{"utilization":0.62,"resetsAt":1794936000,"status":"allowed"},"seven_day":{"utilization":0.73,"resetsAt":1795222800,"status":"allowed"}}},"uuid":"u","session_id":"s"}"#;

#[test]
fn rate_limit_event_parses_unified_windows() {
    let events = parse_claude_line(RATE_LIMIT_LINE);
    assert_eq!(
        events,
        vec![ExternalEngineEvent::RateLimit {
            windows: vec![
                RateLimitWindow { name: "five_hour".into(), utilization: 0.62, resets_at: Some(1794936000) },
                RateLimitWindow { name: "seven_day".into(), utilization: 0.73, resets_at: Some(1795222800) },
            ],
        }]
    );
}

#[test]
fn rate_limit_event_tolerates_missing_or_odd_windows() {
    let missing = parse_claude_line(r#"{"type":"rate_limit_event","rate_limit_info":{"status":"allowed"}}"#);
    assert!(missing.is_empty());
    let odd = parse_claude_line(
        r#"{"type":"rate_limit_event","rate_limit_info":{"unifiedWindows":{"five_hour":{"utilization":"x"},"seven_day":7,"opus":{"utilization":1.5,"resetsAt":"soon"}}}}"#,
    );
    assert_eq!(
        odd,
        vec![ExternalEngineEvent::RateLimit {
            windows: vec![RateLimitWindow { name: "opus".into(), utilization: 1.0, resets_at: None }],
        }]
    );
}

#[test]
fn recorded_background_task_list_changes_are_parsed() {
    let lists: Vec<Vec<String>> = all_events()
        .into_iter()
        .filter_map(|e| match e {
            ExternalEngineEvent::BackgroundTasks { task_ids } => Some(task_ids),
            _ => None,
        })
        .collect();
    assert_eq!(lists, vec![vec!["a5893d7103bacf2cb".to_string()], Vec::new()]);
}

#[test]
fn background_task_list_without_tasks_is_ignored() {
    assert!(parse_claude_line(r#"{"type":"system","subtype":"background_tasks_changed"}"#).is_empty());
}

#[test]
fn latest_unscoped_call_sets_context_and_scoped_calls_are_ignored() {
    let call = |scope: &str, input: u64, read: u64, write: u64| {
        format!(
            r#"{{"type":"assistant","parent_tool_use_id":{scope},"message":{{"content":[],"usage":{{"input_tokens":{input},"cache_read_input_tokens":{read},"cache_creation_input_tokens":{write}}}}}}}"#
        )
    };
    let contexts = |line: String| {
        parse_claude_line(&line)
            .into_iter()
            .filter_map(|e| match e {
                ExternalEngineEvent::ContextTokens { tokens } => Some(tokens),
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    let mut seen = Vec::new();
    seen.extend(contexts(call("null", 2, 9_000, 1_000)));
    seen.extend(contexts(call("\"toolu_x\"", 5, 500_000, 0)));
    seen.extend(contexts(call("null", 8, 750_000, 3_952)));
    assert_eq!(seen, vec![10_002, 753_960]);
}

#[test]
fn result_carries_the_largest_reported_context_window() {
    let line = r#"{"type":"result","subtype":"success","result":"ok","usage":{"input_tokens":1},"modelUsage":{"claude-haiku-5-5":{"contextWindow":200000},"claude-opus-5":{"contextWindow":1000000}}}"#;
    let usage = parse_claude_line(line)
        .into_iter()
        .find_map(|e| match e {
            ExternalEngineEvent::Result { usage, .. } => usage,
            _ => None,
        })
        .expect("result usage");
    assert_eq!(usage.context_window, Some(1_000_000));
    let bare = r#"{"type":"result","subtype":"success","result":"ok","usage":{"input_tokens":1}}"#;
    let usage = parse_claude_line(bare)
        .into_iter()
        .find_map(|e| match e {
            ExternalEngineEvent::Result { usage, .. } => usage,
            _ => None,
        })
        .expect("result usage");
    assert_eq!(usage.context_window, None);
}

#[test]
fn bash_call_starts_with_its_command_before_the_result() {
    let partial = r#"{"type":"stream_event","event":{"type":"content_block_start","index":0,"content_block":{"type":"tool_use","id":"toolu_bash","name":"Bash","input":{}}}}"#;
    let assistant = r#"{"type":"assistant","message":{"content":[{"type":"tool_use","id":"toolu_bash","name":"Bash","input":{"command":"cargo test --workspace"}}]}}"#;
    let result = r#"{"type":"user","message":{"content":[{"type":"tool_result","tool_use_id":"toolu_bash","content":"ok"}]}}"#;
    let events: Vec<_> = [partial, assistant, result].into_iter().flat_map(parse_claude_line).collect();
    assert!(matches!(&events[0], ExternalEngineEvent::CallPending { call_id, tool_name } if call_id == "toolu_bash" && tool_name == "Bash"));
    assert!(matches!(&events[1], ExternalEngineEvent::CallStarted { tool_name, parameters, scope: None, .. }
        if tool_name == "Bash" && parameters["command"] == "cargo test --workspace"));
    assert!(matches!(&events[2], ExternalEngineEvent::CallFinished { call_id, .. } if call_id == "toolu_bash"));
}
