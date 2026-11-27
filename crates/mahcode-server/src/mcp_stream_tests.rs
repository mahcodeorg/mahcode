//! Unit tests for [`crate::mcp_stream`].

use std::collections::HashMap;

use mahcode_core::{EventBus, MessageId, SessionId, SystemEvent};
use serde_json::Value;
use tokio::sync::mpsc;

use super::{NOTIFICATION_METHOD, StreamSink, map_system_event, spawn_stream_listener};

#[test]
fn maps_text_delta_and_ignores_other_sessions() {
    let target = SessionId::new();
    let other = SessionId::new();
    let msg_id = MessageId::new();
    let mut tool_names = HashMap::new();

    let ev = SystemEvent::TokenDelta {
        session_id: target,
        message_id: msg_id,
        delta: "hello ".into(),
    };
    let (kind, fields) = map_system_event(&ev, target, false, &mut tool_names).expect("mapped");
    assert_eq!(kind, "text_delta");
    assert_eq!(fields["delta"], Value::String("hello ".into()));

    let other_ev = SystemEvent::TokenDelta {
        session_id: other,
        message_id: msg_id,
        delta: "ignored".into(),
    };
    assert!(map_system_event(&other_ev, target, false, &mut tool_names).is_none());
}

#[test]
fn thinking_delta_excluded_by_default_and_included_when_enabled() {
    let target = SessionId::new();
    let msg_id = MessageId::new();
    let mut tool_names = HashMap::new();

    let ev = SystemEvent::ThinkingDelta {
        session_id: target,
        message_id: msg_id,
        delta: "pondering".into(),
    };

    assert!(map_system_event(&ev, target, false, &mut tool_names).is_none());

    let (kind, fields) = map_system_event(&ev, target, true, &mut tool_names).expect("mapped");
    assert_eq!(kind, "thinking_delta");
    assert_eq!(fields["delta"], Value::String("pondering".into()));
}

#[test]
fn tool_start_and_tool_end_propagate_tool_name() {
    let target = SessionId::new();
    let msg_id = MessageId::new();
    let mut tool_names = HashMap::new();

    let started = SystemEvent::ToolStarted {
        session_id: target,
        message_id: msg_id,
        call_id: "call-42".into(),
        tool_name: "read_file".into(),
        arguments: None,
    };
    let (kind, fields) =
        map_system_event(&started, target, false, &mut tool_names).expect("tool_start");
    assert_eq!(kind, "tool_start");
    assert_eq!(fields["tool_name"], "read_file");
    assert_eq!(fields["call_id"], "call-42");

    let completed = SystemEvent::ToolCompleted {
        session_id: target,
        message_id: msg_id,
        call_id: "call-42".into(),
        is_error: true,
        output: Some("nope".into()),
        images: Vec::new(),
    };
    let (kind, fields) =
        map_system_event(&completed, target, false, &mut tool_names).expect("tool_end");
    assert_eq!(kind, "tool_end");
    assert_eq!(fields["tool_name"], "read_file");
    assert_eq!(fields["call_id"], "call-42");
    assert_eq!(fields["is_error"], Value::Bool(true));
}

#[test]
fn seq_is_strictly_increasing_and_turn_done_is_last() {
    let target = SessionId::new();
    let msg_id = MessageId::new();
    let (tx, mut rx) = mpsc::unbounded_channel();
    let sink = StreamSink::new(tx, Value::from(99));
    let mut tool_names = HashMap::new();

    let events = [
        SystemEvent::TokenDelta {
            session_id: target,
            message_id: msg_id,
            delta: "a".into(),
        },
        SystemEvent::ToolStarted {
            session_id: target,
            message_id: msg_id,
            call_id: "c1".into(),
            tool_name: "bash".into(),
            arguments: None,
        },
        SystemEvent::ToolCompleted {
            session_id: target,
            message_id: msg_id,
            call_id: "c1".into(),
            is_error: false,
            output: None,
            images: Vec::new(),
        },
    ];

    for ev in &events {
        let (kind, fields) = map_system_event(ev, target, false, &mut tool_names).unwrap();
        assert!(sink.emit(target, kind, fields));
    }
    assert!(sink.emit_turn_done(target, &Value::String("idle".into()), None, false));
    drop(sink);

    let mut collected = Vec::new();
    while let Ok(val) = rx.try_recv() {
        collected.push(val);
    }
    assert_eq!(collected.len(), 4);

    for (idx, item) in collected.iter().enumerate() {
        assert_eq!(item["jsonrpc"], "2.0");
        assert_eq!(item["method"], NOTIFICATION_METHOD);
        assert_eq!(item["params"]["request_id"], Value::from(99));
        assert_eq!(item["params"]["session_id"], target.to_string());
        assert_eq!(item["params"]["seq"], Value::from((idx + 1) as u64));
    }

    assert_eq!(collected[0]["params"]["type"], "text_delta");
    assert_eq!(collected[1]["params"]["type"], "tool_start");
    assert_eq!(collected[2]["params"]["type"], "tool_end");
    assert_eq!(collected[3]["params"]["type"], "turn_done");
    assert_eq!(collected[3]["params"]["status"], "idle");
    assert_eq!(collected[3]["params"]["timed_out"], Value::Bool(false));
    assert!(collected[3]["params"].get("error").is_none());
}

#[tokio::test]
async fn stop_drains_all_buffered_tail_deltas_without_yielding() {
    let bus = EventBus::default();
    let target = SessionId::new();
    let msg_id = MessageId::new();
    let (tx, mut rx) = mpsc::unbounded_channel();
    let sink = StreamSink::new(tx, Value::from(1));
    let guard = spawn_stream_listener(bus.subscribe(), target, sink.clone(), false);

    let count = 8;
    for i in 0..count {
        let _ = bus.publish(SystemEvent::TokenDelta {
            session_id: target,
            message_id: msg_id,
            delta: format!("d{i}"),
        });
    }
    // Immediately stop without yielding first: all N events must still be drained in order.
    guard.stop().await;
    drop(sink);

    let mut deltas = Vec::new();
    while let Some(item) = rx.recv().await {
        assert_eq!(item["params"]["type"], "text_delta");
        deltas.push(item["params"]["delta"].as_str().unwrap().to_string());
    }
    let expected: Vec<String> = (0..count).map(|i| format!("d{i}")).collect();
    assert_eq!(deltas, expected);
}
