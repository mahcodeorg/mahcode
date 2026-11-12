//! Outbound tunnel: dial, ping, reconnect, demux, reconciliation (design §3).

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use futures_util::{SinkExt, StreamExt};
use tokio::sync::{mpsc, oneshot};
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::http::HeaderValue;
use tokio_tungstenite::tungstenite::{Error as WsError, Message};

use super::{LinkState, RelayError, RelayHandle, session};
use crate::relay_proto::TUNNEL_PROTOCOL;
use crate::relay_proto::control::Control;
use crate::relay_proto::frame::{Frame, FrameType, OpenPayload};

const PING_INTERVAL: Duration = Duration::from_secs(25);
const IDLE_TIMEOUT: Duration = Duration::from_secs(75);
const REQUEST_TIMEOUT: Duration = Duration::from_secs(10);

type Pending = Arc<Mutex<HashMap<u64, oneshot::Sender<Control>>>>;

/// Sender side of a live tunnel.
#[derive(Clone)]
pub struct Link {
    out: mpsc::UnboundedSender<Vec<u8>>,
    pending: Pending,
    next_req: Arc<AtomicU64>,
    /// Machine id from `hello`.
    pub machine_id: String,
}

impl Link {
    /// Whether both handles refer to the same tunnel connection.
    pub fn same(&self, other: &Self) -> bool {
        self.out.same_channel(&other.out)
    }

    /// Queue a frame.
    pub fn send(&self, frame: &Frame) {
        let _ = self.out.send(frame.encode());
    }

    /// Send a control request and await its answer (10 s).
    pub async fn request(&self, build: impl FnOnce(u64) -> Control) -> Result<Control, RelayError> {
        let req = self.next_req.fetch_add(1, Ordering::Relaxed) + 1;
        let (tx, rx) = oneshot::channel();
        self.pending
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .insert(req, tx);
        self.send(&Frame::control(&build(req)));
        match tokio::time::timeout(REQUEST_TIMEOUT, rx).await {
            Ok(Ok(Control::Ack {
                ok: false, error, ..
            })) => Err(RelayError::Upstream(
                error.unwrap_or_else(|| "error".into()),
            )),
            Ok(Ok(reply)) => Ok(reply),
            Ok(Err(_)) => Err(RelayError::Offline),
            Err(_) => {
                self.pending
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner)
                    .remove(&req);
                Err(RelayError::Upstream("relay request timed out".into()))
            }
        }
    }
}

enum DialError {
    Rejected,
    Throttled(u64),
    Other(String),
}

/// Reconnect backoff: 1 s doubling to 60 s, jitter 50–100 %.
pub(crate) struct Backoff {
    step: Duration,
}

impl Backoff {
    pub(crate) fn new() -> Self {
        Self {
            step: Duration::from_secs(1),
        }
    }

    pub(crate) fn reset(&mut self) {
        self.step = Duration::from_secs(1);
    }

    pub(crate) fn next_delay(&mut self) -> Duration {
        let [byte] = crate::relay_proto::ids::random_bytes::<1>();
        let factor = 0.5 + f64::from(byte) / 510.0;
        let delay = self.step.mul_f64(factor);
        self.step = (self.step * 2).min(Duration::from_secs(60));
        delay
    }
}

/// Tunnel task: runs until aborted or the credential is rejected.
pub(crate) async fn run(handle: RelayHandle) {
    let mut backoff = Backoff::new();
    loop {
        let Some(runtime) = handle.runtime() else {
            return;
        };
        let (Some(file), Some(secret)) = (runtime.files.state(), runtime.files.machine_secret())
        else {
            handle.set_status(LinkState::Disabled, None);
            return;
        };
        handle.set_status(LinkState::Connecting, None);
        match dial(&file.relay_url, &file.machine_id, &secret).await {
            Ok(socket) => {
                let started = Instant::now();
                let error = serve(&handle, socket).await;
                handle.set_link(None);
                if started.elapsed() >= Duration::from_secs(60) {
                    backoff.reset();
                }
                tracing::info!(reason = %error, "relay: tunnel closed");
                handle.set_status(LinkState::Offline, Some(error));
            }
            Err(DialError::Rejected) => {
                tracing::warn!("relay: machine credential rejected; run `mc relay connect` again");
                handle.set_status(
                    LinkState::CredentialRejected,
                    Some("credential_rejected".into()),
                );
                return;
            }
            Err(DialError::Throttled(secs)) => {
                handle.set_status(LinkState::Offline, Some("throttled".into()));
                tokio::time::sleep(Duration::from_secs(secs.clamp(1, 900))).await;
                continue;
            }
            Err(DialError::Other(error)) => {
                tracing::debug!(%error, "relay: dial failed");
                handle.set_status(LinkState::Offline, Some(error));
            }
        }
        tokio::time::sleep(backoff.next_delay()).await;
    }
}

type Socket =
    tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>>;

/// `https://host` → `wss://host`.
pub(crate) fn ws_url(relay_url: &str, path: &str) -> String {
    let base = if let Some(rest) = relay_url.strip_prefix("https://") {
        format!("wss://{rest}")
    } else if let Some(rest) = relay_url.strip_prefix("http://") {
        format!("ws://{rest}")
    } else {
        relay_url.to_string()
    };
    format!("{base}{path}")
}

