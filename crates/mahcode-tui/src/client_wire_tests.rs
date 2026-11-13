//! Serialization tests for the TUI websocket wire protocol.

use std::time::Duration;

use crate::{TuiWsSender, WsClientConfig, WsCommand, WsServerMessage};
use mahcode_core::{MessageId, PermissionCapability, PermissionDecision, SessionId, SystemEvent};

#[test]
fn ws_command_serializes_with_command_tag() {
    let session_id = SessionId::new();
    let session_str = session_id.to_string();

    assert_eq!(
        serde_json::to_string(&WsCommand::Ping).expect("serializes"),
        r#"{"command":"ping"}"#
    );
    assert_eq!(
        serde_json::to_string(&WsCommand::Subscribe { session_id: None }).expect("serializes"),
        r#"{"command":"subscribe","session_id":null}"#
    );
    assert_eq!(
        serde_json::to_string(&WsCommand::Subscribe {
            session_id: Some(session_id),
        })
        .expect("serializes"),
        format!(r#"{{"command":"subscribe","session_id":"{session_str}"}}"#)
    );
    assert_eq!(
        serde_json::to_string(&WsCommand::Cancel { session_id }).expect("serializes"),
        format!(r#"{{"command":"cancel","session_id":"{session_str}"}}"#)
    );
    assert_eq!(
        serde_json::to_string(&WsCommand::SendMessage {
            session_id,
            content: "hello".into(),
            message_id: None,
            model: None,
        })
        .expect("serializes"),
        format!(
            r#"{{"command":"send_message","session_id":"{session_str}","content":"hello","model":null}}"#
        )
    );

    // Round-trip: explicit model survives serialization.
    let command: WsCommand = serde_json::from_str(
        r#"{"command":"send_message","session_id":"00000000-0000-0000-0000-000000000000","content":"hi","model":"main"}"#,
    )
    .expect("deserializes");
    assert!(
        matches!(
            command,
            WsCommand::SendMessage { ref content, ref model, .. }
                if content == "hi" && model.as_deref() == Some("main")
        ),
        "unexpected: {command:?}"
    );

    // Round-trip: missing model defaults to None.
    let command: WsCommand = serde_json::from_str(
        r#"{"command":"send_message","session_id":"00000000-0000-0000-0000-000000000000","content":"hi"}"#,
    )
    .expect("deserializes");
    assert!(
        matches!(command, WsCommand::SendMessage { ref content, ref model, .. } if content == "hi" && model.is_none()),
        "unexpected: {command:?}"
    );
}

#[test]
fn permission_wire_messages_preserve_request_and_scope() {
    let child = SessionId::new();
    let parent = SessionId::new();
    let message_id = MessageId::new();
    let command = WsCommand::AnswerPermission {
        session_id: child,
        request_id: "request-1".into(),
        decision: PermissionDecision::AllowDirectory,
    };
    let value = serde_json::to_value(command).expect("command serializes");
    assert_eq!(value["command"], "answer_permission");
    assert_eq!(value["session_id"], child.to_string());
    assert_eq!(value["request_id"], "request-1");
    assert_eq!(value["decision"], "allow_directory");

    let server_message = WsServerMessage::PermissionRequested {
        request_id: "request-1".into(),
        session_id: child,
        prompt_session_id: parent,
        message_id,
        call_id: "tool-1".into(),
        tool_name: "read".into(),
        canonical_target: std::path::PathBuf::from("/outside/file.txt"),
        suggested_directory: std::path::PathBuf::from("/outside"),
        capability: PermissionCapability::Read,
        detail: None,
    };
    let json = serde_json::to_string(&server_message).expect("event serializes");
    let decoded: WsServerMessage = serde_json::from_str(&json).expect("event deserializes");
    assert_eq!(decoded, server_message);
}

#[test]
fn ws_server_message_serializes_with_kind_tag() {
    assert_eq!(
        serde_json::to_string(&WsServerMessage::Pong).expect("serializes"),
        r#"{"kind":"pong"}"#
    );
    let id = MessageId::new();
    let accepted = serde_json::to_string(&WsServerMessage::MessageAccepted { message_id: id })
        .expect("accepted message serializes");
    assert_eq!(
        serde_json::from_str::<WsServerMessage>(&accepted).unwrap(),
        WsServerMessage::MessageAccepted { message_id: id }
    );
    assert_eq!(
        serde_json::to_string(&WsServerMessage::Subscribed { session_id: None })
            .expect("serializes"),
        r#"{"kind":"subscribed","session_id":null}"#
    );
    assert_eq!(
        serde_json::to_string(&WsServerMessage::Error {
            message: "boom".into(),
        })
        .expect("serializes"),
        r#"{"kind":"error","message":"boom"}"#
    );

    let message: WsServerMessage =
        serde_json::from_str(r#"{"kind":"pong"}"#).expect("deserializes");
    assert!(matches!(message, WsServerMessage::Pong));

    let message: WsServerMessage = serde_json::from_str(
        r#"{"kind":"event","type":"thinking_delta","session_id":"00000000-0000-0000-0000-000000000000","message_id":"00000000-0000-0000-0000-000000000000","delta":"tok"}"#,
    )
    .expect("event deserializes");
    assert!(matches!(
        message,
        WsServerMessage::Event(SystemEvent::ThinkingDelta { .. })
    ));
}

#[test]
fn default_config_points_at_daemon() {
    let config = WsClientConfig::default();
    assert_eq!(config.url, "ws://127.0.0.1:4040/api/ws");
    assert_eq!(config.session_id, None);
    assert_eq!(config.reconnect_interval, Duration::from_secs(2));
}

#[test]
fn exported_types_are_send_sync_and_static() {
    fn assert_send_sync_static<T: Send + Sync + 'static>() {}

    assert_send_sync_static::<WsClientConfig>();
    assert_send_sync_static::<WsCommand>();
    assert_send_sync_static::<WsServerMessage>();
    assert_send_sync_static::<TuiWsSender>();
}
