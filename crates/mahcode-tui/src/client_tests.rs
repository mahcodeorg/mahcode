//! Integration-style tests for [`crate::client`].
//!
//! Every test binds a real TCP listener and performs a genuine WebSocket
//! handshake (server side via [`tokio_tungstenite::accept_async`], client
//! side via [`TuiWsClient`]), so the suite exercises framing, JSON
//! (de)serialization, auto-subscription, and reconnect behavior against a
//! live socket — no mocks.
//!
//! Tests live in this sibling file per the project's mandatory test-separation
//! rule: never at the bottom of `client.rs`.

use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use tokio::net::TcpListener;
use tokio::time::timeout;
use tokio_tungstenite::accept_async;
use tokio_tungstenite::tungstenite::protocol::Message as TungsteniteMessage;

use super::*;
use mahcode_core::{MessageId, PermissionCapability, PermissionDecision, SessionId, SystemEvent};

// ---------------------------------------------------------------------------
// Harness
// ---------------------------------------------------------------------------

/// Bind an ephemeral TCP listener and return its `ws://127.0.0.1:port/api/ws`
/// URL together with the listener.
async fn listen() -> (String, TcpListener) {
    let listener = TcpListener::bind("127.0.0.1:0")
        .await
        .expect("ephemeral listener binds");
    let addr = listener.local_addr().expect("local address is readable");
    (format!("ws://{addr}/api/ws"), listener)
}

/// Read the next text frame from `ws`, ignoring non-text frames.
async fn read_text_frame<R, E>(ws: &mut R) -> String
where
    R: StreamExt<Item = Result<TungsteniteMessage, E>> + Unpin,
    E: std::fmt::Debug,
{
    loop {
        match ws.next().await {
            Some(Ok(TungsteniteMessage::Text(payload))) => return payload.to_string(),
            Some(Ok(TungsteniteMessage::Close(_))) => {
                panic!("server-side websocket closed unexpectedly")
            }
            Some(Ok(_)) => continue,
            Some(Err(error)) => panic!("websocket read error: {error:?}"),
            None => panic!("websocket stream ended"),
        }
    }
}

/// Send one JSON text frame.
async fn send_frame<W>(ws: &mut W, payload: &str)
where
    W: SinkExt<TungsteniteMessage> + Unpin,
    W::Error: std::fmt::Debug,
{
    ws.send(TungsteniteMessage::text(payload.to_string()))
        .await
        .expect("frame sends");
}

/// Accept one connection on `listener`, perform the server handshake, and
/// return the stream.
async fn accept(
    listener: &TcpListener,
) -> tokio_tungstenite::WebSocketStream<tokio::net::TcpStream> {
    let (stream, _) = listener
        .accept()
        .await
        .expect("incoming connection accepts");
    accept_async(stream)
        .await
        .expect("websocket handshake completes")
}

// ---------------------------------------------------------------------------
// Wire-format tests
// ---------------------------------------------------------------------------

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

// ---------------------------------------------------------------------------
// Live-socket tests
// ---------------------------------------------------------------------------