async fn dial(relay_url: &str, machine_id: &str, secret: &str) -> Result<Socket, DialError> {
    let mut request = ws_url(relay_url, "/v1/tunnel")
        .into_client_request()
        .map_err(|e| DialError::Other(e.to_string()))?;
    let auth = HeaderValue::from_str(&format!("Bearer {machine_id}.{secret}"))
        .map_err(|_| DialError::Other("invalid credential".into()))?;
    request.headers_mut().insert("authorization", auth);
    request.headers_mut().insert(
        "sec-websocket-protocol",
        HeaderValue::from_static(TUNNEL_PROTOCOL),
    );
    let connect = tokio_tungstenite::connect_async(request);
    match tokio::time::timeout(Duration::from_secs(20), connect).await {
        Ok(Ok((socket, _))) => Ok(socket),
        Ok(Err(WsError::Http(response))) => match response.status().as_u16() {
            401 => Err(DialError::Rejected),
            429 => Err(DialError::Throttled(
                response
                    .headers()
                    .get("retry-after")
                    .and_then(|v| v.to_str().ok())
                    .and_then(|v| v.trim().parse().ok())
                    .unwrap_or(60),
            )),
            status => Err(DialError::Other(format!("relay answered HTTP {status}"))),
        },
        Ok(Err(error)) => Err(DialError::Other(error.to_string())),
        Err(_) => Err(DialError::Other("connect timeout".into())),
    }
}

async fn serve(handle: &RelayHandle, socket: Socket) -> String {
    let (mut sink, mut stream) = socket.split();
    let (out_tx, mut out_rx) = mpsc::unbounded_channel::<Vec<u8>>();
    let (ended_tx, mut ended_rx) = mpsc::unbounded_channel::<u32>();
    let pending: Pending = Arc::default();
    let mut link: Option<Link> = None;
    let mut sessions: HashMap<u32, mpsc::UnboundedSender<Vec<u8>>> = HashMap::new();
    let mut ping = tokio::time::interval(PING_INTERVAL);
    ping.tick().await;
    let mut last_inbound = Instant::now();
    loop {
        tokio::select! {
            Some(bytes) = out_rx.recv() => {
                if sink.send(Message::Binary(bytes.into())).await.is_err() {
                    return "send failed".into();
                }
            }
            Some(stream_id) = ended_rx.recv() => { sessions.remove(&stream_id); }
            message = stream.next() => {
                last_inbound = Instant::now();
                let bytes = match message {
                    Some(Ok(Message::Binary(bytes))) => bytes,
                    Some(Ok(Message::Close(frame))) => {
                        return frame.map_or_else(|| "closed".into(), |f| format!("closed {} {}", u16::from(f.code), f.reason));
                    }
                    Some(Ok(Message::Text(_))) => return "protocol error: text frame".into(),
                    Some(Ok(_)) => continue,
                    Some(Err(error)) => return error.to_string(),
                    None => return "connection lost".into(),
                };
                let Ok(frame) = Frame::decode(&bytes) else {
                    let _ = sink.send(Message::Close(None)).await;
                    return "protocol error: bad frame".into();
                };
                match frame.kind {
                    FrameType::Control => {
                        let Ok(control) = serde_json::from_slice::<Control>(&frame.payload) else { continue };
                        match control {
                            Control::Hello { machine_id, .. } => {
                                let new_link = Link {
                                    out: out_tx.clone(),
                                    pending: Arc::clone(&pending),
                                    next_req: Arc::default(),
                                    machine_id,
                                };
                                handle.set_link(Some(new_link.clone()));
                                handle.set_status(LinkState::Online, None);
                                tracing::info!("relay: tunnel online");
                                tokio::spawn(reconcile(handle.clone(), new_link.clone()));
                                link = Some(new_link);
                            }
                            reply => {
                                if let Some(req) = reply.req() {
                                    let waiter = pending.lock().unwrap_or_else(std::sync::PoisonError::into_inner).remove(&req);
                                    if let Some(waiter) = waiter {
                                        let _ = waiter.send(reply);
                                    }
                                }
                            }
                        }
                    }
                    FrameType::Open => {
                        let (Some(link), Ok(open)) = (&link, serde_json::from_slice::<OpenPayload>(&frame.payload)) else {
                            continue;
                        };
                        let (tx, rx) = mpsc::unbounded_channel();
                        sessions.insert(frame.stream_id, tx);
                        let ctx = session::StreamCtx {
                            handle: handle.clone(),
                            link: link.clone(),
                            stream_id: frame.stream_id,
                            ended: ended_tx.clone(),
                        };
                        tokio::spawn(session::run(ctx, open, rx));
                    }
                    FrameType::Data => {
                        if let Some(tx) = sessions.get(&frame.stream_id) {
                            if tx.send(frame.payload).is_err() {
                                sessions.remove(&frame.stream_id);
                            }
                        }
                    }
                    FrameType::Close => { sessions.remove(&frame.stream_id); }
                    FrameType::Unknown(_) => tracing::debug!("relay: ignoring unknown frame type"),
                }
            }
            _ = ping.tick() => {
                if last_inbound.elapsed() >= IDLE_TIMEOUT {
                    return "idle timeout".into();
                }
                if sink.send(Message::Ping(Vec::new().into())).await.is_err() {
                    return "ping failed".into();
                }
            }
        }
    }
}

/// Revoke every relay token that has no `relay_devices` row (design §3.2).
async fn reconcile(handle: RelayHandle, link: Link) {
    let Some(runtime) = handle.runtime() else {
        return;
    };
    let Ok(Control::ClientTokens { tokens, .. }) =
        link.request(|req| Control::ListClientTokens { req }).await
    else {
        return;
    };
    let Ok(devices) = runtime.db.list_relay_devices() else {
        return;
    };
    for token in tokens {
        if !devices
            .iter()
            .any(|device| device.token_id == token.token_id)
        {
            let token_id = token.token_id.clone();
            if link
                .request(|req| Control::RevokeClientToken { req, token_id })
                .await
                .is_ok()
            {
                tracing::info!(token_id = %token.token_id, "relay: revoked orphaned client token");
            }
        }
    }
}
