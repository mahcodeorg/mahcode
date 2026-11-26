//! Unit tests for subagent delegation block inspection (`SidePanelMode::Subagent`).
//! Tests live in this sibling file per the project's mandatory test-separation
//! rule: never at the bottom of `app.rs`.

use super::App;
use super::app_tests::{buf_text, char_key, enter, esc, render_app, tab, type_text, up, ws_sender};
use crate::WsServerMessage;
use crate::{SidePanelMode, SubagentInfo, TranscriptItem};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use mahcode_core::{MessageId, SessionId, SystemEvent};
use ratatui::layout::Rect;

fn subagent_app() -> App {
    let mut app = App::new();
    app.side_panel = SidePanelMode::Subagent(0);
    app.subagents.push(SubagentInfo {
        session_id: SessionId::new(),
        agent: "rust-coder".to_string(),
        status: "running".to_string(),
    });
    app
}

#[test]
fn subagent_inspection_renders_view_only_input() {
    let app = subagent_app();
    let buf = render_app(&app, Rect::new(0, 0, 80, 24));
    let text = buf_text(&buf);
    assert!(text.contains("[Subagent session: view-only]"));
}

#[test]
fn child_compaction_events_append_lifecycle_dividers_to_child_transcript() {
    let mut app = subagent_app();
    let child_id = app.subagents[0].session_id;
    app.active_session_id = Some(SessionId::new());
    let sender = ws_sender();

    app.handle_server_message(
        WsServerMessage::Event(SystemEvent::CompactionStarted {
            session_id: child_id,
        }),
        &sender,
    );
    app.handle_server_message(
        WsServerMessage::Event(SystemEvent::CompactionCompleted {
            session_id: child_id,
            original_message_count: 4,
            compacted_message_count: 1,
            tokens_before: 1_000,
            tokens_after: 200,
            summary: None,
        }),
        &sender,
    );

    let rows = app.subagent_views[&child_id]
        .transcript
        .items()
        .iter()
        .map(|item| match item {
            TranscriptItem::System(text) => text.as_str(),
            _ => "other",
        })
        .collect::<Vec<_>>();
    assert_eq!(
        rows,
        ["--- Compaction Started ---", "--- Compaction Completed ---"]
    );
}

#[test]
fn enter_does_not_send_a_message_in_subagent_view_only_mode() {
    let mut app = subagent_app();
    type_text(&mut app, "hello", &ws_sender());
    app.handle_key_event(enter(), &ws_sender());

    // View-only: nothing typed, nothing sent to the child session.
    assert!(app.input.is_empty());
    assert!(app.transcript.items().is_empty());
    assert_eq!(app.side_panel, SidePanelMode::Subagent(0));
}

#[test]
fn esc_returns_from_subagent_inspection_to_main_chat() {
    let mut app = subagent_app();

    app.handle_key_event(esc(), &ws_sender());

    assert_eq!(app.side_panel, SidePanelMode::None);
}

#[test]
fn tab_returns_from_subagent_inspection_to_main_chat() {
    let mut app = subagent_app();

    app.handle_key_event(tab(), &ws_sender());

    assert_eq!(app.side_panel, SidePanelMode::None);
}

#[test]
fn up_exits_subagent_inspection_when_scrolled_to_top() {
    let mut app = subagent_app();

    app.handle_key_event(up(), &ws_sender());

    assert_eq!(app.side_panel, SidePanelMode::None);
}

#[test]
fn typing_is_ignored_in_subagent_view_only_mode() {
    let mut app = subagent_app();

    app.handle_key_event(char_key('a'), &ws_sender());
    app.handle_key_event(char_key('b'), &ws_sender());

    assert!(app.input.is_empty());
    assert_eq!(app.side_panel, SidePanelMode::Subagent(0));
}

#[test]
fn backspace_is_ignored_in_subagent_view_only_mode() {
    let mut app = subagent_app();
    let backspace = KeyEvent::new(KeyCode::Backspace, KeyModifiers::NONE);

    app.handle_key_event(backspace, &ws_sender());

    assert!(app.input.is_empty());
    assert_eq!(app.side_panel, SidePanelMode::Subagent(0));
}

