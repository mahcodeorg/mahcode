//! Client endpoints `/v1/connect/{mid}` and `/v1/pair/{mid}` (design §2.3, §7.2).

use std::net::{IpAddr, SocketAddr};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use axum::extract::ws::{CloseFrame, Message, WebSocket, WebSocketUpgrade};
use axum::extract::{ConnectInfo, Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::Response;
use futures_util::{SinkExt, StreamExt};

use super::RelayState;
use super::http::error;
use super::hub::{StreamEvent, StreamHandle, StreamReceiver};
use super::limits::{IDLE_TIMEOUT, IpSlot, MAX_CLIENT_MESSAGE, PING_INTERVAL};
use super::stream_queue::{Delivery, mark_progress};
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

type Admitted = (IpSlot, StreamHandle, StreamReceiver);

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

/// Longest the farewell to a client may take.
const CLOSE_TIMEOUT: Duration = Duration::from_secs(2);

/// How a client socket ended.
enum End {
    /// The client left: report it to the daemon.
    Gone(u16, String),
    /// The relay closes it: send the close and report it to the daemon.
    Close(u16, String),
    /// The hub closed it (the daemon knows): only send the close.
    Ended(u16, String),
}

fn close_message(code: u16, reason: &str) -> Message {
    Message::Close(Some(CloseFrame {
        code,
        reason: reason.to_string().into(),
    }))
}

fn gone() -> End {
    End::Gone(1001, "client_gone".into())
}

fn millis_since(start: Instant) -> u64 {
    u64::try_from(start.elapsed().as_millis()).unwrap_or(u64::MAX)
}

/// Reading and writing run side by side, so a client that stops reading
/// cannot keep its own close, idle timeout or revocation from being noticed.
async fn pump(
    state: &RelayState,
    socket: WebSocket,
    handle: StreamHandle,
    mut rx: StreamReceiver,
    _slot: IpSlot,
) {
    let (mut sink, mut stream) = socket.split();
    let stall = state.hub.limits().write_stall;
    let started = Instant::now();
    let last_inbound = AtomicU64::new(0);
    let aborted = rx.aborted();
    let progress = rx.progress();
    let end = {
        let write = async {
            let mut ping = tokio::time::interval(PING_INTERVAL);
            ping.tick().await;
            loop {
                let message = tokio::select! {
                    delivery = rx.recv() => match delivery {
                        Some(delivery) => delivery,
                        None => return End::Close(4500, "internal".into()),
                    },
                    _ = ping.tick() => {
                        let idle = millis_since(started) - last_inbound.load(Ordering::Relaxed);
                        if u128::from(idle) >= IDLE_TIMEOUT.as_millis() {
                            return End::Close(1001, "idle".into());
                        }
                        let ping = sink.send(Message::Ping(Vec::new().into()));
                        match tokio::time::timeout(stall, ping).await {
                            Ok(Ok(())) => continue,
                            _ => return gone(),
                        }
                    }
                };
                // `message` holds its bytes until the write is over.
                let Delivery { ref event, .. } = message;
                match event {
                    StreamEvent::Data(bytes) => {
                        let send = sink.send(Message::Binary(bytes.clone().into()));
                        match tokio::time::timeout(stall, send).await {
                            Ok(Ok(())) => mark_progress(&progress),
                            Ok(Err(_)) => return gone(),
                            Err(_) => return End::Close(1001, "client_too_slow".into()),
                        }
                    }
                    StreamEvent::Close(code, reason) => {
                        return End::Ended(*code, reason.clone());
                    }
                }
            }
        };
        let read = async {
            loop {
                let message = stream.next().await;
                last_inbound.store(millis_since(started), Ordering::Relaxed);
                match message {
                    Some(Ok(Message::Binary(bytes))) if bytes.is_empty() => {
                        return End::Close(4400, "empty_message".into());
                    }
                    Some(Ok(Message::Binary(bytes))) if bytes.len() > MAX_CLIENT_MESSAGE => {
                        return End::Close(4413, "message_too_large".into());
                    }
                    Some(Ok(Message::Binary(bytes))) => {
                        state.hub.client_data(&handle, bytes.to_vec()).await;
                        // Waiting for the tunnel is not the client being idle.
                        last_inbound.store(millis_since(started), Ordering::Relaxed);
                    }
                    Some(Ok(Message::Text(_))) => {
                        return End::Close(4400, "text_message".into());
                    }
                    Some(Ok(Message::Close(frame))) => {
                        let (code, reason) = frame
                            .map(|f| (f.code, f.reason.to_string()))
                            .unwrap_or((1000, String::new()));
                        return End::Gone(code, reason);
                    }
                    Some(Err(_)) => return End::Close(4413, "message_too_large".into()),
                    None => return gone(),
                    Some(Ok(_)) => {}
                }
            }
        };
        tokio::select! {
            end = write => end,
            end = read => end,
            (code, reason) = aborted => End::Ended(code, reason),
        }
    };
    // The queue goes first: nothing stays buffered while the close is sent.
    drop(rx);
    let (farewell, report) = match end {
        End::Gone(code, reason) => (None, Some((code, reason))),
        End::Close(code, reason) => (Some((code, reason.clone())), Some((code, reason))),
        End::Ended(code, reason) => (Some((code, reason)), None),
    };
    if let Some((code, reason)) = report {
        state.hub.client_closed(&handle, code, &reason);
    }
    if let Some((code, reason)) = farewell {
        let send = sink.send(close_message(code, &reason));
        let _ = tokio::time::timeout(CLOSE_TIMEOUT, send).await;
    }
}
