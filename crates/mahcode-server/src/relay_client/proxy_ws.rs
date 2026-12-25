//! Virtual WebSockets bridged to the loopback `/api/ws` (design §5).

use futures_util::{SinkExt, StreamExt};
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::http::HeaderValue;
use tokio_tungstenite::tungstenite::protocol::CloseFrame;
use tokio_tungstenite::tungstenite::protocol::frame::coding::CloseCode;
use tokio_tungstenite::tungstenite::{Error as WsError, Message};

use super::proxy_http::{ProxyCtx, RELAY_DEVICE_HEADER};
use super::session::{Outbound, cost};
use crate::byte_queue::ByteReceiver;
use crate::relay_proto::ids::{b64std, b64std_decode};
use crate::relay_proto::inner::Inner;

/// Client → daemon command for one virtual socket.
#[derive(Debug)]
pub enum WsCmd {
    /// Forward a message.
    Message {
        /// Text payload.
        text: Option<String>,
        /// Binary payload (base64).
        binary_b64: Option<String>,
    },
    /// Close the socket.
    Close {
        /// Close code.
        code: u16,
        /// Close reason.
        reason: String,
    },
}

fn closed(id: u32, code: u16, reason: &str, http_status: Option<u16>) -> Inner {
    Inner::WsClose {
        id,
        code,
        reason: reason.to_string(),
        http_status,
    }
}

/// Queue `message`, waiting for room. The daemon's socket is not read in the
/// meantime, so its own outbox bounds what piles up behind.
async fn emit(out: &Outbound, message: Inner) -> bool {
    let cost = cost(&message);
    out.send(message, cost).await.is_ok()
}

/// Bridge one virtual socket until either side closes.
pub(crate) async fn run(
    ctx: ProxyCtx,
    id: u32,
    path: String,
    mut commands: ByteReceiver<WsCmd>,
    out: Outbound,
) {
    let Ok(mut request) = format!("ws://{}{}", ctx.loopback, path).into_client_request() else {
        emit(&out, closed(id, 1011, "bad_request", None)).await;
        return;
    };
    let headers = request.headers_mut();
    let auth = HeaderValue::from_str(&format!("Bearer {}", ctx.token));
    let device = HeaderValue::from_str(&ctx.device_id);
    let (Ok(auth), Ok(device)) = (auth, device) else {
        emit(&out, closed(id, 1011, "bad_request", None)).await;
        return;
    };
    headers.insert("authorization", auth);
    headers.insert(RELAY_DEVICE_HEADER, device);
    headers.insert(
        "sec-websocket-protocol",
        HeaderValue::from_static(crate::cors::WS_PROTOCOL),
    );
    let (socket, response) = match tokio_tungstenite::connect_async(request).await {
        Ok(connected) => connected,
        Err(WsError::Http(response)) => {
            let status = response.status().as_u16();
            let code = match status {
                401 | 403 => 1008,
                429 => 1013,
                _ => 1011,
            };
            emit(&out, closed(id, code, "upgrade_refused", Some(status))).await;
            return;
        }
        Err(_) => {
            emit(&out, closed(id, 1011, "upstream_unavailable", None)).await;
            return;
        }
    };
    let protocol = response
        .headers()
        .get("sec-websocket-protocol")
        .and_then(|value| value.to_str().ok())
        .map(str::to_string);
    if !emit(&out, Inner::WsOpened { id, protocol }).await {
        return;
    }
    let (mut sink, mut stream) = socket.split();
    // Both directions run side by side: waiting for room toward the client
    // must not hold back its commands.
    let upstream = async {
        while let Some(Ok(message)) = stream.next().await {
            let message = match message {
                Message::Text(text) => Inner::WsMessage {
                    id,
                    text: Some(text.to_string()),
                    binary_b64: None,
                },
                Message::Binary(bytes) => Inner::WsMessage {
                    id,
                    text: None,
                    binary_b64: Some(b64std(&bytes)),
                },
                Message::Close(frame) => {
                    let (code, reason) = frame.map_or((1000, String::new()), |f| {
                        (u16::from(f.code), f.reason.to_string())
                    });
                    return closed(id, code, &reason, None);
                }
                _ => continue,
            };
            if !emit(&out, message).await {
                break;
            }
        }
        closed(id, 1011, "upstream_closed", None)
    };
    // `true` when the client ended the socket, so it needs no `ws_close`.
    let downstream = async {
        while let Some((command, _permit)) = commands.recv().await {
            let message = match command {
                WsCmd::Message {
                    text: Some(text), ..
                } => Message::Text(text.into()),
                WsCmd::Message {
                    binary_b64: Some(encoded),
                    ..
                } => match b64std_decode(&encoded) {
                    Some(bytes) => Message::Binary(bytes.into()),
                    None => continue,
                },
                WsCmd::Message { .. } => continue,
                WsCmd::Close { code, reason } => {
                    let frame = CloseFrame {
                        code: CloseCode::from(code),
                        reason: reason.into(),
                    };
                    let _ = sink.send(Message::Close(Some(frame))).await;
                    return true;
                }
            };
            if sink.send(message).await.is_err() {
                return false;
            }
        }
        let _ = sink.send(Message::Close(None)).await;
        true
    };
    let farewell = tokio::select! {
        message = upstream => Some(message),
        ended = downstream => (!ended).then(|| closed(id, 1011, "upstream_closed", None)),
    };
    if let Some(message) = farewell {
        emit(&out, message).await;
    }
}
