use std::time::Instant;

use crate::app::{PendingAssistant, PendingTool};
use crate::widgets::ToolCardState;
use crate::{App, TranscriptItem};
use mahcode_core::{MessageId, SessionId};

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
