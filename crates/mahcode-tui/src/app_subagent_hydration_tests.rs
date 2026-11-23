use crate::{App, TranscriptItem, TuiWsSender, WsServerMessage};
use mahcode_core::{MessageId, SessionId, SystemEvent, TokenUsage};

fn ws_sender() -> TuiWsSender {
    let (tx, _rx) = tokio::sync::mpsc::unbounded_channel();
    TuiWsSender::test_new(tx)
}

#[test]
fn hydrated_child_model_is_reflected_on_its_parent_transcript_card() {
    let child_id = SessionId::new();
    let mut app = App::new();
    let mut card = crate::widgets::ToolCardState::subagent("coder", "private task");
    card.arguments["mode"] = serde_json::json!("background");
    card.subagent_session_id = Some(child_id);
    app.transcript.push(TranscriptItem::Assistant {
        content: String::new(),
        thinking: None,
        tools: vec![card],
        duration: None,
    });

    app.hydrate_subagent_view(
        child_id,
        Vec::new(),
        TokenUsage::default(),
        None,
        Some("anthropic/claude-sonnet-4".into()),
    );

    let TranscriptItem::Assistant { tools, .. } = &app.transcript.items()[0] else {
        panic!("expected parent assistant transcript item");
    };
    assert_eq!(tools[0].subagent_model(), Some("anthropic/claude-sonnet-4"));
}

#[test]
fn persisted_child_history_restores_transcript_and_usage() {
    let child_id = SessionId::new();
    let mut app = App::new();
    let restored = app.hydrate_subagent_view(
        child_id,
        vec![
            TranscriptItem::User("implement persistence".into()),
            TranscriptItem::Assistant {
                content: "Done".into(),
                thinking: None,
                tools: Vec::new(),
                duration: None,
            },
        ],
        TokenUsage {
            cost_nanos: 0,
            list_cost_nanos: 0,
            input_tokens: 120,
            output_tokens: 45,
            ..Default::default()
        },
        Some(120),
        Some("openai/gpt-5".into()),
    );

    assert!(restored);
    let view = &app.subagent_views[&child_id];
    assert!(view.history_loaded);
    assert_eq!(view.transcript.items().len(), 2);
    assert_eq!(view.token_usage.total(), 165);
    assert_eq!(view.current_prompt_input_tokens, Some(120));
    assert_eq!(view.model_id.as_deref(), Some("openai/gpt-5"));
}

#[test]
fn stale_history_response_does_not_replace_live_assistant_stream() {
    let child_id = SessionId::new();
    let message_id = MessageId::new();
    let mut app = App::new();
    app.subagents.push(crate::SubagentInfo {
        session_id: child_id,
        agent: "coder".into(),
        status: "running".into(),
    });
    app.handle_server_message(
        WsServerMessage::Event(SystemEvent::TokenDelta {
            session_id: child_id,
            message_id,
            delta: "live answer".into(),
        }),
        &ws_sender(),
    );

    let restored = app.hydrate_subagent_view(
        child_id,
        vec![TranscriptItem::User("old snapshot".into())],
        TokenUsage::default(),
        None,
        None,
    );

    assert!(!restored);
    let view = &app.subagent_views[&child_id];
    assert!(matches!(
        view.transcript.items().last(),
        Some(TranscriptItem::Assistant { content, .. }) if content == "live answer"
    ));
    assert!(!view.history_loaded);
}

#[test]
fn live_usage_survives_hydration_while_child_model_metadata_is_applied() {
    let child_id = SessionId::new();
    let mut app = App::new();
    app.subagents.push(crate::SubagentInfo {
        session_id: child_id,
        agent: "coder".into(),
        status: "running".into(),
    });
    let view = app.subagent_views.entry(child_id).or_default();
    view.is_running = true;
    view.model_id = Some("vendor/live-model".into());
    view.transcript
        .push(TranscriptItem::User("live task prompt".into()));
    app.handle_server_message(
        WsServerMessage::Event(SystemEvent::StepProgress {
            session_id: child_id,
            step_index: 0,
            token_usage: TokenUsage {
                cost_nanos: 0,
                list_cost_nanos: 0,
                input_tokens: 800,
                output_tokens: 35,
                ..Default::default()
            },
            duration_ms: 50,
        }),
        &ws_sender(),
    );

    let restored = app.hydrate_subagent_view(
        child_id,
        vec![TranscriptItem::User("stale prompt".into())],
        TokenUsage {
            cost_nanos: 0,
            list_cost_nanos: 0,
            input_tokens: 9_000,
            output_tokens: 2_000,
            ..Default::default()
        },
        Some(9_000),
        Some("vendor/explicit-child-model".into()),
    );

    assert!(!restored);
    let view = &app.subagent_views[&child_id];
    assert_eq!(view.token_usage.total(), 835);
    assert_eq!(view.current_prompt_input_tokens, Some(800));
    assert_eq!(
        view.model_id.as_deref(),
        Some("vendor/explicit-child-model")
    );
    assert!(matches!(
        view.transcript.items().first(),
        Some(TranscriptItem::User(text)) if text == "live task prompt"
    ));
}

