//! One relay stream: Noise responder, device admission, inner dispatch
//! (design §4.3, §5).

use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use tokio::sync::Semaphore;
use tokio::sync::broadcast::error::RecvError;
use tokio::sync::mpsc::UnboundedSender;
use tokio::task::AbortHandle;

use super::proxy_http::{self, ProxyCtx};
use super::proxy_ws::{self, WsCmd};
use super::tunnel::Link;
use super::{RelayHandle, pair_stream};
use crate::byte_queue::{self, ByteReceiver, ByteSender, Closed, Permit};
use crate::relay_proto::frame::{Frame, OpenPayload};
use crate::relay_proto::inner::{Inner, Reassembler, chunks};
use crate::relay_proto::noise::{Handshake, Purpose, Transport, prologue};

const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(15);
const MAX_HTTP_IN_FLIGHT: usize = 64;
const MAX_SOCKETS: usize = 8;
/// Daemon messages waiting for one client's session; producers wait beyond it.
const OUTBOUND_BYTES: usize = 8 * 1024 * 1024;
/// Pongs and errors, which the receive side must never wait for.
const NOTICE_BYTES: usize = 1024 * 1024;
/// Client commands waiting for one virtual socket.
const COMMAND_BYTES: usize = 8 * 1024 * 1024;
/// Ordinary HTTP requests one session runs at once; each response (up to
/// 16 MiB) stays in memory until it is queued.
const RESPONSE_SLOTS: usize = 6;
/// Noise authentication tag plus tunnel frame header.
const CHUNK_OVERHEAD: usize = 16 + 5;

/// Sender of inner messages toward the client.
pub(crate) type Outbound = ByteSender<Inner>;

/// Bytes `message` is charged while it waits.
pub(crate) fn cost(message: &Inner) -> usize {
    let payload = match message {
        Inner::HttpResponse { body, body_b64, .. } => {
            body.as_ref().map_or(0, String::len) + body_b64.as_ref().map_or(0, String::len)
        }
        Inner::WsMessage {
            text, binary_b64, ..
        } => text.as_ref().map_or(0, String::len) + binary_b64.as_ref().map_or(0, String::len),
        _ => 0,
    };
    payload + 256
}

