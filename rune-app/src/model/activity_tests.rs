//! Ported tests from `frontend/src/session/activity.test.ts`.

use serde_json::json;

use super::activity::{
    ActivityKind, ActivityRetry, ActivitySource, QUIET_AFTER_MS, RunningTool, StreamPhase,
    derive_activity, next_phase,
};
use super::wire::Event;

const T0: i64 = 1_000_000;

fn tool(call_id: &str, name: &str, args: serde_json::Value) -> RunningTool {
    RunningTool {
        call_id: call_id.into(),
        name: name.into(),
        args,
        started_at_ms: Some(T0),
        is_subagent: false,
        subagent_name: None,
    }
}

fn base_source() -> ActivitySource<'static> {
    ActivitySource {
        running: true,
        last_event_at_ms: Some(T0),
        turn_started_at_ms: Some(T0),
        ..Default::default()
    }
}

#[test]
fn next_phase_tracks_thinking_writing_and_clears_on_stop() {
    let ev_think = Event::ThinkingDelta {
        session_id: "s1".into(),
        message_id: "m1".into(),
        delta: "h".into(),
    };
    let thinking = next_phase(None, &ev_think, true, T0);
    assert_eq!(thinking, Some(StreamPhase::Thinking { since_ms: T0 }));
    assert_eq!(
        next_phase(thinking.clone(), &ev_think, true, T0 + 5),
        thinking
    );

    let ev_tok = Event::TokenDelta {
        session_id: "s1".into(),
        message_id: "m1".into(),
        delta: "x".into(),
    };
    let writing = next_phase(thinking, &ev_tok, true, T0 + 9);
    assert_eq!(writing, Some(StreamPhase::Writing { since_ms: T0 + 9 }));

    let ev_done = Event::ToolCompleted {
        session_id: "s1".into(),
        message_id: "m1".into(),
        call_id: "c1".into(),
        output: None,
        is_error: false,
    };
    assert_eq!(
        next_phase(None, &ev_done, true, T0),
        Some(StreamPhase::Model { since_ms: T0 })
    );
    assert_eq!(next_phase(writing, &ev_done, false, T0), None);
}

#[test]
fn derive_activity_is_none_when_idle_or_summarizing() {
    let mut s = base_source();
    s.running = false;
    assert_eq!(derive_activity(&s, T0), None);

    s.running = true;
    s.summarizing = true;
    assert_eq!(derive_activity(&s, T0), None);
}

#[test]
fn thinking_and_writing_include_token_estimate_when_long() {
    let phase = StreamPhase::Thinking { since_ms: T0 };
    let mut s = base_source();
    s.phase = Some(&phase);
    s.streaming_thinking_len = 2000;
    let a = derive_activity(&s, T0 + 12_000).unwrap();
    assert_eq!(a.kind, ActivityKind::Thinking);
    assert_eq!(a.label, "Thinking");
    assert_eq!(a.since_ms, Some(T0));
    assert_eq!(a.tokens, Some(500));

    let write_phase = StreamPhase::Writing { since_ms: T0 };
    s.phase = Some(&write_phase);
    s.streaming_content_len = 50;
    let w = derive_activity(&s, T0).unwrap();
    assert_eq!(w.kind, ActivityKind::Writing);
    assert_eq!(w.label, "Writing response");
    assert_eq!(w.tokens, None);
}

#[test]
fn quiet_threshold_applies_unless_a_tool_or_preparing_runs() {
    let write_phase = StreamPhase::Writing { since_ms: T0 };
    let mut s = base_source();
    s.phase = Some(&write_phase);
    let q = derive_activity(&s, T0 + 45_000).unwrap();
    assert_eq!(q.kind, ActivityKind::Quiet);
    assert_eq!(q.label, "Working");
    assert_eq!(q.detail.as_deref(), Some("no output for 45s"));

    let model_phase = StreamPhase::Model { since_ms: T0 };
    s.phase = Some(&model_phase);
    assert_eq!(
        derive_activity(&s, T0 + QUIET_AFTER_MS - 1).unwrap().kind,
        ActivityKind::Working
    );

    let tools = [tool("c1", "Bash", json!({ "command": "cargo test" }))];
    s.running_tools = &tools;
    let t = derive_activity(&s, T0 + 63_000).unwrap();
    assert_eq!(t.kind, ActivityKind::Tool);
    assert_eq!(t.label, "Running command");
    assert_eq!(t.detail.as_deref(), Some("cargo test"));
    assert_eq!(t.since_ms, Some(T0));

    s.running_tools = &[];
    let prep = StreamPhase::Preparing {
        since_ms: T0,
        call_id: "c1".into(),
        tool: "edit".into(),
    };
    s.phase = Some(&prep);
    let p = derive_activity(&s, T0 + 90_000).unwrap();
    assert_eq!(p.kind, ActivityKind::Preparing);
    assert_eq!(p.label, "Preparing Edit");
}

#[test]
fn summarizes_multiple_tools_and_subagents() {
    let mut t2 = tool("c2", "read", json!({ "path": "a.rs" }));
    t2.started_at_ms = Some(T0 - 500);
    let tools = [tool("c1", "Bash", json!({ "command": "cargo test" })), t2];
    let mut s = base_source();
    s.running_tools = &tools;
    let a = derive_activity(&s, T0).unwrap();
    assert_eq!(a.kind, ActivityKind::Tool);
    assert_eq!(a.label, "Running 2 tools");
    assert_eq!(a.detail.as_deref(), Some("command, Read"));
    assert_eq!(a.since_ms, Some(T0 - 500));

    let agent = [RunningTool {
        call_id: "a1".into(),
        name: "Agent".into(),
        args: json!({}),
        started_at_ms: Some(T0),
        is_subagent: true,
        subagent_name: Some("planner".into()),
    }];
    s.running_tools = &agent;
    let sub = derive_activity(&s, T0).unwrap();
    assert_eq!(sub.kind, ActivityKind::Subagent);
    assert_eq!(sub.label, "Waiting for subagent planner");
}

#[test]
fn blocked_states_win_in_order() {
    let tools = [tool("c1", "Bash", json!({ "command": "cargo test" }))];
    let mut s = base_source();
    s.running_tools = &tools;
    s.retry = Some(ActivityRetry {
        attempt: 2,
        max_retries: 10,
        retry_in_seconds: 8,
        error: "HTTP 429 Too Many Requests",
        at_ms: T0,
    });
    let r = derive_activity(&s, T0 + 3_000).unwrap();
    assert_eq!(r.kind, ActivityKind::Retry);
    assert_eq!(r.label, "Retrying (rate limit)");
    assert_eq!(r.detail.as_deref(), Some("attempt 2/10 in 5s"));

    s.compacting = true;
    s.compacting_since_ms = Some(T0);
    assert_eq!(
        derive_activity(&s, T0).unwrap().kind,
        ActivityKind::Compacting
    );

    s.question = true;
    assert_eq!(
        derive_activity(&s, T0).unwrap().kind,
        ActivityKind::Question
    );

    s.permission_tool = Some("shell");
    let ap = derive_activity(&s, T0).unwrap();
    assert_eq!(ap.kind, ActivityKind::Approval);
    assert_eq!(ap.label, "Waiting for approval");
    assert_eq!(ap.detail.as_deref(), Some("Command"));
}
