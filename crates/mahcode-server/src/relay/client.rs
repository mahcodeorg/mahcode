//! Client endpoints `/v1/connect/{mid}` and `/v1/pair/{mid}` (design §2.3, §7.2).

use std::net::{IpAddr, SocketAddr};
use std::time::Instant;

use axum::extract::ws::{CloseFrame, Message, WebSocket, WebSocketUpgrade};
use axum::extract::{ConnectInfo, Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::Response;
use futures_util::{SinkExt, StreamExt};
use tokio::sync::mpsc::UnboundedReceiver;

use super::RelayState;
use super::http::error;
use super::hub::{StreamEvent, StreamHandle};
use super::limits::{IDLE_TIMEOUT, IpSlot, MAX_CLIENT_MESSAGE, PING_INTERVAL};
use crate::relay_proto::ids::{is_hex_id, sha256_hex};
use crate::relay_proto::{CLIENT_PROTOCOL, PAIR_PROTOCOL_PREFIX, TOKEN_PROTOCOL_PREFIX};

#[derive(Clone, Copy)]
enum Purpose {
    Connect,
    Pair,
}

/// `GET /v1/connect/{machine_id}`.
pub async fn connect_handler(
    state: State<RelayState>,
    path: Path<String>,
    peer: ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    ws: WebSocketUpgrade,
) -> Response {
    upgrade(state, path, peer, headers, ws, Purpose::Connect)
}

/// `GET /v1/pair/{machine_id}`.
pub async fn pair_handler(
    state: State<RelayState>,
    path: Path<String>,
    peer: ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    ws: WebSocketUpgrade,
) -> Response {
    upgrade(state, path, peer, headers, ws, Purpose::Pair)
}

fn upgrade(
    State(state): State<RelayState>,
    Path(machine_id): Path<String>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    ws: WebSocketUpgrade,
    purpose: Purpose,
) -> Response {
    let offered = super::offered_protocols(&headers);
    if !offered.iter().any(|p| p == CLIENT_PROTOCOL) {
        return error(StatusCode::BAD_REQUEST, "missing_subprotocol");
    }
    let client_key = state.client_key(peer, &headers);
    let client_ip = state
        .config
        .trusted_proxies
        .client_ip(Some(peer.ip()), &headers)
        .unwrap_or(peer.ip());
    ws.protocols([CLIENT_PROTOCOL])
        .max_message_size(1 << 20)
        .on_upgrade(move |socket| async move {
            let admitted = admit(
                &state,
                &machine_id,
                &offered,
                client_key,
                client_ip,
                purpose,
            );
            match admitted {
                Ok((slot, handle, rx)) => pump(&state, socket, handle, rx, slot).await,
                Err((code, reason)) => close(socket, code, &reason).await,
            }
        })
}

type Admitted = (IpSlot, StreamHandle, UnboundedReceiver<StreamEvent>);

fn admit(
    state: &RelayState,
    machine_id: &str,
    offered: &[String],
    key: IpAddr,
    client_ip: IpAddr,
    purpose: Purpose,
) -> Result<Admitted, (u16, String)> {
    let now = Instant::now();
    if let Some(remaining) = state.throttle.blocked_for(key, now) {
        return Err((4429, format!("retry_after={}", remaining.as_secs().max(1))));
    }
    let slot = state
        .ips
        .acquire(key)
        .ok_or((4409, "too_many_streams".to_string()))?;
    let fail = |code: u16, reason: &str| {
        if state.throttle.record_failure(key, now).is_some() {
            tracing::warn!(client = %key, "relay: blocking client after failed stream auth");
        }
        (code, reason.to_string())
    };
    let ip = client_ip.to_string();
    let opened = match purpose {
        Purpose::Connect => {
            let token = offered
                .iter()
                .find_map(|p| p.strip_prefix(TOKEN_PROTOCOL_PREFIX))
                .ok_or_else(|| fail(4401, "unauthorized"))?;
            let found = state.db.lookup_token(&sha256_hex(token)).ok().flatten();
            let token_id = match found {
                Some((owner, token_id)) if owner == machine_id => token_id,
                _ => return Err(fail(4401, "unauthorized")),
            };
            state.hub.open_connect(machine_id, &token_id, &ip)
        }
        Purpose::Pair => {
            let gate = offered
                .iter()
                .find_map(|p| p.strip_prefix(PAIR_PROTOCOL_PREFIX))
                .filter(|gate| is_hex_id(gate, 64))
                .ok_or_else(|| fail(4408, "pairing_unavailable"))?;
            match state.hub.open_pair(machine_id, gate, &ip) {
                Err(4408) => return Err(fail(4408, "pairing_unavailable")),
                other => other,
            }
        }
    };
    let (handle, rx) = opened.map_err(|code| (code, close_reason(code).to_string()))?;
    Ok((slot, handle, rx))
}

fn close_reason(code: u16) -> &'static str {
    match code {
        4503 => "machine_offline",
        4409 => "too_many_streams",
        4408 => "pairing_unavailable",
        _ => "error",
    }
}

