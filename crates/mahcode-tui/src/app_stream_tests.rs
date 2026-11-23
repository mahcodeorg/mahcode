//! Streaming, turn-lifecycle and transcript-scroll tests for the app loop.
//! Split out of `app_tests.rs` to keep each test file under the 1,000-line cap.

use super::*;
use super::app_tests::{ws_sender, esc, enter, type_text, render_app};

use crate::{TranscriptItem, WsCommand};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use mahcode_core::{MessageId, SessionId, SystemEvent};
use ratatui::layout::Rect;
use std::sync::atomic::Ordering;

#[test]
fn thinking_delta_streams_thinking_trace() {
    let mut app = App::new();
    let session = SessionId::new();
    app.handle_server_message(
        WsServerMessage::Subscribed {
            session_id: Some(session),
        },
        &ws_sender(),
    );

    let message_id = MessageId::new();
    app.handle_server_message(
        WsServerMessage::Event(SystemEvent::ThinkingDelta {
            session_id: session,
            message_id,
            delta: "let me ".into(),
        }),
        &ws_sender(),
    );
    app.handle_server_message(
        WsServerMessage::Event(SystemEvent::ThinkingDelta {
            session_id: session,
            message_id,
            delta: "think".into(),
        }),
        &ws_sender(),
    );

    // The in-progress turn is tracked and streamed into the transcript.
    let pending = app.pending_assistant.expect("pending assistant is tracked");
    assert_eq!(pending.message_id, message_id);
    let thinking = pending.thinking.expect("thinking state was created");
    assert!(thinking.is_active);
    assert_eq!(thinking.thinking, "let me think");

    let items = app.transcript.items();
    assert_eq!(items.len(), 1);
    match &items[0] {
        TranscriptItem::Assistant {
            thinking: Some(_), ..
        } => {}
        other => panic!("expected assistant item with thinking, got {other:?}"),
    }
}

#[test]
fn token_delta_streams_content_without_thinking() {
    let mut app = App::new();
    let session = SessionId::new();
    app.handle_server_message(
        WsServerMessage::Subscribed {
            session_id: Some(session),
        },
        &ws_sender(),
    );

    let message_id = MessageId::new();
    app.handle_server_message(
        WsServerMessage::Event(SystemEvent::TokenDelta {
            session_id: session,
            message_id,
            delta: "Hello ".into(),
        }),
        &ws_sender(),
    );
    app.handle_server_message(
        WsServerMessage::Event(SystemEvent::TokenDelta {
            session_id: session,
            message_id,
            delta: "world".into(),
        }),
        &ws_sender(),
    );

    let items = app.transcript.items();
    assert_eq!(items.len(), 1);
    match &items[0] {
        TranscriptItem::Assistant {
            content,
            thinking,
            tools,
            ..
        } => {
            assert_eq!(content, "Hello world");
            assert!(thinking.is_none());
            assert!(tools.is_empty());
        }
        other => panic!("expected assistant item, got {other:?}"),
    }
}

#[test]
fn tool_started_renders_running_tool_card() {
    let mut app = App::new();
    let session = SessionId::new();
    app.handle_server_message(
        WsServerMessage::Subscribed {
            session_id: Some(session),
        },
        &ws_sender(),
    );

    let message_id = MessageId::new();
    let call_id = "call_read_1".to_string();
    app.handle_server_message(
        WsServerMessage::Event(SystemEvent::ToolStarted {
            session_id: session,
            message_id,
            call_id: call_id.clone(),
            tool_name: "read".into(),
            arguments: None,
        }),
        &ws_sender(),
    );

    assert!(app.pending_assistant.is_some());
    match &app.transcript.items()[0] {
        TranscriptItem::Assistant { tools, .. } => {
            assert_eq!(tools.len(), 1);
            assert_eq!(tools[0].tool_name, "read");
        }
        other => panic!("expected assistant item, got {other:?}"),
    }
}