#[tokio::test]
async fn ping_receives_pong() {
    let (url, listener) = listen().await;
    let config = WsClientConfig {
        url,
        ..Default::default()
    };
    let mut client = TuiWsClient::connect(config).await.expect("client connects");
    let sender = client.sender();

    let handle = tokio::spawn(async move {
        let mut ws = accept(&listener).await;
        let frame = read_text_frame(&mut ws).await;
        let command: WsCommand = serde_json::from_str(&frame).expect("command is JSON");
        assert!(matches!(command, WsCommand::Subscribe { session_id: None }));
        send_frame(
            &mut ws,
            &serde_json::to_string(&WsServerMessage::Subscribed { session_id: None }).unwrap(),
        )
        .await;
        let frame = read_text_frame(&mut ws).await;
        let command: WsCommand = serde_json::from_str(&frame).expect("command is JSON");
        assert!(matches!(command, WsCommand::Ping), "unexpected: {frame}");
        send_frame(&mut ws, r#"{"kind":"pong"}"#).await;
    });

    sender.send(WsCommand::Ping);
    let subscribed = timeout(Duration::from_secs(5), client.next())
        .await
        .expect("subscription acknowledgment arrives");
    assert!(matches!(
        subscribed,
        Some(WsServerMessage::Subscribed { .. })
    ));
    let message = timeout(Duration::from_secs(5), client.next())
        .await
        .expect("pong arrives within timeout");
    assert!(matches!(message, Some(WsServerMessage::Pong)));

    drop(client);
    timeout(Duration::from_secs(5), handle)
        .await
        .expect("server task completes")
        .expect("server task did not panic");
}

#[tokio::test]
async fn subscribe_receives_ack_and_auto_subscribes() {
    let session_id = SessionId::new();
    let (url, listener) = listen().await;
    let config = WsClientConfig {
        url,
        session_id: Some(session_id),
        ..Default::default()
    };
    let mut client = TuiWsClient::connect(config).await.expect("client connects");

    let handle = tokio::spawn(async move {
        let mut ws = accept(&listener).await;
        // The client must subscribe automatically upon connecting.
        let frame = read_text_frame(&mut ws).await;
        let command: WsCommand = serde_json::from_str(&frame).expect("command is JSON");
        assert!(
            matches!(command, WsCommand::Subscribe { session_id: Some(id) } if id == session_id),
            "unexpected: {frame}"
        );
        let ack = serde_json::to_string(&WsServerMessage::Subscribed {
            session_id: Some(session_id),
        })
        .expect("ack serializes");
        send_frame(&mut ws, &ack).await;
    });

    let message = timeout(Duration::from_secs(5), client.next())
        .await
        .expect("subscribed ack arrives");
    assert!(
        matches!(message, Some(WsServerMessage::Subscribed { session_id: Some(id) }) if id == session_id)
    );

    drop(client);
    timeout(Duration::from_secs(5), handle)
        .await
        .expect("server task completes")
        .expect("server task did not panic");
}

#[tokio::test]
async fn subscribe_auto_subscribes_with_none_when_no_session_configured() {
    let (url, listener) = listen().await;
    let config = WsClientConfig {
        url,
        session_id: None,
        ..Default::default()
    };
    let mut client = TuiWsClient::connect(config).await.expect("client connects");

    let handle = tokio::spawn(async move {
        let mut ws = accept(&listener).await;
        // Even with session_id: None, client must send Subscribe { session_id: None }
        let frame = read_text_frame(&mut ws).await;
        let command: WsCommand = serde_json::from_str(&frame).expect("command is JSON");
        assert!(
            matches!(command, WsCommand::Subscribe { session_id: None }),
            "unexpected: {frame}"
        );
        let ack = serde_json::to_string(&WsServerMessage::Subscribed { session_id: None })
            .expect("ack serializes");
        send_frame(&mut ws, &ack).await;
    });

    let message = timeout(Duration::from_secs(5), client.next())
        .await
        .expect("subscribed ack arrives");
    assert!(matches!(
        message,
        Some(WsServerMessage::Subscribed { session_id: None })
    ));

    drop(client);
    timeout(Duration::from_secs(5), handle)
        .await
        .expect("server task completes")
        .expect("server task did not panic");
}

#[tokio::test]
async fn server_event_is_delivered() {
    let session_id = SessionId::new();
    let message_id = MessageId::new();
    let (url, listener) = listen().await;
    let config = WsClientConfig {
        url,
        session_id: Some(session_id),
        ..Default::default()
    };
    let mut client = TuiWsClient::connect(config).await.expect("client connects");

    let handle = tokio::spawn(async move {
        let mut ws = accept(&listener).await;
        read_text_frame(&mut ws).await; // auto-subscribe
        let ack = serde_json::to_string(&WsServerMessage::Subscribed {
            session_id: Some(session_id),
        })
        .expect("ack serializes");
        send_frame(&mut ws, &ack).await;
        let event = WsServerMessage::Event(SystemEvent::ThinkingDelta {
            session_id,
            message_id,
            delta: "thinking hard".into(),
        });
        send_frame(
            &mut ws,
            &serde_json::to_string(&event).expect("event serializes"),
        )
        .await;
    });

    let message = timeout(Duration::from_secs(5), client.next())
        .await
        .expect("subscribed arrives first");
    assert!(
        matches!(message, Some(WsServerMessage::Subscribed { session_id: Some(id) }) if id == session_id)
    );

    let message = timeout(Duration::from_secs(5), client.next())
        .await
        .expect("event arrives");
    let Some(WsServerMessage::Event(event)) = message else {
        panic!("expected server event");
    };
    assert!(
        matches!(
            event,
            SystemEvent::ThinkingDelta { ref delta, .. } if delta == "thinking hard"
        ),
        "unexpected event: {event:?}"
    );

    drop(client);
    timeout(Duration::from_secs(5), handle)
        .await
        .expect("server task completes")
        .expect("server task did not panic");
}

#[tokio::test]
async fn server_error_is_delivered() {
    let (url, listener) = listen().await;
    let config = WsClientConfig {
        url,
        ..Default::default()
    };
    let mut client = TuiWsClient::connect(config).await.expect("client connects");

    let handle = tokio::spawn(async move {
        let mut ws = accept(&listener).await;
        send_frame(&mut ws, r#"{"kind":"error","message":"something broke"}"#).await;
    });

    let message = timeout(Duration::from_secs(5), client.next())
        .await
        .expect("error arrives");
    let Some(WsServerMessage::Error {
        message: error_message,
    }) = message
    else {
        panic!("expected error message");
    };
    assert_eq!(error_message, "something broke");

    drop(client);
    timeout(Duration::from_secs(5), handle)
        .await
        .expect("server task completes")
        .expect("server task did not panic");
}

#[tokio::test]
async fn client_commands_reach_server() {
    let session_id = SessionId::new();
    let (url, listener) = listen().await;
    let config = WsClientConfig {
        url,
        ..Default::default()
    };
    let client = TuiWsClient::connect(config).await.expect("client connects");
    let sender = client.sender();

    let handle = tokio::spawn(async move {
        let mut ws = accept(&listener).await;
        let frame = read_text_frame(&mut ws).await;
        let command: WsCommand = serde_json::from_str(&frame).expect("subscribe is JSON");
        assert!(matches!(command, WsCommand::Subscribe { session_id: None }));
        send_frame(
            &mut ws,
            &serde_json::to_string(&WsServerMessage::Subscribed { session_id: None }).unwrap(),
        )
        .await;
        let frame = read_text_frame(&mut ws).await;
        let command: WsCommand = serde_json::from_str(&frame).expect("cancel is JSON");
        assert!(
            matches!(command, WsCommand::Cancel { session_id: id } if id == session_id),
            "unexpected: {frame}"
        );
        let frame = read_text_frame(&mut ws).await;
        let command: WsCommand = serde_json::from_str(&frame).expect("ping is JSON");
        assert!(matches!(command, WsCommand::Ping), "unexpected: {frame}");
    });

    sender.send(WsCommand::Cancel { session_id });
    sender.send(WsCommand::Ping);

    drop(client);
    timeout(Duration::from_secs(5), handle)
        .await
        .expect("server task completes")
        .expect("server task did not panic");
}

#[tokio::test]
async fn reconnect_resubscribes_and_delivers_after_reconnect() {
    let session_id = SessionId::new();
    let (url, listener) = listen().await;
    let config = WsClientConfig {
        url,
        session_id: Some(session_id),
        reconnect_interval: Duration::from_millis(20),
    };
    let mut client = TuiWsClient::connect(config).await.expect("client connects");

    let handle = tokio::spawn(async move {
        // Connection 1: subscribe, acknowledge, then hang up.
        let mut ws = accept(&listener).await;
        let frame = read_text_frame(&mut ws).await;
        let command: WsCommand = serde_json::from_str(&frame).expect("command 1 is JSON");
        assert!(
            matches!(command, WsCommand::Subscribe { session_id: Some(id) } if id == session_id),
            "unexpected: {frame}"
        );
        let ack = serde_json::to_string(&WsServerMessage::Subscribed {
            session_id: Some(session_id),
        })
        .expect("serializes");
        send_frame(&mut ws, &ack).await;
        drop(ws);

        // Connection 2: subscribe again, then deliver an event.
        let mut ws = accept(&listener).await;
        let frame = read_text_frame(&mut ws).await;
        let command: WsCommand = serde_json::from_str(&frame).expect("command 2 is JSON");
        assert!(
            matches!(command, WsCommand::Subscribe { session_id: Some(id) } if id == session_id),
            "unexpected: {frame}"
        );
        let ack = serde_json::to_string(&WsServerMessage::Subscribed {
            session_id: Some(session_id),
        })
        .expect("serializes");
        send_frame(&mut ws, &ack).await;
        let event = WsServerMessage::Event(SystemEvent::ThinkingDelta {
            session_id,
            message_id: MessageId::new(),
            delta: "after reconnect".into(),
        });
        send_frame(&mut ws, &serde_json::to_string(&event).expect("serializes")).await;
    });

    let message = timeout(Duration::from_secs(5), client.next())
        .await
        .expect("ack 1 arrives");
    assert!(
        matches!(message, Some(WsServerMessage::Subscribed { session_id: Some(id) }) if id == session_id)
    );

    let message = timeout(Duration::from_secs(5), client.next())
        .await
        .expect("ack 2 arrives after reconnect");
    assert!(
        matches!(message, Some(WsServerMessage::Subscribed { session_id: Some(id) }) if id == session_id)
    );

    let message = timeout(Duration::from_secs(5), client.next())
        .await
        .expect("event arrives after reconnect");
    let Some(WsServerMessage::Event(event)) = message else {
        panic!("expected server event");
    };
    assert!(
        matches!(
            event,
            SystemEvent::ThinkingDelta { ref delta, .. } if delta == "after reconnect"
        ),
        "unexpected event: {event:?}"
    );

    drop(client);
    timeout(Duration::from_secs(5), handle)
        .await
        .expect("server task completes")
        .expect("server task did not panic");
}

#[tokio::test]
async fn queued_send_message_is_delivered_after_reconnect() {
    let session_id = SessionId::new();
    let (url, listener) = listen().await;
    let config = WsClientConfig {
        url,
        session_id: Some(session_id),
        reconnect_interval: Duration::from_millis(500),
    };
    let client = TuiWsClient::connect(config).await.expect("client connects");
    let sender = client.sender();
    let (disconnected_tx, disconnected_rx) = tokio::sync::oneshot::channel();

    let handle = tokio::spawn(async move {
        // Connection 1: wait until the client has subscribed, then disconnect.
        let mut ws = accept(&listener).await;
        let frame = read_text_frame(&mut ws).await;
        let command: WsCommand = serde_json::from_str(&frame).expect("subscribe is JSON");
        assert!(
            matches!(command, WsCommand::Subscribe { session_id: Some(id) } if id == session_id)
        );
        drop(ws);
        let _ = disconnected_tx.send(());

        // Connection 2: the command sent during the reconnect delay must still
        // be waiting in the client's command channel after resubscription.
        let mut ws = accept(&listener).await;
        let frame = read_text_frame(&mut ws).await;
        let command: WsCommand = serde_json::from_str(&frame).expect("subscribe is JSON");
        assert!(
            matches!(command, WsCommand::Subscribe { session_id: Some(id) } if id == session_id)
        );
        send_frame(
            &mut ws,
            &serde_json::to_string(&WsServerMessage::Subscribed {
                session_id: Some(session_id),
            })
            .unwrap(),
        )
        .await;
        let frame = read_text_frame(&mut ws).await;
        let command: WsCommand = serde_json::from_str(&frame).expect("send message is JSON");
        assert!(
            matches!(command, WsCommand::SendMessage { session_id: id, ref content, .. }
                if id == session_id && content == "queued while disconnected"),
            "unexpected command: {command:?}"
        );
    });

    timeout(Duration::from_secs(5), disconnected_rx)
        .await
        .expect("initial connection disconnects")
        .expect("disconnect signal arrives");
    // Let the client observe closure and enter its configured reconnect delay.
    tokio::time::sleep(Duration::from_millis(50)).await;
    sender.send(WsCommand::SendMessage {
        session_id,
        content: "queued while disconnected".into(),
        message_id: None,
        model: Some("wirellm/main".into()),
    });

    timeout(Duration::from_secs(5), handle)
        .await
        .expect("reconnected server receives queued command")
        .expect("server task does not panic");
    drop(client);
}

#[tokio::test]
async fn unacknowledged_message_is_resent_with_same_id_after_reconnect() {
    let session_id = SessionId::new();
    let (url, listener) = listen().await;
    let client = TuiWsClient::connect(WsClientConfig {
        url,
        session_id: Some(session_id),
        reconnect_interval: Duration::from_millis(30),
    })
    .await
    .expect("client connects");
    let sender = client.sender();
    let later_sender = sender.clone();
    let later_send = tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(100)).await;
        later_sender.send(WsCommand::SendMessage {
            session_id,
            content: "later message".into(),
            message_id: None,
            model: None,
        });
    });
    let handle = tokio::spawn(async move {
        let mut first = accept(&listener).await;
        let _subscribe = read_text_frame(&mut first).await;
        send_frame(
            &mut first,
            &serde_json::to_string(&WsServerMessage::Subscribed {
                session_id: Some(session_id),
            })
            .unwrap(),
        )
        .await;
        sender.send(WsCommand::SendMessage {
            session_id,
            content: "retry me".into(),
            message_id: None,
            model: None,
        });
        let first_send: WsCommand =
            serde_json::from_str(&read_text_frame(&mut first).await).unwrap();
        let first_id = match first_send {
            WsCommand::SendMessage {
                message_id: Some(id),
                ..
            } => id,
            command => panic!("expected stable ID on first send, got {command:?}"),
        };
        drop(first); // Simulate response loss after server received the message.

        let mut second = accept(&listener).await;
        let _subscribe = read_text_frame(&mut second).await;
        // Let a newer prompt enter the client's channel before acknowledging
        // the subscription; replay must still write the older message first.
        tokio::time::sleep(Duration::from_millis(150)).await;
        send_frame(
            &mut second,
            &serde_json::to_string(&WsServerMessage::Subscribed {
                session_id: Some(session_id),
            })
            .unwrap(),
        )
        .await;
        let retry: WsCommand = serde_json::from_str(&read_text_frame(&mut second).await).unwrap();
        assert!(
            matches!(retry, WsCommand::SendMessage { message_id: Some(id), ref content, .. }
            if id == first_id && content == "retry me")
        );
        send_frame(
            &mut second,
            &serde_json::to_string(&WsServerMessage::MessageAccepted {
                message_id: first_id,
            })
            .unwrap(),
        )
        .await;
        let later: WsCommand = serde_json::from_str(&read_text_frame(&mut second).await).unwrap();
        assert!(
            matches!(later, WsCommand::SendMessage { ref content, .. } if content == "later message")
        );
        drop(second);
        (listener, first_id)
    });
    let (_listener, _) = timeout(Duration::from_secs(5), handle)
        .await
        .unwrap()
        .unwrap();
    later_send.await.expect("later prompt sender completes");
    drop(client);
}

