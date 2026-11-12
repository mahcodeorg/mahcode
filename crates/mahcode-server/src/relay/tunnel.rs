//! Daemon tunnel endpoint `GET /v1/tunnel` (design §3).

use std::net::SocketAddr;
use std::time::Instant;

use axum::extract::ws::{CloseFrame, Message, WebSocket, WebSocketUpgrade};
use axum::extract::{ConnectInfo, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::Response;
use futures_util::{SinkExt, StreamExt};

use super::RelayState;
use super::http::{bearer, error, throttled};
use super::hub::{StreamEvent, TunnelOut};
use super::limits::{IDLE_TIMEOUT, MAX_NAME, PING_INTERVAL};
use crate::relay_proto::TUNNEL_PROTOCOL;
use crate::relay_proto::control::{Control, Limits};
use crate::relay_proto::frame::{Frame, FrameType};
use crate::relay_proto::ids::{constant_time_eq, is_hex_id, sha256_hex, unix_now};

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
    let Some(machine_id) = authenticate(&state, &headers) else {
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

fn authenticate(state: &RelayState, headers: &HeaderMap) -> Option<String> {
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
    let (generation, mut out_rx) = state.hub.attach_tunnel(&machine_id);
    let _ = state.db.touch_machine(&machine_id);
    tracing::info!(%machine_id, "relay: tunnel connected");
    let (mut sink, mut stream) = socket.split();
    let hello = Control::Hello {
        machine_id: machine_id.clone(),
        server_time: unix_now(),
        limits: Limits {
            max_streams: 32,
            max_message: 65_535,
        },
    };
    let mut alive = sink
        .send(Message::Binary(Frame::control(&hello).encode().into()))
        .await
        .is_ok();
    let mut ping = tokio::time::interval(PING_INTERVAL);
    ping.tick().await;
    let mut last_inbound = Instant::now();
    while alive {
        tokio::select! {
            out = out_rx.recv() => match out {
                Some(TunnelOut::Frame(bytes)) => {
                    alive = sink.send(Message::Binary(bytes.into())).await.is_ok();
                }
                Some(TunnelOut::Close(code, reason)) => {
                    let _ = sink.send(close_message(code, &reason)).await;
                    alive = false;
                }
                None => alive = false,
            },
            message = stream.next() => {
                last_inbound = Instant::now();
                match message {
                    Some(Ok(Message::Binary(bytes))) => {
                        match Frame::decode(&bytes) {
                            Ok(frame) => handle_frame(&state, &machine_id, generation, frame),
                            Err(_) => {
                                let _ = sink.send(close_message(1002, "bad_frame")).await;
                                alive = false;
                            }
                        }
                    }
                    Some(Ok(Message::Text(_))) => {
                        let _ = sink.send(close_message(1002, "text_frame")).await;
                        alive = false;
                    }
                    Some(Ok(Message::Close(_))) | Some(Err(_)) | None => alive = false,
                    Some(Ok(_)) => {}
                }
            }
            _ = ping.tick() => {
                if last_inbound.elapsed() >= IDLE_TIMEOUT {
                    let _ = sink.send(close_message(1001, "idle")).await;
                    alive = false;
                } else {
                    alive = sink.send(Message::Ping(Vec::new().into())).await.is_ok();
                }
            }
        }
    }
    state.hub.detach_tunnel(&machine_id, generation);
    tracing::info!(%machine_id, "relay: tunnel disconnected");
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