#[test]
fn subagent_status_updates_on_completed_and_failed_events() {
    let mut app = App::new();
    let parent = SessionId::new();
    let child = SessionId::new();
    app.handle_server_message(
        WsServerMessage::Subscribed {
            session_id: Some(parent),
        },
        &ws_sender(),
    );
    app.handle_server_message(
        WsServerMessage::Event(SystemEvent::SubagentSpawned {
            parent_session_id: parent,
            child_session_id: child,
            call_id: None,
            agent: "researcher".to_string(),
            model_id: None,
        }),
        &ws_sender(),
    );
    assert_eq!(app.subagents[0].status, "running");

    app.handle_server_message(
        WsServerMessage::Event(SystemEvent::SubagentCompleted {
            parent_session_id: parent,
            child_session_id: child,
            success: true,
            summary: Some("Detailed child findings belong in its inspected session.".to_string()),
        }),
        &ws_sender(),
    );
    assert_eq!(app.subagents[0].status, "completed");
    assert!(
        app.transcript.items().is_empty(),
        "completion payload should not be duplicated into the parent transcript"
    );

    let failing = SessionId::new();
    app.handle_server_message(
        WsServerMessage::Event(SystemEvent::SubagentSpawned {
            parent_session_id: parent,
            child_session_id: failing,
            call_id: None,
            agent: "frontend-coder".to_string(),
            model_id: None,
        }),
        &ws_sender(),
    );
    app.handle_server_message(
        WsServerMessage::Event(SystemEvent::SubagentCompleted {
            parent_session_id: parent,
            child_session_id: failing,
            success: false,
            summary: None,
        }),
        &ws_sender(),
    );
    assert_eq!(app.subagents[1].status, "failed");
}

#[test]
fn resumed_child_reuses_its_card_and_restarts_its_timer() {
    for success in [true, false] {
        let mut app = App::new();
        let parent = SessionId::new();
        let child = SessionId::new();
        app.handle_server_message(
            WsServerMessage::Subscribed {
                session_id: Some(parent),
            },
            &ws_sender(),
        );
        app.transcript
            .push(crate::TranscriptItem::User("before child".into()));
        let card = crate::widgets::ToolCardState {
            tool_name: "spawn_agent".into(),
            subagent_session_id: Some(child),
            subagent_model_id: Some("wirellm/main".into()),
            completed: true,
            is_error: !success,
            subagent_elapsed: Some(std::time::Duration::from_secs(30)),
            ..Default::default()
        };
        app.transcript.push(crate::TranscriptItem::Assistant {
            content: String::new(),
            thinking: None,
            tools: vec![card],
            duration: None,
        });
        app.transcript
            .push(crate::TranscriptItem::User("after child".into()));
        app.subagents.push(SubagentInfo {
            session_id: child,
            agent: "coder".into(),
            status: if success { "completed" } else { "failed" }.into(),
        });
        app.subagent_views.entry(child).or_default().model_id = Some("wirellm/main".into());

        app.handle_server_message(
            WsServerMessage::Event(SystemEvent::SubagentSpawned {
                parent_session_id: parent,
                child_session_id: child,
                call_id: None,
                agent: "coder".into(),
                model_id: None,
            }),
            &ws_sender(),
        );

        assert_eq!(app.subagents.len(), 1);
        assert_eq!(app.subagents[0].status, "running");
        assert_eq!(
            app.transcript.items().len(),
            3,
            "resume must preserve card position"
        );
        let crate::TranscriptItem::Assistant { tools, .. } = &app.transcript.items()[1] else {
            panic!("the child card must remain at its original transcript position");
        };
        assert_eq!(tools.len(), 1, "resume must not append a duplicate card");
        assert!(!tools[0].completed);
        assert!(!tools[0].is_error);
        assert_eq!(tools[0].subagent_elapsed, None);
        assert!(tools[0].subagent_started_at.is_some());
        assert_eq!(tools[0].subagent_model_id.as_deref(), Some("wirellm/main"));
        assert!(app.subagent_views[&child].is_running);
        assert!(app.subagent_views[&child].subagent_started_at.is_some());
        assert_eq!(app.subagent_views[&child].subagent_elapsed, None);
        assert_eq!(
            app.subagent_views[&child].model_id.as_deref(),
            Some("wirellm/main")
        );
    }
}

#[test]
fn completion_invalidates_hydrated_child_history_for_open_panel_refresh() {
    let mut app = App::new();
    let parent = SessionId::new();
    let child = SessionId::new();
    app.active_session_id = Some(parent);
    app.subagents.push(SubagentInfo {
        session_id: child,
        agent: "coder".into(),
        status: "running".into(),
    });
    app.side_panel = SidePanelMode::Subagent(0);
    let view = app.subagent_views.entry(child).or_default();
    view.is_running = true;
    view.history_loaded = true;

    app.handle_server_message(
        WsServerMessage::Event(SystemEvent::SubagentCompleted {
            parent_session_id: parent,
            child_session_id: child,
            success: true,
            summary: Some("finished".into()),
        }),
        &ws_sender(),
    );

    assert_eq!(app.subagents[0].status, "completed");
    assert!(!app.subagent_views[&child].is_running);
    assert!(!app.subagent_views[&child].history_loaded);
}