fn notice(out: &Outbound, message: Inner) {
    let cost = cost(&message);
    let _ = out.control(message, cost);
}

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
    /// Wrap an established transport.
    pub(crate) fn new(transport: Transport) -> Self {
        Self {
            transport,
            reassembler: Reassembler::default(),
        }
    }

    /// Encrypt, chunk and send one inner message, waiting for tunnel room.
    pub(crate) async fn send(&mut self, ctx: &StreamCtx, message: &Inner) -> Result<(), u16> {
        for chunk in chunks(&message.to_bytes()) {
            let permit = reserve(ctx, chunk.len()).await?;
            self.send_chunk(ctx, &chunk, permit)?;
        }
        Ok(())
    }

    fn send_chunk(&mut self, ctx: &StreamCtx, chunk: &[u8], permit: Permit) -> Result<(), u16> {
        let ciphertext = self.transport.encrypt(chunk).map_err(|_| 4400_u16)?;
        ctx.link
            .send_data(&Frame::data(ctx.stream_id, ciphertext), permit)
            .map_err(|Closed| 4500)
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

async fn reserve(ctx: &StreamCtx, chunk: usize) -> Result<Permit, u16> {
    ctx.link
        .reserve(chunk + CHUNK_OVERHEAD)
        .await
        .map_err(|Closed| 4500)
}

/// The next transport message from the client.
pub(crate) async fn next_message(rx: &mut ByteReceiver<Vec<u8>>) -> Option<Vec<u8>> {
    rx.recv().await.map(|(bytes, _)| bytes)
}

/// Run one stream until it ends.
pub(crate) async fn run(ctx: StreamCtx, open: OpenPayload, mut rx: ByteReceiver<Vec<u8>>) {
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
    let Ok(Some(msg1)) = tokio::time::timeout(HANDSHAKE_TIMEOUT, next_message(&mut rx)).await
    else {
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
    let channel = Channel::new(transport);
    match (open, device) {
        (OpenPayload::Connect { .. }, Some(device)) => {
            serve_connect(ctx, channel, rx, device.id, remote).await
        }
        (OpenPayload::Pair { pairing_id, .. }, _) => {
            pair_stream::run_pair_stream(ctx, channel, rx, pairing_id, remote, hash).await;
        }
        _ => {}
    }
}

/// What a session is running for its client.
#[derive(Default)]
struct Tasks {
    requests: HashMap<u32, AbortHandle>,
    sockets: HashMap<u32, (ByteSender<WsCmd>, AbortHandle)>,
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

async fn serve_connect(
    ctx: StreamCtx,
    mut channel: Channel,
    mut rx: ByteReceiver<Vec<u8>>,
    device_id: String,
    remote: [u8; 32],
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
    if channel.send(&ctx, &hello).await.is_err() {
        return ctx.close(4400, "encrypt_failed");
    }
    let _ = runtime.db.touch_relay_device(&device_id);
    let proxy = ProxyCtx::new(&runtime.loopback, ctx.handle.internal_token(), &device_id);
    let slots = Arc::new(Semaphore::new(RESPONSE_SLOTS));
    let (out_tx, mut out_rx) = byte_queue::channel::<Inner>(OUTBOUND_BYTES, NOTICE_BYTES);
    let overflowed = out_tx.overflowed();
    let tasks = Mutex::new(Tasks::default());
    let channel = Mutex::new(channel);
    let mut revoked = ctx.handle.revocations();
    ctx.handle
        .register_live(&device_id, ctx.stream_id, &ctx.link);
    // Re-check after subscribing to revocations and registering live so a
    // revoke that raced with the handshake cannot slip past both checks.
    let still_exists = device_still_registered(&runtime.db, &remote, &device_id);
    if !still_exists {
        ctx.handle.unregister_live(ctx.stream_id, &ctx.link);
        return ctx.close(4403, "revoked");
    }
    // Receiving and sending run side by side: a full tunnel stops neither
    // client commands nor revocation.
    let receive = async {
        while let Some(ciphertext) = next_message(&mut rx).await {
            let incoming = lock(&channel).receive(&ciphertext);
            match incoming {
                Ok(Incoming::Message(message)) => {
                    let _ = runtime.db.touch_relay_device(&device_id);
                    dispatch(message, &proxy, &out_tx, &slots, &mut lock(&tasks));
                }
                Ok(Incoming::Partial) => {}
                Ok(Incoming::Malformed) => {
                    let error = Inner::Error {
                        id: None,
                        code: "bad_message".into(),
                        message: "invalid JSON".into(),
                    };
                    notice(&out_tx, error);
                }
                Err(code) => return ctx.close(code, "protocol_error"),
            }
        }
    };
    let send = async {
        // The permit keeps a message counted until all of it is in the tunnel.
        while let Some((message, _permit)) = out_rx.recv().await {
            match &message {
                Inner::HttpResponse { id, .. } | Inner::Error { id: Some(id), .. } => {
                    lock(&tasks).requests.remove(id);
                }
                Inner::WsClose { id, .. } => {
                    lock(&tasks).sockets.remove(id);
                }
                _ => {}
            }
            let bytes = message.to_bytes();
            drop(message);
            for chunk in chunks(&bytes) {
                let sent = match reserve(&ctx, chunk.len()).await {
                    Ok(permit) => lock(&channel).send_chunk(&ctx, &chunk, permit),
                    Err(code) => Err(code),
                };
                if let Err(code) = sent {
                    return ctx.close(code, "encrypt_failed");
                }
            }
        }
    };
    let revocation = async {
        loop {
            match revoked.recv().await {
                Ok(id) if id == device_id => return,
                Ok(_) => {}
                Err(RecvError::Lagged(_)) => {}
                Err(RecvError::Closed) => std::future::pending().await,
            }
        }
    };
    tokio::select! {
        () = receive => {}
        () = send => {}
        () = revocation => {}
        () = overflowed => ctx.close(1001, "overloaded"),
    }
    ctx.handle.unregister_live(ctx.stream_id, &ctx.link);
    let tasks = std::mem::take(&mut *lock(&tasks));
    for (_, abort) in tasks.requests {
        abort.abort();
    }
    for (_, (_, abort)) in tasks.sockets {
        abort.abort();
    }
}

fn dispatch(
    message: Inner,
    proxy: &ProxyCtx,
    out: &Outbound,
    slots: &Arc<Semaphore>,
    tasks: &mut Tasks,
) {
    let Tasks { requests, sockets } = tasks;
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
                notice(
                    out,
                    Inner::Error {
                        id: Some(id),
                        code: code.into(),
                        message: code.into(),
                    },
                );
                return;
            }
            let (proxy, out, slots) = (proxy.clone(), out.clone(), Arc::clone(slots));
            let task = tokio::spawn(async move {
                let mut slot = None;
                let response = proxy_http::forward(
                    &proxy, &slots, &mut slot, id, &method, &path, &headers, body, body_b64,
                )
                .await;
                let cost = cost(&response);
                let _ = out.send(response, cost).await;
                drop(slot);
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
                notice(
                    out,
                    Inner::WsClose {
                        id,
                        code: 1013,
                        reason: "too_many_sockets".into(),
                        http_status: None,
                    },
                );
                return;
            }
            if !is_allowed_ws_path(&path) {
                notice(
                    out,
                    Inner::WsClose {
                        id,
                        code: 1008,
                        reason: "bad_path".into(),
                        http_status: None,
                    },
                );
                return;
            }
            let (tx, rx) = byte_queue::channel(COMMAND_BYTES, NOTICE_BYTES);
            let task = tokio::spawn(proxy_ws::run(proxy.clone(), id, path, rx, out.clone()));
            sockets.insert(id, (tx, task.abort_handle()));
        }
        Inner::WsMessage {
            id,
            text,
            binary_b64,
        } => {
            let Some((tx, _)) = sockets.get(&id) else {
                return;
            };
            let cost = text.as_ref().map_or(0, String::len)
                + binary_b64.as_ref().map_or(0, String::len)
                + 256;
            let command = WsCmd::Message { text, binary_b64 };
            if tx.try_send(command, cost).is_err() && tx.has_overflowed() {
                // The daemon's socket is not taking commands: close it whole.
                if let Some((_, abort)) = sockets.remove(&id) {
                    abort.abort();
                }
                notice(
                    out,
                    Inner::WsClose {
                        id,
                        code: 1013,
                        reason: "overloaded".into(),
                        http_status: None,
                    },
                );
            }
        }
        Inner::WsClose {
            id, code, reason, ..
        } => {
            if let Some((tx, _)) = sockets.remove(&id) {
                let _ = tx.control(WsCmd::Close { code, reason }, 256);
            }
        }
        Inner::Ping { nonce } => {
            let nonce: String = nonce.chars().take(32).collect();
            notice(out, Inner::Pong { nonce });
        }
        _ => {}
    }
}

pub(super) fn device_still_registered(
    db: &crate::db::Database,
    remote: &[u8; 32],
    device_id: &str,
) -> bool {
    db.relay_device_by_key(remote)
        .ok()
        .flatten()
        .is_some_and(|d| d.id == device_id)
}

#[cfg(test)]
pub(super) async fn check_revocation_after_register(
    ctx: &StreamCtx,
    db: &crate::db::Database,
    remote: &[u8; 32],
    device_id: &str,
) -> bool {
    let _revoked = ctx.handle.revocations();
    ctx.handle
        .register_live(device_id, ctx.stream_id, &ctx.link);
    if !device_still_registered(db, remote, device_id) {
        ctx.handle.unregister_live(ctx.stream_id, &ctx.link);
        ctx.close(4403, "revoked");
        return false;
    }
    true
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