#[tokio::test]
async fn batch_and_steer_outbox_commands_replay_with_stable_ids() {
    let session_id = SessionId::new();
    let batch_id = mahcode_core::MessageId::new();
    let steer_id = mahcode_core::MessageId::new();
    let (url, listener) = listen().await;
    let client = TuiWsClient::connect(WsClientConfig {
        url,
        session_id: Some(session_id),
        reconnect_interval: Duration::from_millis(20),
    })
    .await
    .expect("client connects");
    let sender = client.sender();
    sender.send(WsCommand::SendMessages {
        session_id,
        batch_id,
        messages: vec![(mahcode_core::MessageId::new(), "queued one".into())],
        model: None,
    });
    let steer_sender = sender.clone();
    let steer_task = tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(100)).await;
        steer_sender.send(WsCommand::Steer {
            session_id,
            steer_id,
            content: "steer me".into(),
        });
    });

    let task = tokio::spawn(async move {
        let mut first = accept(&listener).await;
        let _ = read_text_frame(&mut first).await;
        send_frame(
            &mut first,
            &serde_json::to_string(&WsServerMessage::Subscribed {
                session_id: Some(session_id),
            })
            .unwrap(),
        )
        .await;
        let batch: WsCommand = serde_json::from_str(&read_text_frame(&mut first).await).unwrap();
        assert!(matches!(batch, WsCommand::SendMessages { batch_id: id, .. } if id == batch_id));
        drop(first);

        let mut second = accept(&listener).await;
        let _ = read_text_frame(&mut second).await;
        send_frame(
            &mut second,
            &serde_json::to_string(&WsServerMessage::Subscribed {
                session_id: Some(session_id),
            })
            .unwrap(),
        )
        .await;
        let replayed_batch: WsCommand =
            serde_json::from_str(&read_text_frame(&mut second).await).unwrap();
        assert!(
            matches!(replayed_batch, WsCommand::SendMessages { batch_id: id, .. } if id == batch_id)
        );
        send_frame(
            &mut second,
            &serde_json::to_string(&WsServerMessage::MessagesAccepted { batch_id }).unwrap(),
        )
        .await;
        let steer: WsCommand = serde_json::from_str(&read_text_frame(&mut second).await).unwrap();
        assert!(matches!(steer, WsCommand::Steer { steer_id: id, .. } if id == steer_id));
        drop(second);

        let mut third = accept(&listener).await;
        let _ = read_text_frame(&mut third).await;
        send_frame(
            &mut third,
            &serde_json::to_string(&WsServerMessage::Subscribed {
                session_id: Some(session_id),
            })
            .unwrap(),
        )
        .await;
        let replayed_steer: WsCommand =
            serde_json::from_str(&read_text_frame(&mut third).await).unwrap();
        assert!(matches!(replayed_steer, WsCommand::Steer { steer_id: id, .. } if id == steer_id));
        send_frame(
            &mut third,
            &serde_json::to_string(&WsServerMessage::SteerAccepted { steer_id }).unwrap(),
        )
        .await;
    });

    timeout(Duration::from_secs(5), async {
        task.await.unwrap();
        steer_task.await.unwrap();
    })
    .await
    .expect("batch and steer each replay until acknowledged");
    drop(client);
}

