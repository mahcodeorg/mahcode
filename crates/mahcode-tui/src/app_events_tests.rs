//! Unit tests for `App::handle_server_message` event handling.

use super::*;
use crate::modals::ModelSummary;
use crate::WsServerMessage;
use mahcode_core::{SessionId, SystemEvent};

fn ws_sender() -> TuiWsSender {
    let (tx, _rx) = tokio::sync::mpsc::unbounded_channel();
    TuiWsSender::test_new(tx)
}

fn sample_models() -> Vec<ModelSummary> {
    vec![
        ModelSummary {
            id: "opencode-go/glm-5.3-flash".to_string(),
            provider: "opencode-go".to_string(),
            name: "GLM 5.3 Flash".to_string(),
            context_window_tokens: None,
        },
        ModelSummary {
            id: "anthropic/claude-sonnet-4".to_string(),
            provider: "anthropic".to_string(),
            name: "Claude Sonnet 4".to_string(),
            context_window_tokens: None,
        },
    ]
}

#[test]
fn session_model_changed_updates_known_model_and_variant() {
    let mut app = App::new();
    let session_id = SessionId::new();
    app.active_session_id = Some(session_id);
    app.available_models = sample_models();

    app.handle_server_message(
        WsServerMessage::Event(SystemEvent::SessionModelChanged {
            session_id,
            selected_model: Some("opencode-go/glm-5.3-flash#high".to_string()),
        }),
        &ws_sender(),
    );

    assert_eq!(
        app.active_model.as_deref(),
        Some("opencode-go/glm-5.3-flash#high")
    );
    assert_eq!(app.input.model_label, "opencode-go / GLM 5.3 Flash");

    app.handle_server_message(
        WsServerMessage::Event(SystemEvent::SessionModelChanged {
            session_id,
            selected_model: Some("anthropic/claude-sonnet-4".to_string()),
        }),
        &ws_sender(),
    );

    assert_eq!(
        app.active_model.as_deref(),
        Some("anthropic/claude-sonnet-4")
    );
    assert_eq!(app.input.model_label, "Anthropic / Claude Sonnet 4");
}

#[test]
fn session_model_changed_formats_unknown_external_model_and_clears_none() {
    let mut app = App::new();
    let session_id = SessionId::new();
    app.active_session_id = Some(session_id);
    app.available_models = sample_models();

    app.handle_server_message(
        WsServerMessage::Event(SystemEvent::SessionModelChanged {
            session_id,
            selected_model: Some("openai/gpt-5.4".to_string()),
        }),
        &ws_sender(),
    );
    assert_eq!(app.active_model.as_deref(), Some("openai/gpt-5.4"));
    assert_eq!(app.input.model_label, "OpenAI / gpt-5.4");

    app.handle_server_message(
        WsServerMessage::Event(SystemEvent::SessionModelChanged {
            session_id,
            selected_model: Some("custom-local-model".to_string()),
        }),
        &ws_sender(),
    );
    assert_eq!(app.active_model.as_deref(), Some("custom-local-model"));
    assert_eq!(app.input.model_label, "custom-local-model");

    app.handle_server_message(
        WsServerMessage::Event(SystemEvent::SessionModelChanged {
            session_id,
            selected_model: None,
        }),
        &ws_sender(),
    );
    assert_eq!(app.active_model, None);
    assert_eq!(app.input.model_label, "");
}

#[test]
fn session_model_changed_ignores_other_sessions() {    let mut app = App::new();
    let active_id = SessionId::new();
    let other_id = SessionId::new();
    app.active_session_id = Some(active_id);
    app.available_models = sample_models();
    app.active_model = Some("anthropic/claude-sonnet-4".to_string());
    app.input.model_label = "Anthropic / Claude Sonnet 4".to_string();

    app.handle_server_message(
        WsServerMessage::Event(SystemEvent::SessionModelChanged {
            session_id: other_id,
            selected_model: Some("openai/gpt-5.4".to_string()),
        }),
        &ws_sender(),
    );

    assert_eq!(
        app.active_model.as_deref(),
        Some("anthropic/claude-sonnet-4")
    );
    assert_eq!(app.input.model_label, "Anthropic / Claude Sonnet 4");
}

/// Runs one streaming step with a finished and an abandoned tool call, then
/// closes the turn and returns the assistant item.
fn turn_with_abandoned_tool(finish_turn: impl Fn(&mut App, SessionId, MessageId, &TuiWsSender)) -> Vec<TranscriptItem> {
    let mut app = App::new();
    let session_id = SessionId::new();
    let message_id = MessageId::new();
    app.active_session_id = Some(session_id);
    let sender = ws_sender();
    for (call_id, tool_name) in [("c1", "read"), ("c2", "shell")] {
        app.handle_server_message(
            WsServerMessage::Event(SystemEvent::ToolStarted {
                session_id,
                message_id,
                call_id: call_id.to_string(),
                tool_name: tool_name.to_string(),
                arguments: None,
            }),
            &sender,
        );
    }
    // Only the first call reports back; `c2` is abandoned by the turn.
    app.handle_server_message(
        WsServerMessage::Event(SystemEvent::ToolCompleted {
            session_id,
            message_id,
            call_id: "c1".to_string(),
            is_error: false,
            output: Some("fn main".to_string()),
            images: Vec::new(),
        }),
        &sender,
    );

    finish_turn(&mut app, session_id, message_id, &sender);
    app.transcript.items
}

fn tools_of(items: &[TranscriptItem]) -> &Vec<ToolCardState> {
    items
        .iter()
        .rev()
        .find_map(|item| match item {
            TranscriptItem::Assistant { tools, .. } => Some(tools),
            _ => None,
        })
        .expect("an assistant item")
}

#[test]
fn abandoned_tool_card_is_closed_as_interrupted_at_turn_end() {
    let items = turn_with_abandoned_tool(|app, session_id, _, sender| {
        app.handle_server_message(
            WsServerMessage::Event(SystemEvent::TurnCompleted { session_id, duration_ms: 10 }),
            sender,
        );
    });

    let tools = tools_of(&items);
    assert_eq!(tools.len(), 2);
    // The answered call keeps its normal success state.
    assert!(tools[0].completed);
    assert!(!tools[0].interrupted);
    // The abandoned call must not spin forever, and must not claim success.
    assert!(tools[1].completed, "abandoned card stays open without the sweep");
    assert!(tools[1].interrupted, "abandoned card must be marked interrupted");
    assert!(!tools[1].is_error, "an abandoned call is not a failure");
}

#[test]
fn abandoned_tool_card_is_closed_as_interrupted_on_error() {
    let items = turn_with_abandoned_tool(|app, session_id, _, sender| {
        app.handle_server_message(
            WsServerMessage::Event(SystemEvent::ErrorOccurred {
                session_id: Some(session_id),
                message: "provider died".to_string(),
            }),
            sender,
        );
    });

    let tools = tools_of(&items);
    assert!(tools[1].completed);
    assert!(tools[1].interrupted);
    assert!(!tools[1].is_error);
}
