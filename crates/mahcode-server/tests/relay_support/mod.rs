//! Helpers for the relay end-to-end test: a Rust Noise initiator client.

use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use mahcode_server::relay_proto::inner::{Inner, Reassembler, chunk_message};
use mahcode_server::relay_proto::noise::{Handshake, Purpose, Transport, prologue};
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::http::HeaderValue;

pub type Socket =
    tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>>;

/// Open a client WS with the given subprotocols.
pub async fn open_ws(url: &str, protocols: &[String]) -> Socket {
    let mut request = url.into_client_request().unwrap();
    request.headers_mut().insert(
        "sec-websocket-protocol",
        HeaderValue::from_str(&protocols.join(", ")).unwrap(),
    );
    tokio_tungstenite::connect_async(request).await.unwrap().0
}

/// Wait for the close code of a socket (skipping data).
pub async fn close_code(socket: &mut Socket) -> u16 {
    loop {
        match tokio::time::timeout(Duration::from_secs(10), socket.next())
            .await
            .unwrap()
        {
            Some(Ok(Message::Close(Some(frame)))) => return u16::from(frame.code),
            Some(Ok(Message::Close(None))) => return 1005,
            Some(Ok(_)) => {}
            other => panic!("socket ended without close frame: {other:?}"),
        }
    }
}

/// An established initiator channel.
pub struct Client {
    pub socket: Socket,
    transport: Transport,
    reassembler: Reassembler,
    pub hash: [u8; 32],
}

impl Client {
    /// Run the IK handshake as initiator over an open socket.
    pub async fn handshake(
        mut socket: Socket,
        machine_id: &str,
        purpose: Purpose,
        device_key: &[u8; 32],
        daemon_pub: &[u8; 32],
    ) -> Result<Self, u16> {
        let prologue = prologue(machine_id, purpose);
        let mut handshake = Handshake::initiator(device_key, daemon_pub, &prologue).unwrap();
        socket
            .send(Message::Binary(handshake.write().unwrap().into()))
            .await
            .unwrap();
        loop {
            match tokio::time::timeout(Duration::from_secs(10), socket.next())
                .await
                .unwrap()
            {
                Some(Ok(Message::Binary(bytes))) => {
                    handshake.read(&bytes).unwrap();
                    break;
                }
                Some(Ok(Message::Close(frame))) => {
                    return Err(frame.map_or(1005, |f| u16::from(f.code)));
                }
                Some(Ok(_)) => {}
                other => panic!("unexpected: {other:?}"),
            }
        }
        let (transport, hash) = handshake.finish().unwrap();
        Ok(Self {
            socket,
            transport,
            reassembler: Reassembler::default(),
            hash,
        })
    }

    pub async fn send(&mut self, message: &Inner) {
        for chunk in chunk_message(&message.to_bytes()) {
            let ciphertext = self.transport.encrypt(&chunk).unwrap();
            self.socket
                .send(Message::Binary(ciphertext.into()))
                .await
                .unwrap();
        }
    }

    /// Next inner message, or `Err(close code)`.
    pub async fn recv(&mut self) -> Result<Inner, u16> {
        loop {
            let next = tokio::time::timeout(Duration::from_secs(15), self.socket.next())
                .await
                .expect("timed out waiting for relay message");
            match next {
                Some(Ok(Message::Binary(bytes))) => {
                    let plaintext = self.transport.decrypt(&bytes).unwrap();
                    if let Some(message) = self.reassembler.push(&plaintext).unwrap() {
                        return Ok(serde_json::from_slice(&message).unwrap());
                    }
                }
                Some(Ok(Message::Close(frame))) => {
                    return Err(frame.map_or(1005, |f| u16::from(f.code)));
                }
                Some(Ok(_)) => {}
                other => panic!("unexpected: {other:?}"),
            }
        }
    }

    /// Next message that is not a `ws_message`/`pong` noise (filter by predicate).
    pub async fn recv_where(&mut self, accept: impl Fn(&Inner) -> bool) -> Inner {
        loop {
            let message = self.recv().await.expect("channel closed");
            if accept(&message) {
                return message;
            }
        }
    }

    /// Send an HTTP request and wait for its response.
    pub async fn http(
        &mut self,
        id: u32,
        method: &str,
        path: &str,
        headers: Vec<(String, String)>,
        body: Option<String>,
    ) -> (u16, serde_json::Value) {
        self.send(&Inner::HttpRequest {
            id,
            method: method.into(),
            path: path.into(),
            headers,
            body,
            body_b64: None,
        })
        .await;
        let response = self
            .recv_where(|m| matches!(m, Inner::HttpResponse { id: rid, .. } if *rid == id))
            .await;
        let Inner::HttpResponse { status, body, .. } = response else {
            unreachable!()
        };
        let json = body
            .and_then(|b| serde_json::from_str(&b).ok())
            .unwrap_or(serde_json::Value::Null);
        (status, json)
    }
}
