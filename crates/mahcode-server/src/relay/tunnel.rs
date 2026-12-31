//! Daemon tunnel endpoint `GET /v1/tunnel` (design §3).

use std::net::SocketAddr;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use axum::extract::ws::{CloseFrame, Message, WebSocket, WebSocketUpgrade};
use axum::extract::{ConnectInfo, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::Response;
use futures_util::stream::SplitSink;
use futures_util::{SinkExt, StreamExt};

use super::RelayState;
use super::http::{bearer, error, throttled};
use super::hub::{StreamEvent, TunnelOut};
use super::limits::{IDLE_TIMEOUT, MAX_NAME, PING_INTERVAL};
use crate::relay_proto::TUNNEL_PROTOCOL;
use crate::relay_proto::control::{Control, Limits};
use crate::relay_proto::frame::{Frame, FrameType};
use crate::relay_proto::ids::{constant_time_eq, is_hex_id, sha256_hex, unix_now};

/// Longest the farewell to a daemon may take.
const CLOSE_TIMEOUT: Duration = Duration::from_secs(2);

/// `GET /v1/tunnel`: authenticate the machine, then upgrade.
pub async fn tunnel_handler(
    State(state): State<RelayState>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    ws: WebSocketUpgrade,
) -> Response {
    let key = state.client_key(peer, &headers);
    let now = Instant::now();
    if let Some(remaining) = state.throttle.blocked_for(key, now) {
        return throttled(remaining.as_secs());
    }
    let Some(machine_id) = authenticate_machine(&state, &headers) else {
        if state.throttle.record_failure(key, now).is_some() {
            tracing::warn!(client = %key, "relay: blocking client after failed tunnel auth");
        }
        return error(StatusCode::UNAUTHORIZED, "unauthorized");
    };
    if !super::offered_protocols(&headers)
        .iter()
        .any(|p| p == TUNNEL_PROTOCOL)
    {
        return error(StatusCode::BAD_REQUEST, "missing_subprotocol");
    }
    ws.protocols([TUNNEL_PROTOCOL])
        .max_message_size(1 << 20)
        .on_upgrade(move |socket| run_tunnel(state, machine_id, socket))
}

pub(crate) fn authenticate_machine(state: &RelayState, headers: &HeaderMap) -> Option<String> {
    let (machine_id, secret) = bearer(headers)?.split_once('.')?;
    if !is_hex_id(machine_id, 32) {
        return None;
    }
    let stored = state.db.machine_secret_hash(machine_id).ok()??;
    constant_time_eq(stored.as_bytes(), sha256_hex(secret).as_bytes())
        .then(|| machine_id.to_string())
}

fn close_message(code: u16, reason: &str) -> Message {
    Message::Close(Some(CloseFrame {
        code,
        reason: reason.to_string().into(),
    }))
}

async fn run_tunnel(state: RelayState, machine_id: String, socket: WebSocket) {
    let (generation, out_tx, mut out_rx) = state.hub.attach_tunnel(&machine_id);
    let _ = state.db.touch_machine(&machine_id);
    tracing::info!(%machine_id, "relay: tunnel connected");
    let (mut sink, mut stream) = socket.split();
    let stall = state.hub.limits().write_stall;
    let hello = Control::Hello {
        machine_id: machine_id.clone(),
        server_time: unix_now(),
        limits: Limits {
            max_streams: 32,
            max_message: 65_535,
        },
    };
    let started = Instant::now();
    let last_inbound = AtomicU64::new(0);
    let overflowed = out_tx.overflowed();
    drop(out_tx);
    // Writing and reading run side by side: a daemon that is slow to take
    // frames must not keep its own frames from being read.
    let farewell = {
        let write = async {
            let hello = Message::Binary(Frame::control(&hello).encode().into());
            if !timed_send(&mut sink, hello, stall).await {
                return None;
            }
            let mut ping = tokio::time::interval(PING_INTERVAL);
            ping.tick().await;
            loop {
                tokio::select! {
                    out = out_rx.recv() => match out {
                        // The permit holds the bytes until the write is over.
                        Some((TunnelOut::Frame(bytes), _permit)) => {
                            let message = Message::Binary(bytes.into());
                            if !timed_send(&mut sink, message, stall).await {
                                return None;
                            }
                        }
                        Some((TunnelOut::Close(code, reason), _)) => return Some((code, reason)),
                        None => return None,
                    },
                    _ = ping.tick() => {
                        let elapsed = started.elapsed().as_millis();
                        let inbound = u128::from(last_inbound.load(Ordering::Relaxed));
                        if elapsed.saturating_sub(inbound) >= IDLE_TIMEOUT.as_millis() {
                            return Some((1001, "idle".to_string()));
                        }
                        let ping = Message::Ping(Vec::new().into());
                        if !timed_send(&mut sink, ping, stall).await {
                            return None;
                        }
                    }
                }
            }
        };
        let read = async {
            loop {
                let message = stream.next().await;
                let elapsed = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
                last_inbound.store(elapsed, Ordering::Relaxed);
                match message {
                    Some(Ok(Message::Binary(bytes))) => match Frame::decode(&bytes) {
                        Ok(frame) => handle_frame(&state, &machine_id, generation, frame),
                        Err(_) => return Some((1002, "bad_frame".to_string())),
                    },
                    Some(Ok(Message::Text(_))) => return Some((1002, "text_frame".to_string())),
                    Some(Ok(Message::Close(_))) | Some(Err(_)) | None => return None,
                    Some(Ok(_)) => {}
                }
            }
        };
        tokio::select! {
            farewell = write => farewell,
            farewell = read => farewell,
            () = overflowed => Some((1001, "backlog".to_string())),
        }
    };
    state.hub.detach_tunnel(&machine_id, generation);
    drop(out_rx);
    if let Some((code, reason)) = farewell {
        timed_send(&mut sink, close_message(code, &reason), CLOSE_TIMEOUT).await;
    }
    tracing::info!(%machine_id, "relay: tunnel disconnected");
}

/// Send within `limit`; false when the socket is failed or stuck.
async fn timed_send(
    sink: &mut SplitSink<WebSocket, Message>,
    message: Message,
    limit: Duration,
) -> bool {
    matches!(
        tokio::time::timeout(limit, sink.send(message)).await,
        Ok(Ok(()))
    )
}

fn handle_frame(state: &RelayState, machine_id: &str, generation: u64, frame: Frame) {
    match frame.kind {
        FrameType::Data if frame.stream_id != 0 && !frame.payload.is_empty() => {
            let event = StreamEvent::Data(frame.payload);
            state
                .hub
                .daemon_frame(machine_id, generation, frame.stream_id, event);
        }
        FrameType::Close if frame.stream_id != 0 => {
            let (code, reason) = frame.close_parts();
            let event = StreamEvent::Close(code, reason);
            state
                .hub
                .daemon_frame(machine_id, generation, frame.stream_id, event);
        }
        FrameType::Control if frame.stream_id == 0 => {
            if let Ok(control) = serde_json::from_slice::<Control>(&frame.payload) {
                if let Some(reply) = handle_control(state, machine_id, control) {
                    state.hub.send_control(machine_id, &Frame::control(&reply));
                }
            }
        }
        _ => tracing::debug!(kind = ?frame.kind, "relay: ignoring tunnel frame"),
    }
}

fn ack(req: u64, result: Result<(), &str>) -> Control {
    Control::Ack {
        req,
        ok: result.is_ok(),
        error: result.err().map(str::to_string),
    }
}

/// Apply a daemon control request; returns the reply.
pub(crate) fn handle_control(
    state: &RelayState,
    machine_id: &str,
    control: Control,
) -> Option<Control> {
    let db = &state.db;
    let reply = match control {
        Control::AddClientToken {
            req,
            token_id,
            token_hash,
            label,
        } => {
            let valid = is_hex_id(&token_id, 16)
                && is_hex_id(&token_hash, 64)
                && label.chars().count() <= MAX_NAME;
            let result = if !valid {
                Err("bad_request")
            } else {
                db.add_token(machine_id, &token_id, &token_hash, &label)
                    .map_err(|_| "conflict")
            };
            ack(req, result)
        }
        Control::RevokeClientToken { req, token_id } => {
            let result = db
                .revoke_token(machine_id, &token_id)
                .map_err(|_| "internal");
            state.hub.close_token_streams(machine_id, &token_id);
            ack(req, result)
        }
        Control::ListClientTokens { req } => match db.list_tokens(machine_id) {
            Ok(tokens) => Control::ClientTokens { req, tokens },
            Err(_) => ack(req, Err("internal")),
        },
        Control::OpenPairing {
            req,
            pairing_id,
            gate_hash,
            expires_at,
        } => {
            let result = if !is_hex_id(&pairing_id, 16)
                || !is_hex_id(&gate_hash, 64)
                || expires_at <= unix_now()
            {
                Err("bad_request")
            } else if state
                .hub
                .open_pairing(machine_id, &pairing_id, &gate_hash, expires_at)
            {
                Ok(())
            } else {
                Err("too_many_pairings")
            };
            ack(req, result)
        }
        Control::ClosePairing { req, pairing_id } => {
            state.hub.close_pairing(machine_id, &pairing_id);
            ack(req, Ok(()))
        }
        Control::SetMachineName { req, name } => {
            let name = crate::relay_proto::pairing::sanitize_device_name(&name);
            ack(
                req,
                db.set_machine_name(machine_id, &name)
                    .map_err(|_| "internal"),
            )
        }
        Control::UnregisterMachine { req } => {
            let result = db.delete_machine(machine_id).map_err(|_| "internal");
            state
                .hub
                .send_control(machine_id, &Frame::control(&ack(req, result)));
            state.hub.remove_machine(machine_id);
            tracing::info!(%machine_id, "relay: machine unregistered");
            return None;
        }
        Control::Hello { .. }
        | Control::Ack { .. }
        | Control::ClientTokens { .. }
        | Control::Unknown => {
            return None;
        }
    };
    Some(reply)
}