#[test]
fn tool_completed_marks_tool_card() {
    let mut app = App::new();
    let session = SessionId::new();
    app.handle_server_message(
        WsServerMessage::Subscribed {
            session_id: Some(session),
        },
        &ws_sender(),
    );

    let message_id = MessageId::new();
    let call_id = "call_read_1".to_string();
    app.handle_server_message(
        WsServerMessage::Event(SystemEvent::ToolStarted {
            session_id: session,
            message_id,
            call_id: call_id.clone(),
            tool_name: "read".into(),
            arguments: None,
        }),
        &ws_sender(),
    );
    app.handle_server_message(
        WsServerMessage::Event(SystemEvent::ToolCompleted {
            session_id: session,
            message_id,
            call_id,
            is_error: false,
            output: None,
            images: Vec::new(),
        }),
        &ws_sender(),
    );

    match &app.transcript.items()[0] {
        TranscriptItem::Assistant { tools, .. } => {
            assert_eq!(tools.len(), 1);
            assert!(!tools[0].is_error);
        }
        other => panic!("expected assistant item, got {other:?}"),
    }

    // An error result flips the error chip.
    app.handle_server_message(
        WsServerMessage::Event(SystemEvent::ToolStarted {
            session_id: session,
            message_id,
            call_id: "call_bad".to_string(),
            tool_name: "shell".into(),
            arguments: None,
        }),
        &ws_sender(),
    );
    app.handle_server_message(
        WsServerMessage::Event(SystemEvent::ToolCompleted {
            session_id: session,
            message_id,
            call_id: "call_bad".to_string(),
            is_error: true,
            output: None,
            images: Vec::new(),
        }),
        &ws_sender(),
    );
    match &app.transcript.items()[0] {
        TranscriptItem::Assistant { tools, .. } => {
            assert_eq!(tools.len(), 2);
            assert!(tools[1].is_error);
            assert_eq!(tools[1].tool_name, "shell");
        }
        other => panic!("expected assistant item, got {other:?}"),
    }
}

#[test]
fn turn_completed_pushes_finalized_assistant_message() {
    let mut app = App::new();
    let session = SessionId::new();
    app.handle_server_message(
        WsServerMessage::Subscribed {
            session_id: Some(session),
        },
        &ws_sender(),
    );

    let message_id = MessageId::new();
    let call_id = "call_1".to_string();
    app.handle_server_message(
        WsServerMessage::Event(SystemEvent::ThinkingDelta {
            session_id: session,
            message_id,
            delta: "planning the edit".into(),
        }),
        &ws_sender(),
    );
    app.handle_server_message(
        WsServerMessage::Event(SystemEvent::TokenDelta {
            session_id: session,
            message_id,
            delta: "Done.".into(),
        }),
        &ws_sender(),
    );
    app.handle_server_message(
        WsServerMessage::Event(SystemEvent::ToolStarted {
            session_id: session,
            message_id,
            call_id: call_id.clone(),
            tool_name: "edit".into(),
            arguments: None,
        }),
        &ws_sender(),
    );
    app.handle_server_message(
        WsServerMessage::Event(SystemEvent::ToolCompleted {
            session_id: session,
            message_id,
            call_id,
            is_error: false,
            output: None,
            images: Vec::new(),
        }),
        &ws_sender(),
    );

    app.handle_server_message(
        WsServerMessage::Event(SystemEvent::TurnCompleted {
            session_id: session,
            duration_ms: 42,
        }),
        &ws_sender(),
    );

    let items = app.transcript.items();
    assert_eq!(items.len(), 1);
    match &items[0] {
        TranscriptItem::Assistant {
            content,
            thinking,
            tools,
            ..
        } => {
            assert_eq!(content, "Done.");
            let thinking = thinking.as_ref().expect("thinking was finalized");
            assert!(!thinking.is_active);
            assert_eq!(thinking.thinking, "planning the edit");
            assert_eq!(tools.len(), 1);
            assert_eq!(tools[0].tool_name, "edit");
        }
        other => panic!("expected assistant item, got {other:?}"),
    }
    assert!(app.pending_assistant.is_none());
}