#[test]
fn background_cards_wait_for_the_matching_child_to_finish() {
    let mut app = App::new();
    let parent = SessionId::new();
    let first_child = SessionId::new();
    let second_child = SessionId::new();
    let message_id = MessageId::new();
    let sender = ws_sender();
    app.handle_server_message(
        WsServerMessage::Subscribed {
            session_id: Some(parent),
        },
        &sender,
    );

    for call_id in ["background-1", "background-2"] {
        app.handle_server_message(
            WsServerMessage::Event(SystemEvent::ToolStarted {
                session_id: parent,
                message_id,
                call_id: call_id.to_string(),
                tool_name: "subagent".to_string(),
                arguments: Some(serde_json::json!({
                    "name": "coder",
                    "display_name": "Build Todo App",
                    "mode": "background",
                    "task": "Build a todo app",
                })),
            }),
            &sender,
        );
    }
    for (call_id, child_id, model_id) in [
        ("background-1", first_child, Some("anthropic/child-model")),
        ("background-2", second_child, None),
    ] {
        app.handle_server_message(
            WsServerMessage::Event(SystemEvent::SubagentSpawned {
                parent_session_id: parent,
                child_session_id: child_id,
                call_id: Some(call_id.to_string()),
                agent: "Build Todo App".to_string(),
                model_id: model_id.map(str::to_string),
            }),
            &sender,
        );
        app.handle_server_message(
            WsServerMessage::Event(SystemEvent::ToolCompleted {
                session_id: parent,
                message_id,
                call_id: call_id.to_string(),
                is_error: false,
                output: Some("Spawned child session".to_string()),
                images: Vec::new(),
            }),
            &sender,
        );
    }

    let pending = app.pending_assistant.as_ref().unwrap();
    assert_eq!(pending.tools.len(), 2);
    assert!(pending.tools.iter().all(|tool| !tool.card.completed));
    assert_eq!(pending.tools[0].card.subagent_session_id, Some(first_child));
    assert_eq!(
        pending.tools[1].card.subagent_session_id,
        Some(second_child)
    );
    assert_eq!(
        pending.tools[0].card.subagent_model(),
        Some("anthropic/child-model")
    );
    assert_eq!(pending.tools[1].card.subagent_model(), None);

    app.handle_server_message(
        WsServerMessage::Event(SystemEvent::SubagentCompleted {
            parent_session_id: parent,
            child_session_id: first_child,
            success: true,
            summary: None,
        }),
        &sender,
    );
    let tools = &app.pending_assistant.as_ref().unwrap().tools;
    assert!(tools[0].card.completed);
    assert!(!tools[0].card.is_error);
    assert!(!tools[1].card.completed);

    app.handle_server_message(
        WsServerMessage::Event(SystemEvent::SubagentCompleted {
            parent_session_id: parent,
            child_session_id: second_child,
            success: false,
            summary: None,
        }),
        &sender,
    );
    let tools = &app.pending_assistant.as_ref().unwrap().tools;
    assert!(tools[1].card.completed);
    assert!(tools[1].card.is_error);
}

