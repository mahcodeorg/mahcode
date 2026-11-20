//! Virtual WebSockets bridged to the loopback `/api/ws` (design §5).

use futures_util::{SinkExt, StreamExt};
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender};
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::http::HeaderValue;
use tokio_tungstenite::tungstenite::protocol::CloseFrame;
use tokio_tungstenite::tungstenite::protocol::frame::coding::CloseCode;
use tokio_tungstenite::tungstenite::{Error as WsError, Message};

use super::proxy_http::{ProxyCtx, RELAY_DEVICE_HEADER};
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

/// Bridge one virtual socket until either side closes.
pub async fn run(
    ctx: ProxyCtx,
    id: u32,
    path: String,
    mut commands: UnboundedReceiver<WsCmd>,
    out: UnboundedSender<Inner>,
) {
    let Ok(mut request) = format!("ws://{}{}", ctx.loopback, path).into_client_request() else {
        let _ = out.send(closed(id, 1011, "bad_request", None));
        return;
    };
    let headers = request.headers_mut();
    let auth = HeaderValue::from_str(&format!("Bearer {}", ctx.token));
    let device = HeaderValue::from_str(&ctx.device_id);
    let (Ok(auth), Ok(device)) = (auth, device) else {
        let _ = out.send(closed(id, 1011, "bad_request", None));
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
            let _ = out.send(closed(id, code, "upgrade_refused", Some(status)));
            return;
        }
        Err(_) => {
            let _ = out.send(closed(id, 1011, "upstream_unavailable", None));
            return;
        }
    };
    let protocol = response
        .headers()
        .get("sec-websocket-protocol")
        .and_then(|value| value.to_str().ok())
        .map(str::to_string);
    let _ = out.send(Inner::WsOpened { id, protocol });
    let (mut sink, mut stream) = socket.split();
    loop {
        tokio::select! {
            command = commands.recv() => match command {
                Some(WsCmd::Message { text: Some(text), .. }) => {
                    if sink.send(Message::Text(text.into())).await.is_err() { break; }
                }
                Some(WsCmd::Message { binary_b64: Some(encoded), .. }) => {
                    let Some(bytes) = b64std_decode(&encoded) else { continue };
                    if sink.send(Message::Binary(bytes.into())).await.is_err() { break; }
                }
                Some(WsCmd::Message { .. }) => {}
                Some(WsCmd::Close { code, reason }) => {
                    let frame = CloseFrame { code: CloseCode::from(code), reason: reason.into() };
                    let _ = sink.send(Message::Close(Some(frame))).await;
                    return;
                }
                None => {
                    let _ = sink.send(Message::Close(None)).await;
                    return;
                }
            },
            message = stream.next() => match message {
                Some(Ok(Message::Text(text))) => {
                    let _ = out.send(Inner::WsMessage { id, text: Some(text.to_string()), binary_b64: None });
                }
                Some(Ok(Message::Binary(bytes))) => {
                    let _ = out.send(Inner::WsMessage { id, text: None, binary_b64: Some(b64std(&bytes)) });
                }
                Some(Ok(Message::Close(frame))) => {
                    let (code, reason) = frame.map_or((1000, String::new()), |f| (u16::from(f.code), f.reason.to_string()));
                    let _ = out.send(closed(id, code, &reason, None));
                    return;
                }
                Some(Ok(_)) => {}
                Some(Err(_)) | None => break,
            }
        }
    }
    let _ = out.send(closed(id, 1011, "upstream_closed", None));
}
