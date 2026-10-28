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
use mahcode_core::{MessageId, SessionId, SystemEvent};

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
fn ws_server_message_serializes_with_kind_tag() {
    assert_eq!(
        serde_json::to_string(&WsServerMessage::Pong).expect("serializes"),
        r#"{"kind":"pong"}"#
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
        let frame = read_text_frame(&mut ws).await;
        let command: WsCommand = serde_json::from_str(&frame).expect("command is JSON");
        assert!(matches!(command, WsCommand::Ping), "unexpected: {frame}");
        send_frame(&mut ws, r#"{"kind":"pong"}"#).await;
    });

    sender.send(WsCommand::Ping);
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