#[test]
fn turn_completed_with_no_pending_turn_is_no_op() {
    let mut app = App::new();
    let session = SessionId::new();
    app.handle_server_message(
        WsServerMessage::Subscribed {
            session_id: Some(session),
        },
        &ws_sender(),
    );

    app.handle_server_message(
        WsServerMessage::Event(SystemEvent::TurnCompleted {
            session_id: session,
            duration_ms: 0,
        }),
        &ws_sender(),
    );

    assert!(app.transcript.items().is_empty());
    assert!(app.pending_assistant.is_none());
}

#[test]
fn error_occurred_pushes_system_message() {
    let mut app = App::new();
    let session = SessionId::new();
    app.handle_server_message(
        WsServerMessage::Subscribed {
            session_id: Some(session),
        },
        &ws_sender(),
    );

    app.handle_server_message(
        WsServerMessage::Event(SystemEvent::ErrorOccurred {
            session_id: Some(session),
            message: "boom".to_string(),
        }),
        &ws_sender(),
    );

    match app.transcript.items().last() {
        Some(TranscriptItem::System(text)) => assert_eq!(text, "Error: boom"),
        other => panic!("expected system error item, got {other:?}"),
    }
}

#[test]
fn is_running_true_while_turn_streams_and_false_on_completion() {
    let mut app = App::new();
    let session = SessionId::new();
    app.handle_server_message(
        WsServerMessage::Subscribed {
            session_id: Some(session),
        },
        &ws_sender(),
    );
    assert!(!app.is_running);

    type_text(&mut app, "ping", &ws_sender());
    app.handle_key_event(enter(), &ws_sender());
    assert!(app.is_running);

    app.handle_server_message(
        WsServerMessage::Event(SystemEvent::TurnCompleted {
            session_id: session,
            duration_ms: 5,
        }),
        &ws_sender(),
    );
    assert!(
        app.is_running,
        "TurnCompleted is followed by the terminal Idle event"
    );
    app.handle_server_message(
        WsServerMessage::Event(SystemEvent::SessionStatusChanged {
            session_id: session,
            status: SessionStatus::Idle,
        }),
        &ws_sender(),
    );
    assert!(!app.is_running);
}

#[test]
fn is_running_cleared_on_error_occurred() {
    let mut app = App::new();
    let session = SessionId::new();
    app.handle_server_message(
        WsServerMessage::Subscribed {
            session_id: Some(session),
        },
        &ws_sender(),
    );
    app.is_running = true;

    app.handle_server_message(
        WsServerMessage::Event(SystemEvent::ErrorOccurred {
            session_id: Some(session),
            message: "boom".to_string(),
        }),
        &ws_sender(),
    );
    assert!(!app.is_running);
    match app.transcript.items().last() {
        Some(TranscriptItem::System(text)) => assert_eq!(text, "Error: boom"),
        other => panic!("expected system error item, got {other:?}"),
    }
}

#[test]
fn esc_while_running_sends_cancel_and_stops_running() {
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
    let sender = TuiWsSender::test_new(tx);
    let mut app = App::new();
    let session_id = SessionId::new();
    app.active_session_id = Some(session_id);
    app.is_running = true;

    app.handle_key_event(esc(), &sender);

    assert!(!app.is_running);
    assert_eq!(app.abort_state, AbortState::Idle);
    let command = rx
        .try_recv()
        .expect("a Cancel command should be dispatched");
    assert!(matches!(
        command,
        WsCommand::Cancel { session_id: canceled } if canceled == session_id
    ));
}

#[test]
fn esc_while_running_does_not_arm_abort_state() {
    let mut app = App::new();
    app.is_running = true;

    app.handle_key_event(esc(), &ws_sender());

    assert!(!app.is_running);
    assert_eq!(app.abort_state, AbortState::Idle);
    // Subsequent ESC when idle keeps abort_state at Idle.
    app.handle_key_event(esc(), &ws_sender());
    assert_eq!(app.abort_state, AbortState::Idle);
}