async fn close(mut socket: WebSocket, code: u16, reason: &str) {
    let frame = CloseFrame {
        code,
        reason: reason.to_string().into(),
    };
    let _ = socket.send(Message::Close(Some(frame))).await;
}

async fn pump(
    state: &RelayState,
    socket: WebSocket,
    handle: StreamHandle,
    mut rx: UnboundedReceiver<StreamEvent>,
    _slot: IpSlot,
) {
    let (mut sink, mut stream) = socket.split();
    let mut ping = tokio::time::interval(PING_INTERVAL);
    ping.tick().await;
    let mut last_inbound = Instant::now();
    // (code, reason) reported to the daemon when the client side ends.
    let mut outcome: Option<(u16, String)> = None;
    let mut local_close: Option<(u16, &str)> = None;
    while outcome.is_none() && local_close.is_none() {
        tokio::select! {
            event = rx.recv() => match event {
                Some(StreamEvent::Data(bytes)) => {
                    if sink.send(Message::Binary(bytes.into())).await.is_err() {
                        outcome = Some((1001, "client_gone".into()));
                    }
                }
                Some(StreamEvent::Close(code, reason)) => {
                    let frame = CloseFrame { code, reason: reason.into() };
                    let _ = sink.send(Message::Close(Some(frame))).await;
                    return;
                }
                None => local_close = Some((4500, "internal")),
            },
            message = stream.next() => {
                last_inbound = Instant::now();
                match message {
                    Some(Ok(Message::Binary(bytes))) if bytes.is_empty() => {
                        local_close = Some((4400, "empty_message"));
                    }
                    Some(Ok(Message::Binary(bytes))) if bytes.len() > MAX_CLIENT_MESSAGE => {
                        local_close = Some((4413, "message_too_large"));
                    }
                    Some(Ok(Message::Binary(bytes))) => state.hub.client_data(&handle, bytes.to_vec()),
                    Some(Ok(Message::Text(_))) => local_close = Some((4400, "text_message")),
                    Some(Ok(Message::Close(frame))) => {
                        let (code, reason) = frame
                            .map(|f| (f.code, f.reason.to_string()))
                            .unwrap_or((1000, String::new()));
                        outcome = Some((code, reason));
                    }
                    Some(Err(_)) => local_close = Some((4413, "message_too_large")),
                    None => outcome = Some((1001, "client_gone".into())),
                    Some(Ok(_)) => {}
                }
            }
            _ = ping.tick() => {
                if last_inbound.elapsed() >= IDLE_TIMEOUT {
                    local_close = Some((1001, "idle"));
                } else if sink.send(Message::Ping(Vec::new().into())).await.is_err() {
                    outcome = Some((1001, "client_gone".into()));
                }
            }
        }
    }
    if let Some((code, reason)) = local_close {
        let frame = CloseFrame {
            code,
            reason: reason.into(),
        };
        let _ = sink.send(Message::Close(Some(frame))).await;
        outcome = Some((code, reason.to_string()));
    }
    if let Some((code, reason)) = outcome {
        state.hub.client_closed(&handle, code, &reason);
    }
}
