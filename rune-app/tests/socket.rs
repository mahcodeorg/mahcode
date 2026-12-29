//! The live connection against a fake daemon on a local port.

use std::net::{TcpListener, TcpStream};
use std::sync::mpsc::{self, Receiver};
use std::time::Duration;

use mahcode_app::model::socket::{Incoming, Socket};
use mahcode_app::model::wire::{Command, ServerMessage};
use tungstenite::{Message, WebSocket};

const PATIENCE: Duration = Duration::from_secs(5);

fn accept(server: &TcpListener) -> WebSocket<TcpStream> {
    let (stream, _) = server.accept().unwrap();
    stream.set_read_timeout(Some(PATIENCE)).unwrap();
    tungstenite::accept(stream).unwrap()
}

fn read(peer: &mut WebSocket<TcpStream>) -> serde_json::Value {
    let message = peer.read().unwrap();
    serde_json::from_str(message.to_text().unwrap()).unwrap()
}

fn next(heard: &Receiver<Incoming>) -> Incoming {
    heard.recv_timeout(PATIENCE).expect("something arrived")
}

fn watch() -> Command {
    Command::Watch {
        session_ids: vec!["s1".into()],
    }
}

#[test]
fn it_watches_batches_and_watches_again_after_a_drop() {
    let server = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", server.local_addr().unwrap());
    let (tx, heard) = mpsc::channel();
    let socket = Socket::start(&url, move |i| {
        let _ = tx.send(i);
    })
    .unwrap();

    let mut peer = accept(&server);
    assert_eq!(next(&heard), Incoming::Up);
    socket.send(watch());
    assert_eq!(read(&mut peer)["command"], "watch");

    for delta in ["a", "b", "c"] {
        let text = serde_json::json!({"kind": "event", "type": "token_delta",
            "session_id": "s1", "message_id": "m", "delta": delta});
        peer.send(Message::text(text.to_string())).unwrap();
    }
    // Kinds this app does not know are dropped.
    peer.send(Message::text(r#"{"kind":"something_new"}"#))
        .unwrap();
    let mut got = Vec::new();
    while got.len() < 3 {
        match next(&heard) {
            Incoming::Messages(batch) => got.extend(batch),
            other => panic!("{other:?}"),
        }
    }
    assert!(got.iter().all(|m| matches!(m, ServerMessage::Event(_))));

    socket.send(Command::SendMessage {
        session_id: "s1".into(),
        content: "x".repeat(2_000_000),
        message_id: "id".into(),
    });
    assert_eq!(
        read(&mut peer)["content"].as_str().unwrap().len(),
        2_000_000
    );

    drop(peer);
    assert_eq!(next(&heard), Incoming::Down);
    let mut peer = accept(&server);
    assert_eq!(next(&heard), Incoming::Up);
    let again = read(&mut peer);
    assert_eq!(again["command"], "watch");
    assert_eq!(again["session_ids"][0], "s1");
}

#[test]
fn a_daemon_that_is_not_there_is_reported_once_and_retried() {
    let port = TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap();
    let (tx, heard) = mpsc::channel();
    let _socket = Socket::start(&format!("http://{port}"), move |i| {
        let _ = tx.send(i);
    })
    .unwrap();
    assert_eq!(next(&heard), Incoming::Down);
    assert!(heard.recv_timeout(Duration::from_millis(1200)).is_err());
    let server = TcpListener::bind(port).unwrap();
    let _peer = accept(&server);
    assert_eq!(next(&heard), Incoming::Up);
}