#[test]
fn token_delta_finishes_active_thinking() {
    let mut app = App::new();
    let session = SessionId::new();
    app.handle_server_message(
        WsServerMessage::Subscribed {
            session_id: Some(session),
        },
        &ws_sender(),
    );

    let message_id = MessageId::new();
    app.handle_server_message(
        WsServerMessage::Event(SystemEvent::ThinkingDelta {
            session_id: session,
            message_id,
            delta: "planning the edit".into(),
        }),
        &ws_sender(),
    );
    let pending = app
        .pending_assistant
        .clone()
        .expect("pending assistant tracked");
    let thinking = pending.thinking.expect("thinking state created");
    assert!(thinking.is_active);

    app.handle_server_message(
        WsServerMessage::Event(SystemEvent::TokenDelta {
            session_id: session,
            message_id,
            delta: "Done.".into(),
        }),
        &ws_sender(),
    );
    let pending = app.pending_assistant.expect("pending assistant tracked");
    let thinking = pending.thinking.expect("thinking state still present");
    assert!(
        !thinking.is_active,
        "thinking should freeze once tokens stream"
    );
    assert_eq!(pending.content, "Done.");
}

#[test]
fn transcript_scroll_up_disables_auto_scroll() {
    let mut app = App::new();
    app.transcript.set_auto_scroll(true);
    app.handle_key_event(KeyEvent::new(KeyCode::Up, KeyModifiers::NONE), &ws_sender());
    assert!(!app.transcript.auto_scroll);
}

#[test]
fn transcript_scroll_down_to_bottom_reenables_auto_scroll() {
    let mut app = App::new();
    for i in 0..3 {
        app.transcript
            .push(TranscriptItem::User(format!("line {i}")));
    }
    // Render once so content_height/viewport_height are tracked on the real
    // state (the widget renders onto a clone and copies the dims back).
    let _buf = render_app(&app, Rect::new(0, 0, 40, 10));
    app.transcript.auto_scroll = false;
    app.transcript.scroll_offset = 0;
    app.handle_key_event(
        KeyEvent::new(KeyCode::PageDown, KeyModifiers::NONE),
        &ws_sender(),
    );
    assert!(app.transcript.auto_scroll);
}

#[test]
fn transcript_scroll_up_moves_offset() {
    let mut app = App::new();
    for i in 0..10 {
        app.transcript
            .push(TranscriptItem::User(format!("line {i}")));
    }
    app.transcript.set_auto_scroll(true);
    let _buf = render_app(&app, Rect::new(0, 0, 40, 10));
    // render() copies content_height/viewport_height back to the real state
    // but not scroll_offset, which stays 0 here; the widget clamped it to
    // max_scroll on the cloned render state instead.
    let max_scroll = app
        .transcript
        .content_height
        .load(Ordering::Relaxed)
        .saturating_sub(app.transcript.viewport_height.load(Ordering::Relaxed));
    app.handle_key_event(KeyEvent::new(KeyCode::Up, KeyModifiers::NONE), &ws_sender());
    // scroll_up anchors at max_scroll - lines rather than walking down from
    // the previous offset.
    assert_eq!(app.transcript.scroll_offset, max_scroll.saturating_sub(3));
    assert!(!app.transcript.auto_scroll);
}