#[test]
fn clicking_subagent_block_opens_subagent_session_and_arrow_up_returns_to_main_chat() {
    use crossterm::event::{MouseButton, MouseEvent, MouseEventKind};
    use mahcode_core::{MessageId, TokenUsage};

    let mut app = App::new();
    app.sidebar_visible = false;
    let parent = SessionId::new();
    let child = SessionId::new();
    let parent_msg = MessageId::new();
    let child_msg = MessageId::new();
    // Keep an earlier child in the list so the transcript card ordinal (0)
    // differs from the actual index of the child whose card is clicked (1).
    app.subagents.push(SubagentInfo {
        session_id: SessionId::new(),
        agent: "earlier-agent".to_string(),
        status: "completed".to_string(),
    });

    app.handle_server_message(
        WsServerMessage::Subscribed {
            session_id: Some(parent),
        },
        &ws_sender(),
    );
    app.handle_server_message(
        WsServerMessage::Event(SystemEvent::ToolStarted {
            session_id: parent,
            message_id: parent_msg,
            call_id: "call-1".to_string(),
            tool_name: "spawn_agent".to_string(),
            arguments: Some(serde_json::json!({
                "name": "coder",
                "prompt": "append AAA to hello.txt"
            })),
        }),
        &ws_sender(),
    );
    app.handle_server_message(
        WsServerMessage::Event(SystemEvent::SubagentSpawned {
            parent_session_id: parent,
            child_session_id: child,
            call_id: Some("call-1".to_string()),
            agent: "coder".to_string(),
            model_id: None,
        }),
        &ws_sender(),
    );
    // Stream child token deltas and token usage.
    app.handle_server_message(
        WsServerMessage::Event(SystemEvent::TokenDelta {
            session_id: child,
            message_id: child_msg,
            delta: "Working on hello.txt now...".to_string(),
        }),
        &ws_sender(),
    );
    app.handle_server_message(
        WsServerMessage::Event(SystemEvent::StepProgress {
            session_id: child,
            step_index: 0,
            token_usage: TokenUsage {
                cost_nanos: 0,
                list_cost_nanos: 0,
                input_tokens: 120,
                output_tokens: 45,
                ..Default::default()
            },
            duration_ms: 50,
        }),
        &ws_sender(),
    );

    // Render main chat so viewport coordinates are recorded.
    let buf = render_app(&app, Rect::new(0, 0, 100, 30));
    let main_text = buf_text(&buf);
    assert!(main_text.contains("Coder"));
    assert!(
        !main_text.contains("append AAA to hello.txt"),
        "the main transcript card no longer repeats the initial delegated prompt"
    );
    assert!(
        app.pending_assistant.as_ref().is_some_and(|pending| pending
            .tools
            .iter()
            .any(|tool| { tool.card.subagent_session_id == Some(child) })),
        "child ID should be attached to its pending tool card"
    );
    assert!(
        app.transcript.items().iter().any(|item| {
            matches!(item, crate::TranscriptItem::Assistant { tools, .. }
                if tools.iter().any(|tool| tool.subagent_session_id == Some(child)))
        }),
        "live transcript mirror must be refreshed with the child ID for click routing"
    );

    // Click on the subagent block (row 1 or 2 inside the transcript viewport).
    app.handle_mouse_event(MouseEvent {
        kind: MouseEventKind::Down(MouseButton::Left),
        column: 10,
        row: 2,
        modifiers: KeyModifiers::NONE,
    });
    app.handle_mouse_event(MouseEvent {
        kind: MouseEventKind::Up(MouseButton::Left),
        column: 10,
        row: 2,
        modifiers: KeyModifiers::NONE,
    });
    assert_eq!(
        app.side_panel,
        SidePanelMode::Subagent(1),
        "hint={:?}, subagents={:?}",
        app.status_hint,
        app.subagents
    );
    assert_eq!(app.subagents[1].session_id, child);

    // Render the opened subagent session: shows child streaming output, tokens, and view-only input.
    let sub_buf = render_app(&app, Rect::new(0, 0, 100, 30));
    let sub_text = buf_text(&sub_buf);
    assert!(sub_text.contains("Working on hello.txt now..."));
    assert!(sub_text.contains("165 cumulative tokens"));
    assert!(sub_text.contains("Current prompt context"));
    assert!(sub_text.contains("[Subagent session: view-only]"));

    // Press Arrow Up to return to the main chat.
    app.handle_key_event(up(), &ws_sender());
    assert_eq!(app.side_panel, SidePanelMode::None);
}

#[test]
fn child_session_status_running_revives_completed_subagent_in_tui() {
    let mut app = App::default();
    let parent = SessionId::new();
    let child = SessionId::new();
    let msg_id = MessageId::new();

    app.handle_server_message(
        WsServerMessage::Subscribed { session_id: Some(parent) },
        &ws_sender(),
    );
    app.handle_server_message(
        WsServerMessage::Event(SystemEvent::ToolStarted {
            session_id: parent,
            message_id: msg_id,
            call_id: "call-wake".to_string(),
            tool_name: "invoke_subagent".to_string(),
            arguments: Some(serde_json::json!({ "Role": "go-ts-coder", "Prompt": "Iter 1" })),
        }),
        &ws_sender(),
    );
    app.handle_server_message(
        WsServerMessage::Event(SystemEvent::SubagentSpawned {
            parent_session_id: parent,
            child_session_id: child,
            call_id: Some("call-wake".to_string()),
            agent: "go-ts-coder".to_string(),
            model_id: None,
        }),
        &ws_sender(),
    );
    app.handle_server_message(
        WsServerMessage::Event(SystemEvent::SubagentCompleted {
            parent_session_id: parent,
            child_session_id: child,
            success: true,
            summary: Some("Iter 1 done".to_string()),
        }),
        &ws_sender(),
    );
    assert_eq!(app.subagents[0].status, "completed");
    assert!(app.pending_assistant.as_ref().is_some_and(|p| p.tools[0].card.completed));

    // Parent wakes the completed child via SessionStatusChanged(Running).
    app.handle_server_message(
        WsServerMessage::Event(SystemEvent::SessionStatusChanged {
            session_id: child,
            status: mahcode_core::SessionStatus::Running,
        }),
        &ws_sender(),
    );
    assert_eq!(app.subagents[0].status, "running");
    assert!(app.pending_assistant.as_ref().is_some_and(|p| !p.tools[0].card.completed));
    assert!(app.subagent_views.get(&child).is_some_and(|v| v.is_running));
    let buf = render_app(&app, Rect::new(0, 0, 100, 30));
    let rendered = buf_text(&buf);
    assert!(rendered.contains("● invoke_subagent"), "expected running subagent card in chat: {rendered}");
}