#[tokio::test]
async fn cancel_bypasses_pending_steer_and_later_steers_keep_fifo_replay_order() {
    let session_id = SessionId::new();
    let first_steer_id = MessageId::new();
    let second_steer_id = MessageId::new();
    let (url, listener) = listen().await;
    let client = TuiWsClient::connect(WsClientConfig {
        url,
        session_id: Some(session_id),
        reconnect_interval: Duration::from_millis(20),
    })
    .await
    .expect("client connects");
    let sender = client.sender();
    let (first_steer_seen_tx, first_steer_seen_rx) = tokio::sync::oneshot::channel();

    let task = tokio::spawn(async move {
        let mut first = accept(&listener).await;
        let _ = read_text_frame(&mut first).await;
        send_frame(
            &mut first,
            &serde_json::to_string(&WsServerMessage::Subscribed {
                session_id: Some(session_id),
            })
            .unwrap(),
        )
        .await;
        let steer: WsCommand = serde_json::from_str(&read_text_frame(&mut first).await).unwrap();
        assert!(matches!(steer, WsCommand::Steer { steer_id, .. } if steer_id == first_steer_id));
        first_steer_seen_tx.send(()).unwrap();

        let cancel: WsCommand = serde_json::from_str(&read_text_frame(&mut first).await).unwrap();
        assert!(matches!(cancel, WsCommand::Cancel { session_id: id } if id == session_id));
        assert!(
            timeout(Duration::from_millis(60), first.next())
                .await
                .is_err(),
            "the later steer stays behind the unacknowledged first steer"
        );
        drop(first);

        let mut reconnected = accept(&listener).await;
        let _ = read_text_frame(&mut reconnected).await;
        send_frame(
            &mut reconnected,
            &serde_json::to_string(&WsServerMessage::Subscribed {
                session_id: Some(session_id),
            })
            .unwrap(),
        )
        .await;
        let replayed_first: WsCommand =
            serde_json::from_str(&read_text_frame(&mut reconnected).await).unwrap();
        assert!(
            matches!(replayed_first, WsCommand::Steer { steer_id, .. } if steer_id == first_steer_id)
        );
        send_frame(
            &mut reconnected,
            &serde_json::to_string(&WsServerMessage::SteerAccepted {
                steer_id: first_steer_id,
            })
            .unwrap(),
        )
        .await;
        let replayed_second: WsCommand =
            serde_json::from_str(&read_text_frame(&mut reconnected).await).unwrap();
        assert!(
            matches!(replayed_second, WsCommand::Steer { steer_id, .. } if steer_id == second_steer_id)
        );
        send_frame(
            &mut reconnected,
            &serde_json::to_string(&WsServerMessage::SteerAccepted {
                steer_id: second_steer_id,
            })
            .unwrap(),
        )
        .await;
    });

    sender.send(WsCommand::Steer {
        session_id,
        steer_id: first_steer_id,
        content: "first steering input".into(),
    });
    timeout(Duration::from_secs(5), first_steer_seen_rx)
        .await
        .expect("server received first steer")
        .unwrap();
    sender.send(WsCommand::Cancel { session_id });
    sender.send(WsCommand::Steer {
        session_id,
        steer_id: second_steer_id,
        content: "second steering input".into(),
    });

    timeout(Duration::from_secs(5), task)
        .await
        .expect("cancel and ordered replay complete")
        .unwrap();
    drop(client);
}

