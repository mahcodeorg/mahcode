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
fn session_model_changed_ignores_other_sessions() {
    let mut app = App::new();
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
