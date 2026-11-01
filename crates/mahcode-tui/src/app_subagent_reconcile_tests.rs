use std::time::Instant;

use crate::app::{PendingAssistant, PendingTool};
use crate::widgets::ToolCardState;
use crate::{App, TranscriptItem, TuiWsSender, WsServerMessage};
use mahcode_core::{MessageId, SessionId, SystemEvent, TokenUsage};

fn ws_sender() -> TuiWsSender {
    let (tx, _rx) = tokio::sync::mpsc::unbounded_channel();
    TuiWsSender::test_new(tx)
}

#[test]
fn restoring_child_summary_creates_one_custom_card_and_reconciles_status() {
    let child_id = SessionId::new();
    let mut app = App::new();

    app.restore_child_summary(
        child_id,
        "typescript-coder".into(),
        "running".into(),
        Some("Add localStorage persistence".into()),
    );
    app.restore_child_summary(
        child_id,
        "typescript-coder".into(),
        "completed".into(),
        Some("Add localStorage persistence".into()),
    );

    assert_eq!(app.subagents.len(), 1);
    assert_eq!(app.subagents[0].status, "completed");
    assert!(!app.subagent_views[&child_id].is_running);
    let cards = app
        .transcript
        .items()
        .iter()
        .filter_map(|item| match item {
            TranscriptItem::Assistant { tools, .. } => Some(tools),
            _ => None,
        })
        .flatten()
        .filter(|tool| tool.subagent_session_id == Some(child_id))
        .collect::<Vec<_>>();
    assert_eq!(cards.len(), 1);
    assert_eq!(cards[0].subagent_name(), "typescript-coder");
    assert_eq!(
        cards[0].subagent_prompt(),
        Some("Add localStorage persistence")
    );
    assert!(cards[0].completed);
    assert!(!cards[0].is_error);
}

#[test]
fn restored_summary_links_unique_persisted_foreground_call_by_prompt() {
    let child_id = SessionId::new();
    let mut app = App::new();
    let card = ToolCardState::subagent("typescript-coder", "Add localStorage persistence");
    let item_index = app.transcript.push(TranscriptItem::Assistant {
        content: "Delegating the work".into(),
        thinking: None,
        tools: vec![card.clone()],
        duration: Some(std::time::Duration::from_secs(1)),
    });

    app.restore_child_summary(
        child_id,
        "typescript-coder".into(),
        "completed".into(),
        Some("Add localStorage persistence".into()),
    );

    let TranscriptItem::Assistant { tools, .. } = &app.transcript.items()[item_index] else {
        panic!("original foreground tool row remains in place");
    };
    assert_eq!(tools.len(), 1);
    assert_eq!(tools[0].subagent_session_id, Some(child_id));
    assert!(tools[0].completed);
    assert!(!tools[0].is_error);
    assert_eq!(app.subagents.len(), 1);
}

#[test]
fn restored_summary_links_call_when_child_title_falls_back_to_agent_name() {
    let child_id = SessionId::new();
    let mut app = App::new();
    let card = ToolCardState::subagent("typescript-coder", "Add localStorage persistence");
    let item_index = app.transcript.push(TranscriptItem::Assistant {
        content: String::new(),
        thinking: None,
        tools: vec![card],
        duration: Some(std::time::Duration::from_secs(1)),
    });

    app.restore_child_summary(
        child_id,
        "typescript-coder".into(),
        "completed".into(),
        Some("typescript-coder".into()),
    );

    let TranscriptItem::Assistant { tools, .. } = &app.transcript.items()[item_index] else {
        panic!("original foreground tool row remains in place");
    };
    assert_eq!(tools.len(), 1);
    assert_eq!(tools[0].subagent_session_id, Some(child_id));
    assert!(tools[0].completed);
}

#[test]
fn stale_running_child_summary_does_not_regress_live_completion() {
    let child_id = SessionId::new();
    let mut app = App::new();

    app.restore_child_summary(
        child_id,
        "typescript-coder".into(),
        "completed".into(),
        Some("Add localStorage persistence".into()),
    );
    app.restore_child_summary(
        child_id,
        "typescript-coder".into(),
        "running".into(),
        Some("Add localStorage persistence".into()),
    );

    assert_eq!(app.subagents[0].status, "completed");
    assert!(!app.subagent_views[&child_id].is_running);
    let TranscriptItem::Assistant { tools, .. } = &app.transcript.items()[0] else {
        panic!("child card exists");
    };
    assert!(tools[0].completed);
    assert!(!tools[0].is_error);
}

#[test]
fn authoritative_running_summary_advances_unknown_child_to_animated_state() {
    let child_id = SessionId::new();
    let mut app = App::new();

    app.restore_child_summary(
        child_id,
        "typescript-coder".into(),
        "unknown".into(),
        Some("Add localStorage persistence".into()),
    );
    app.restore_child_summary(
        child_id,
        "typescript-coder".into(),
        "running".into(),
        Some("Add localStorage persistence".into()),
    );

    assert_eq!(app.subagents[0].status, "running");
    assert!(app.subagent_views[&child_id].is_running);
    let TranscriptItem::Assistant { tools, .. } = &app.transcript.items()[0] else {
        panic!("child card exists");
    };
    assert!(!tools[0].completed);
    assert!(!tools[0].is_error);
}