#[tokio::test]
async fn unparseable_frames_are_skipped() {
    let (url, listener) = listen().await;
    let config = WsClientConfig {
        url,
        ..Default::default()
    };
    let mut client = TuiWsClient::connect(config).await.expect("client connects");

    let handle = tokio::spawn(async move {
        let mut ws = accept(&listener).await;
        send_frame(&mut ws, "not json at all").await;
        send_frame(&mut ws, r#"{"kind":"pong"}"#).await;
    });

    // The garbage frame is skipped; the pong still arrives.
    let message = timeout(Duration::from_secs(5), client.next())
        .await
        .expect("pong arrives despite garbage");
    assert!(matches!(message, Some(WsServerMessage::Pong)));

    drop(client);
    timeout(Duration::from_secs(5), handle)
        .await
        .expect("server task completes")
        .expect("server task did not panic");
}

#[tokio::test]
async fn sender_clone_delivers_over_one_connection() {
    let (url, listener) = listen().await;
    let config = WsClientConfig {
        url,
        ..Default::default()
    };
    let client = TuiWsClient::connect(config).await.expect("client connects");
    let sender = client.sender();
    let clone = sender.clone();

    let handle = tokio::spawn(async move {
        let mut ws = accept(&listener).await;
        let frame = read_text_frame(&mut ws).await;
        let command: WsCommand = serde_json::from_str(&frame).expect("subscribe is JSON");
        assert!(matches!(command, WsCommand::Subscribe { session_id: None }));
        send_frame(
            &mut ws,
            &serde_json::to_string(&WsServerMessage::Subscribed { session_id: None }).unwrap(),
        )
        .await;
        let frame = read_text_frame(&mut ws).await;
        let command: WsCommand = serde_json::from_str(&frame).expect("ping 1 is JSON");
        assert!(matches!(command, WsCommand::Ping), "unexpected: {frame}");
        let frame = read_text_frame(&mut ws).await;
        let command: WsCommand = serde_json::from_str(&frame).expect("ping 2 is JSON");
        assert!(matches!(command, WsCommand::Ping), "unexpected: {frame}");
    });

    sender.send(WsCommand::Ping);
    clone.send(WsCommand::Ping);

    drop(client);
    timeout(Duration::from_secs(5), handle)
        .await
        .expect("server task completes")
        .expect("server task did not panic");
}
