//! One relay stream: Noise responder, device admission, inner dispatch
//! (design §4.3, §5).

use std::collections::HashMap;
use std::time::Duration;

use tokio::sync::mpsc::{self, UnboundedReceiver, UnboundedSender};
use tokio::task::AbortHandle;

use super::proxy_http::{self, ProxyCtx};
use super::proxy_ws::{self, WsCmd};
use super::tunnel::Link;
use super::{RelayHandle, pair_stream};
use crate::relay_proto::frame::{Frame, OpenPayload};
use crate::relay_proto::inner::{Inner, Reassembler, chunk_message};
use crate::relay_proto::noise::{Handshake, Purpose, Transport, prologue};

const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(15);
const MAX_HTTP_IN_FLIGHT: usize = 64;
const MAX_SOCKETS: usize = 8;

/// Per-stream context; dropping it tells the tunnel the stream ended.
pub(crate) struct StreamCtx {
    pub(crate) handle: RelayHandle,
    pub(crate) link: Link,
    pub(crate) stream_id: u32,
    pub(crate) ended: UnboundedSender<u32>,
}

impl StreamCtx {
    /// Send `CLOSE` for this stream.
    pub(crate) fn close(&self, code: u16, reason: &str) {
        self.link.send(&Frame::close(self.stream_id, code, reason));
    }
}

impl Drop for StreamCtx {
    fn drop(&mut self) {
        let _ = self.ended.send(self.stream_id);
    }
}

/// Established Noise channel with inner framing.
pub(crate) struct Channel {
    transport: Transport,
    reassembler: Reassembler,
}

/// Result of feeding one transport message.
pub(crate) enum Incoming {
    /// A complete inner message.
    Message(Inner),
    /// Non-final chunk or malformed JSON (reported as `bad_message`).
    Partial,
    /// Assembled message was not valid JSON.
    Malformed,
}

impl Channel {
    /// Encrypt, chunk and send one inner message.
    pub(crate) fn send(&mut self, ctx: &StreamCtx, message: &Inner) -> Result<(), u16> {
        for chunk in chunk_message(&message.to_bytes()) {
            let ciphertext = self.transport.encrypt(&chunk).map_err(|_| 4400_u16)?;
            ctx.link.send(&Frame::data(ctx.stream_id, ciphertext));
        }
        Ok(())
    }

    /// Decrypt and reassemble one transport message.
    pub(crate) fn receive(&mut self, ciphertext: &[u8]) -> Result<Incoming, u16> {
        let plaintext = self.transport.decrypt(ciphertext).map_err(|_| 4400_u16)?;
        match self
            .reassembler
            .push(&plaintext)
            .map_err(|e| e.close_code())?
        {
            None => Ok(Incoming::Partial),
            Some(bytes) => {
                Ok(serde_json::from_slice(&bytes).map_or(Incoming::Malformed, Incoming::Message))
            }
        }
    }
}

/// Run one stream until it ends.
pub(crate) async fn run(ctx: StreamCtx, open: OpenPayload, mut rx: UnboundedReceiver<Vec<u8>>) {
    let Some(static_key) = ctx.handle.runtime().and_then(|rt| rt.files.static_key()) else {
        ctx.close(4500, "internal");
        return;
    };
    let purpose = match open {
        OpenPayload::Connect { .. } => Purpose::Connect,
        OpenPayload::Pair { .. } => Purpose::Pair,
    };
    if let OpenPayload::Connect { token_id, .. } = &open {
        if ctx.handle.handshake_throttled(token_id, false) {
            ctx.close(4429, "retry_after=60");
            return;
        }
    }
    let Ok(Some(msg1)) = tokio::time::timeout(HANDSHAKE_TIMEOUT, rx.recv()).await else {
        ctx.close(4400, "handshake_timeout");
        return;
    };
    let prologue = prologue(&ctx.link.machine_id, purpose);
    let mut handshake = match Handshake::responder(&static_key, &prologue) {
        Ok(handshake) => handshake,
        Err(_) => return ctx.close(4500, "internal"),
    };
    let remote = handshake
        .read(&msg1)
        .ok()
        .and_then(|()| handshake.remote_static());
    let Some(remote) = remote else {
        if let OpenPayload::Connect { token_id, .. } = &open {
            ctx.handle.handshake_throttled(token_id, true);
        }
        return ctx.close(4400, "handshake_failed");
    };
    let device = match &open {
        OpenPayload::Connect { token_id, .. } => {
            let device = ctx
                .handle
                .runtime()
                .and_then(|rt| rt.db.relay_device_by_key(&remote).ok().flatten())
                .filter(|device| device.token_id == *token_id);
            if device.is_none() {
                ctx.handle.handshake_throttled(token_id, true);
                return ctx.close(4403, "unknown_device");
            }
            device
        }
        OpenPayload::Pair { .. } => None,
    };
    let Ok(msg2) = handshake.write() else {
        return ctx.close(4400, "handshake_failed");
    };
    ctx.link.send(&Frame::data(ctx.stream_id, msg2));
    let Ok((transport, hash)) = handshake.finish() else {
        return ctx.close(4400, "handshake_failed");
    };
    let channel = Channel {
        transport,
        reassembler: Reassembler::default(),
    };
    match (open, device) {
        (OpenPayload::Connect { .. }, Some(device)) => {
            serve_connect(ctx, channel, rx, device.id).await
        }
        (OpenPayload::Pair { pairing_id, .. }, _) => {
            pair_stream::run_pair_stream(ctx, channel, rx, pairing_id, remote, hash).await;
        }
        _ => {}
    }
}