#[test]
fn child_step_progress_tracks_current_prompt_input_tokens() {
    let child_id = SessionId::new();
    let mut app = App::new();
    app.subagents.push(crate::SubagentInfo {
        session_id: child_id,
        agent: "coder".into(),
        status: "running".into(),
    });

    app.handle_server_message(
        WsServerMessage::Event(SystemEvent::StepProgress {
            session_id: child_id,
            step_index: 0,
            token_usage: TokenUsage {
                cost_nanos: 0,
                list_cost_nanos: 0,
                input_tokens: 800,
                output_tokens: 35,
                ..Default::default()
            },
            duration_ms: 50,
        }),
        &ws_sender(),
    );

    let view = &app.subagent_views[&child_id];
    assert_eq!(view.current_prompt_input_tokens, Some(800));
    assert_eq!(view.token_usage.total(), 835);
}

#[test]
fn subagent_completion_finalizes_live_row_before_persisted_history_hydration() {
    let parent_id = SessionId::new();
    let child_id = SessionId::new();
    let message_id = MessageId::new();
    let mut app = App::new();
    app.active_session_id = Some(parent_id);
    app.handle_server_message(
        WsServerMessage::Event(SystemEvent::SubagentSpawned {
            parent_session_id: parent_id,
            child_session_id: child_id,
            call_id: None,
            agent: "coder".into(),
            model_id: None,
        }),
        &ws_sender(),
    );
    app.handle_server_message(
        WsServerMessage::Event(SystemEvent::TokenDelta {
            session_id: child_id,
            message_id,
            delta: "live child result".into(),
        }),
        &ws_sender(),
    );
    app.handle_server_message(
        WsServerMessage::Event(SystemEvent::ToolStarted {
            session_id: child_id,
            message_id,
            call_id: "tool-1".into(),
            tool_name: "read".into(),
            arguments: Some(serde_json::json!({"path": "src/lib.rs"})),
        }),
        &ws_sender(),
    );
    app.handle_server_message(
        WsServerMessage::Event(SystemEvent::ToolCompleted {
            session_id: child_id,
            message_id,
            call_id: "tool-1".into(),
            is_error: false,
            output: Some("source contents".into()),
            images: Vec::new(),
        }),
        &ws_sender(),
    );
    app.handle_server_message(
        WsServerMessage::Event(SystemEvent::SubagentCompleted {
            parent_session_id: parent_id,
            child_session_id: child_id,
            success: true,
            summary: Some("completed".into()),
        }),
        &ws_sender(),
    );

    let view = &app.subagent_views[&child_id];
    assert!(!view.is_running);
    assert!(view.pending_assistant.is_none());
    assert!(matches!(
        view.transcript.items().last(),
        Some(TranscriptItem::Assistant { content, tools, .. })
            if content == "live child result"
                && tools.len() == 1
                && tools[0].output.as_deref() == Some("source contents")
    ));

    let hydrated = app.hydrate_subagent_view(
        child_id,
        vec![
            TranscriptItem::User("persisted child prompt".into()),
            TranscriptItem::Assistant {
                content: "persisted final result".into(),
                thinking: None,
                tools: Vec::new(),
                duration: None,
            },
        ],
        TokenUsage {
            cost_nanos: 0,
            list_cost_nanos: 0,
            input_tokens: 1_200,
            output_tokens: 300,
            ..Default::default()
        },
        Some(1_200),
        Some("vendor/child-model".into()),
    );

    assert!(hydrated);
    let view = &app.subagent_views[&child_id];
    assert!(view.history_loaded);
    assert_eq!(view.transcript.items().len(), 2);
    assert_eq!(view.token_usage.total(), 1_500);
    assert_eq!(view.current_prompt_input_tokens, Some(1_200));
    assert_eq!(view.model_id.as_deref(), Some("vendor/child-model"));
}
