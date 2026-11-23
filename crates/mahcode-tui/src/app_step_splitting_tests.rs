//! Tests for multi-step thinking card splitting in `App`.

use super::app_tests::ws_sender;
use super::*;
use crate::{TranscriptItem, WsServerMessage};
use mahcode_core::{MessageId, SessionId, SystemEvent};

#[test]
fn thinking_delta_after_token_delta_splits_into_second_assistant_card() {
    let mut app = App::new();
    let session = SessionId::new();
    let message_id = MessageId::new();

    app.handle_server_message(
        WsServerMessage::Subscribed {
            session_id: Some(session),
        },
        &ws_sender(),
    );

    // Step 1: Thinking delta arrives
    app.handle_server_message(
        WsServerMessage::Event(SystemEvent::ThinkingDelta {
            session_id: session,
            message_id,
            delta: "Thinking step 1".into(),
        }),
        &ws_sender(),
    );

    // Step 1: Token delta arrives (freezing thinking in step 1)
    app.handle_server_message(
        WsServerMessage::Event(SystemEvent::TokenDelta {
            session_id: session,
            message_id,
            delta: "Step 1 answer".into(),
        }),
        &ws_sender(),
    );

    assert_eq!(app.transcript.items().len(), 1);

    // Step 2: New thinking delta arrives for the same message_id
    app.handle_server_message(
        WsServerMessage::Event(SystemEvent::ThinkingDelta {
            session_id: session,
            message_id,
            delta: "Thinking step 2".into(),
        }),
        &ws_sender(),
    );

    // Should now have 2 assistant cards in the transcript!
    assert_eq!(app.transcript.items().len(), 2);

    // Step 1 card assertions:
    match &app.transcript.items()[0] {
        TranscriptItem::Assistant {
            content,
            thinking,
            duration,
            ..
        } => {
            assert_eq!(content, "Step 1 answer");
            let t = thinking.as_ref().expect("step 1 should have thinking");
            assert_eq!(t.thinking, "Thinking step 1");
            assert!(!t.is_active, "step 1 thinking must be frozen");
            assert!(
                t.duration.is_some(),
                "step 1 thinking duration must be recorded"
            );
            assert!(duration.is_some(), "step 1 card duration must be frozen");
        }
        other => panic!("expected assistant item at index 0, got {other:?}"),
    }

    // Step 2 card assertions:
    match &app.transcript.items()[1] {
        TranscriptItem::Assistant {
            content,
            thinking,
            ..
        } => {
            assert_eq!(content, "");
            let t = thinking.as_ref().expect("step 2 should have thinking");
            assert_eq!(t.thinking, "Thinking step 2");
            assert!(t.is_active, "step 2 thinking must be active");
            assert!(
                t.duration.is_none(),
                "step 2 thinking duration must be none while active"
            );
        }
        other => panic!("expected assistant item at index 1, got {other:?}"),
    }
}

#[test]
fn thinking_delta_after_tool_execution_splits_into_second_assistant_card() {
    let mut app = App::new();
    let session = SessionId::new();
    let message_id = MessageId::new();

    app.handle_server_message(
        WsServerMessage::Subscribed {
            session_id: Some(session),
        },
        &ws_sender(),
    );

    // Step 1: Thinking delta arrives
    app.handle_server_message(
        WsServerMessage::Event(SystemEvent::ThinkingDelta {
            session_id: session,
            message_id,
            delta: "Inspecting codebase".into(),
        }),
        &ws_sender(),
    );

    // Step 1: Tool started
    app.handle_server_message(
        WsServerMessage::Event(SystemEvent::ToolStarted {
            session_id: session,
            message_id,
            call_id: "c1".into(),
            tool_name: "read".into(),
            arguments: Some(serde_json::json!({"path": "file.rs"})),
        }),
        &ws_sender(),
    );

    // Step 1: Tool completed
    app.handle_server_message(
        WsServerMessage::Event(SystemEvent::ToolCompleted {
            session_id: session,
            message_id,
            call_id: "c1".into(),
            is_error: false,
            output: Some("file contents".into()),
            images: Vec::new(),
        }),
        &ws_sender(),
    );

    assert_eq!(app.transcript.items().len(), 1);

    // Step 2: Thinking delta arrives
    app.handle_server_message(
        WsServerMessage::Event(SystemEvent::ThinkingDelta {
            session_id: session,
            message_id,
            delta: "Now writing fix".into(),
        }),
        &ws_sender(),
    );

    assert_eq!(app.transcript.items().len(), 2);

    match &app.transcript.items()[0] {
        TranscriptItem::Assistant {
            thinking, tools, ..
        } => {
            let t = thinking.as_ref().expect("step 1 thinking");
            assert_eq!(t.thinking, "Inspecting codebase");
            assert!(!t.is_active);
            assert_eq!(tools.len(), 1);
            assert_eq!(tools[0].tool_name, "read");
        }
        other => panic!("expected assistant at index 0, got {other:?}"),
    }

    match &app.transcript.items()[1] {
        TranscriptItem::Assistant {
            thinking, tools, ..
        } => {
            let t = thinking.as_ref().expect("step 2 thinking");
            assert_eq!(t.thinking, "Now writing fix");
            assert!(t.is_active);
            assert!(tools.is_empty());
        }
        other => panic!("expected assistant at index 1, got {other:?}"),
    }
}

#[test]
fn token_delta_after_tool_splits_into_second_assistant_card() {
    let mut app = App::new();
    let session = SessionId::new();
    let message_id = MessageId::new();

    app.handle_server_message(
        WsServerMessage::Subscribed {
            session_id: Some(session),
        },
        &ws_sender(),
    );

    // Step 1: Tool invocation directly without thinking
    app.handle_server_message(
        WsServerMessage::Event(SystemEvent::ToolStarted {
            session_id: session,
            message_id,
            call_id: "c2".into(),
            tool_name: "ls".into(),
            arguments: None,
        }),
        &ws_sender(),
    );

    assert_eq!(app.transcript.items().len(), 1);

    // Step 2: Token delta arrives answering based on tool output
    app.handle_server_message(
        WsServerMessage::Event(SystemEvent::TokenDelta {
            session_id: session,
            message_id,
            delta: "Here are the files:".into(),
        }),
        &ws_sender(),
    );

    assert_eq!(app.transcript.items().len(), 2);

    match &app.transcript.items()[0] {
        TranscriptItem::Assistant { tools, content, .. } => {
            assert_eq!(tools.len(), 1);
            assert_eq!(content, "");
        }
        other => panic!("expected assistant at 0, got {other:?}"),
    }

    match &app.transcript.items()[1] {
        TranscriptItem::Assistant { tools, content, .. } => {
            assert_eq!(tools.len(), 0);
            assert_eq!(content, "Here are the files:");
        }
        other => panic!("expected assistant at 1, got {other:?}"),
    }
}