async fn serve_connect(
    ctx: StreamCtx,
    mut channel: Channel,
    mut rx: UnboundedReceiver<Vec<u8>>,
    device_id: String,
) {
    let Some(runtime) = ctx.handle.runtime() else {
        return;
    };
    let machine_name = runtime
        .files
        .state()
        .map(|s| s.machine_name)
        .unwrap_or_default();
    let hello = Inner::Hello {
        v: 1,
        device_id: device_id.clone(),
        machine_name,
        daemon_version: env!("CARGO_PKG_VERSION").to_string(),
    };
    if channel.send(&ctx, &hello).is_err() {
        return ctx.close(4400, "encrypt_failed");
    }
    let _ = runtime.db.touch_relay_device(&device_id);
    let proxy = ProxyCtx::new(&runtime.loopback, ctx.handle.internal_token(), &device_id);
    let (out_tx, mut out_rx) = mpsc::unbounded_channel::<Inner>();
    let mut requests: HashMap<u32, AbortHandle> = HashMap::new();
    let mut sockets: HashMap<u32, (UnboundedSender<WsCmd>, AbortHandle)> = HashMap::new();
    let mut revoked = ctx.handle.revocations();
    ctx.handle
        .register_live(&device_id, ctx.stream_id, &ctx.link);
    loop {
        tokio::select! {
            inbound = rx.recv() => {
                let Some(ciphertext) = inbound else { break };
                match channel.receive(&ciphertext) {
                    Ok(Incoming::Message(message)) => {
                        let _ = runtime.db.touch_relay_device(&device_id);
                        dispatch(message, &proxy, &out_tx, &mut requests, &mut sockets);
                    }
                    Ok(Incoming::Partial) => {}
                    Ok(Incoming::Malformed) => {
                        let error = Inner::Error { id: None, code: "bad_message".into(), message: "invalid JSON".into() };
                        let _ = out_tx.send(error);
                    }
                    Err(code) => { ctx.close(code, "protocol_error"); break; }
                }
            }
            Some(message) = out_rx.recv() => {
                match &message {
                    Inner::HttpResponse { id, .. } | Inner::Error { id: Some(id), .. } => { requests.remove(id); }
                    Inner::WsClose { id, .. } => { sockets.remove(id); }
                    _ => {}
                }
                if let Err(code) = channel.send(&ctx, &message) {
                    ctx.close(code, "encrypt_failed");
                    break;
                }
            }
            revocation = revoked.recv() => {
                if revocation.is_ok_and(|id| id == device_id) {
                    break;
                }
            }
        }
    }
    ctx.handle.unregister_live(ctx.stream_id, &ctx.link);
    for (_, abort) in requests {
        abort.abort();
    }
    for (_, (_, abort)) in sockets {
        abort.abort();
    }
}

fn dispatch(
    message: Inner,
    proxy: &ProxyCtx,
    out: &UnboundedSender<Inner>,
    requests: &mut HashMap<u32, AbortHandle>,
    sockets: &mut HashMap<u32, (UnboundedSender<WsCmd>, AbortHandle)>,
) {
    match message {
        Inner::HttpRequest {
            id,
            method,
            path,
            headers,
            body,
            body_b64,
        } => {
            if requests.len() >= MAX_HTTP_IN_FLIGHT || requests.contains_key(&id) {
                let code = if requests.contains_key(&id) {
                    "bad_message"
                } else {
                    "too_many_requests"
                };
                let _ = out.send(Inner::Error {
                    id: Some(id),
                    code: code.into(),
                    message: code.into(),
                });
                return;
            }
            let (proxy, out) = (proxy.clone(), out.clone());
            let task = tokio::spawn(async move {
                let response =
                    proxy_http::forward(&proxy, id, &method, &path, &headers, body, body_b64).await;
                let _ = out.send(response);
            });
            requests.insert(id, task.abort_handle());
        }
        Inner::Cancel { id } => {
            if let Some(task) = requests.remove(&id) {
                task.abort();
            }
        }
        Inner::WsOpen { id, path, .. } => {
            if sockets.len() >= MAX_SOCKETS || sockets.contains_key(&id) {
                let _ = out.send(Inner::WsClose {
                    id,
                    code: 1013,
                    reason: "too_many_sockets".into(),
                    http_status: None,
                });
                return;
            }
            if !is_allowed_ws_path(&path) {
                let _ = out.send(Inner::WsClose {
                    id,
                    code: 1008,
                    reason: "bad_path".into(),
                    http_status: None,
                });
                return;
            }
            let (tx, rx) = mpsc::unbounded_channel();
            let task = tokio::spawn(proxy_ws::run(proxy.clone(), id, path, rx, out.clone()));
            sockets.insert(id, (tx, task.abort_handle()));
        }
        Inner::WsMessage {
            id,
            text,
            binary_b64,
        } => {
            if let Some((tx, _)) = sockets.get(&id) {
                let _ = tx.send(WsCmd::Message { text, binary_b64 });
            }
        }
        Inner::WsClose {
            id, code, reason, ..
        } => {
            if let Some((tx, _)) = sockets.remove(&id) {
                let _ = tx.send(WsCmd::Close { code, reason });
            }
        }
        Inner::Ping { nonce } => {
            let nonce: String = nonce.chars().take(32).collect();
            let _ = out.send(Inner::Pong { nonce });
        }
        _ => {}
    }
}

fn is_allowed_ws_path(path: &str) -> bool {
    if path == "/api/ws" {
        return true;
    }
    let Some(rest) = path.strip_prefix("/api/terminals/") else {
        return false;
    };
    let Some(id) = rest.strip_suffix("/ws") else {
        return false;
    };
    !id.is_empty()
        && !id.contains('/')
        && !id.contains("..")
        && !id.contains('?')
        && !id.contains('#')
        && !id.chars().any(char::is_whitespace)
}