#[test]
fn tool_started_and_next_step_freeze_thinking_timer_and_ctrl_t_expands() {
    let mut app = App::new();
    let session = SessionId::new();
    app.handle_server_message(
        WsServerMessage::Subscribed {
            session_id: Some(session),
        },
        &ws_sender(),
    );
    let step1 = MessageId::new();
    app.handle_server_message(
        WsServerMessage::Event(SystemEvent::ThinkingDelta {
            session_id: session,
            message_id: step1,
            delta: "Inspecting hello.txt".to_string(),
        }),
        &ws_sender(),
    );
    // Empty token delta must not finish thinking prematurely.
    app.handle_server_message(
        WsServerMessage::Event(SystemEvent::TokenDelta {
            session_id: session,
            message_id: step1,
            delta: String::new(),
        }),
        &ws_sender(),
    );
    assert!(
        app.pending_assistant
            .as_ref()
            .and_then(|p| p.thinking.as_ref())
            .is_some_and(|t| t.is_active)
    );

    // Starting a tool call freezes the step's thinking timer immediately.
    app.handle_server_message(
        WsServerMessage::Event(SystemEvent::ToolStarted {
            session_id: session,
            message_id: step1,
            call_id: "c1".to_string(),
            tool_name: "edit".to_string(),
            arguments: Some(serde_json::json!({
                "path": "hello.txt",
                "old_string": "hello",
                "new_string": "hello\nhey"
            })),
        }),
        &ws_sender(),
    );
    assert!(
        app.pending_assistant
            .as_ref()
            .and_then(|p| p.thinking.as_ref())
            .is_some_and(|t| !t.is_active && t.duration.is_some())
    );

    // Ctrl+T toggles transcript_expanded on thinking blocks.
    app.handle_key_event(
        KeyEvent::new(KeyCode::Char('t'), KeyModifiers::CONTROL),
        &ws_sender(),
    );
    let TranscriptItem::Assistant {
        thinking: Some(thinking),
        ..
    } = &app.transcript.items()[0]
    else {
        panic!("expected assistant item with thinking");
    };
    assert!(thinking.transcript_expanded);
}

#[test]
fn browser_computer_screenshot_images_survive_turn_completion_and_render_preview() {
    use base64::Engine as _;
    use image::{ImageFormat, Rgb, RgbImage};
    use std::io::Cursor;

    let mut img = RgbImage::new(8, 4);
    for x in 0..8 {
        for y in 0..4 {
            img.put_pixel(
                x,
                y,
                if y < 2 {
                    Rgb([255, 40, 40])
                } else {
                    Rgb([40, 120, 255])
                },
            );
        }
    }
    let mut png = Cursor::new(Vec::new());
    img.write_to(&mut png, ImageFormat::Png)
        .expect("encode png");
    let attachment = mahcode_core::ImageAttachment {
        media_type: "image/png".to_string(),
        data: base64::engine::general_purpose::STANDARD.encode(png.into_inner()),
    };

    let mut app = App::new();
    let session = SessionId::new();
    let message_id = MessageId::new();
    app.handle_server_message(
        WsServerMessage::Subscribed {
            session_id: Some(session),
        },
        &ws_sender(),
    );
    app.handle_server_message(
        WsServerMessage::Event(SystemEvent::ToolStarted {
            session_id: session,
            message_id,
            call_id: "call_shot".into(),
            tool_name: "browser_computer".into(),
            arguments: Some(serde_json::json!({ "action": "screenshot" })),
        }),
        &ws_sender(),
    );
    app.handle_server_message(
        WsServerMessage::Event(SystemEvent::ToolCompleted {
            session_id: session,
            message_id,
            call_id: "call_shot".into(),
            is_error: false,
            output: Some("Captured viewport".into()),
            images: vec![attachment.clone()],
        }),
        &ws_sender(),
    );
    app.handle_server_message(
        WsServerMessage::Event(SystemEvent::TurnCompleted {
            session_id: session,
            duration_ms: 85,
        }),
        &ws_sender(),
    );

    let items = app.transcript.items();
    assert_eq!(items.len(), 1);
    let TranscriptItem::Assistant { tools, .. } = &items[0] else {
        panic!("expected finalized assistant item");
    };
    assert_eq!(tools.len(), 1);
    assert_eq!(tools[0].tool_name, "browser_computer");
    assert_eq!(tools[0].images, vec![attachment]);

    let lines = crate::widgets::ToolCardWidget {
        state: &tools[0],
        theme: &app.theme,
        renderer: &app.renderer,
    }
    .render_lines(80);
    let rendered: String = lines
        .iter()
        .map(|l| {
            l.spans
                .iter()
                .map(|s| s.content.as_ref())
                .collect::<String>()
        })
        .collect::<Vec<_>>()
        .join("\n");
    assert!(rendered.contains("browser_computer screenshot"));
    assert!(rendered.contains("8×4"));
    assert!(rendered.contains('▀'));
}