#[test]
fn durable_report_preserves_live_pending_assistant_and_settles_its_card() {
    let parent_id = SessionId::new();
    let child_id = SessionId::new();
    let mut app = App::new();
    app.active_session_id = Some(parent_id);
    app.subagents.push(crate::SubagentInfo {
        session_id: child_id,
        agent: "Todo App Builder".into(),
        status: "running".into(),
    });
    app.subagent_views.entry(child_id).or_default().is_running = true;

    let mut card = ToolCardState::subagent("coder", "Implement the feature");
    card.subagent_session_id = Some(child_id);
    let transcript_index = app.transcript.push(TranscriptItem::Assistant {
        content: "Live assistant text".into(),
        thinking: None,
        tools: vec![card.clone()],
        duration: None,
    });
    app.pending_assistant = Some(PendingAssistant {
        message_id: MessageId::new(),
        content: "Live assistant text".into(),
        thinking: None,
        tools: vec![PendingTool {
            call_id: "child-call".into(),
            card,
        }],
        transcript_index,
        started_at: Instant::now(),
    });

    app.reconcile_subagent_report(child_id, "coder".into(), "Feature completed".into(), true);

    assert_eq!(app.subagents.len(), 1);
    assert_eq!(app.subagents[0].session_id, child_id);
    assert_eq!(app.subagents[0].agent, "Todo App Builder");
    assert_eq!(app.subagents[0].status, "completed");
    assert!(!app.subagent_views[&child_id].is_running);
    let Some(TranscriptItem::Assistant { content, tools, .. }) =
        app.transcript.items().get(transcript_index)
    else {
        panic!("live assistant row remains at its original index");
    };
    assert_eq!(content, "Live assistant text");
    assert_eq!(tools.len(), 1);
    assert_eq!(tools[0].subagent_session_id, Some(child_id));
    assert!(tools[0].completed);
    assert!(!tools[0].is_error);
    assert_eq!(
        app.pending_assistant.as_ref().unwrap().transcript_index,
        transcript_index
    );
}

#[test]
fn durable_success_replaces_unknown_cold_start_status_with_report_summary() {
    let child_id = SessionId::new();
    let mut app = App::new();
    app.subagents.push(crate::SubagentInfo {
        session_id: child_id,
        agent: "Todo App Builder".into(),
        status: "unknown".into(),
    });
    let mut card =
        ToolCardState::subagent("coder", "Create a todo list").with_unknown_subagent_status();
    card.arguments["mode"] = serde_json::Value::String("background".into());
    card.subagent_session_id = Some(child_id);
    let transcript_index = app.transcript.push(TranscriptItem::Assistant {
        content: String::new(),
        thinking: None,
        tools: vec![card],
        duration: None,
    });

    app.reconcile_subagent_report(child_id, "coder".into(), "Todo list completed".into(), true);

    assert_eq!(app.subagents[0].agent, "Todo App Builder");
    assert_eq!(app.subagents[0].status, "completed");
    let Some(TranscriptItem::Assistant { tools, .. }) =
        app.transcript.items().get(transcript_index)
    else {
        panic!("cold-start transcript row remains available");
    };
    assert_eq!(tools.len(), 1);
    assert_eq!(tools[0].output.as_deref(), Some("Todo list completed"));
    assert!(tools[0].completed);
    assert!(!tools[0].is_error);
    assert!(!tools[0].subagent_status_unknown());
}

#[test]
fn durable_report_finalizes_live_child_stream_before_history_hydration() {
    let child_id = SessionId::new();
    let other_parent_id = SessionId::new();
    let message_id = MessageId::new();
    let mut app = App::new();
    app.active_session_id = Some(other_parent_id);
    app.subagents.push(crate::SubagentInfo {
        session_id: child_id,
        agent: "coder".into(),
        status: "running".into(),
    });
    app.subagent_views.entry(child_id).or_default().is_running = true;

    app.handle_server_message(
        WsServerMessage::Event(SystemEvent::TokenDelta {
            session_id: child_id,
            message_id,
            delta: "streamed child output".into(),
        }),
        &ws_sender(),
    );
    app.handle_server_message(
        WsServerMessage::Event(SystemEvent::ToolStarted {
            session_id: child_id,
            message_id,
            call_id: "read-call".into(),
            tool_name: "read".into(),
            arguments: Some(serde_json::json!({"path": "src/lib.rs"})),
        }),
        &ws_sender(),
    );
    app.handle_server_message(
        WsServerMessage::Event(SystemEvent::ToolCompleted {
            session_id: child_id,
            message_id,
            call_id: "read-call".into(),
            is_error: false,
            output: Some("live tool output".into()),
        }),
        &ws_sender(),
    );

    app.reconcile_subagent_report(
        child_id,
        "coder".into(),
        "Durable completion summary".into(),
        true,
    );

    let view = &app.subagent_views[&child_id];
    assert!(!view.is_running);
    assert!(view.pending_assistant.is_none());
    assert!(matches!(
        view.transcript.items().last(),
        Some(TranscriptItem::Assistant { content, tools, .. })
            if content == "streamed child output"
                && tools.len() == 1
                && tools[0].output.as_deref() == Some("live tool output")
    ));

    assert!(app.hydrate_subagent_view(
        child_id,
        vec![
            TranscriptItem::User("persisted prompt".into()),
            TranscriptItem::Assistant {
                content: "persisted final output".into(),
                thinking: None,
                tools: Vec::new(),
                duration: None,
            },
        ],
        TokenUsage {
            input_tokens: 2_000,
            output_tokens: 500,
            ..Default::default()
        },
        Some(2_000),
        Some("vendor/child-model".into()),
    ));
    let view = &app.subagent_views[&child_id];
    assert!(view.history_loaded);
    assert_eq!(view.token_usage.total(), 2_500);
    assert_eq!(view.current_prompt_input_tokens, Some(2_000));
    assert!(matches!(
        view.transcript.items().last(),
        Some(TranscriptItem::Assistant { content, .. }) if content == "persisted final output"
    ));
}
