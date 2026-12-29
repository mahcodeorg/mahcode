//! Multiplexed encrypted relay channel on a single background thread.
//!
//! Connects lazily on demand, enforces transport policy, handles Noise IK + `hello` v1,
//! multiplexes concurrent HTTP requests and virtual WebSockets, pings every 25 s, and tears
//! down immediately when `close()` is called or the last handle is dropped.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, TryRecvError, channel};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use polling::{Event as Ready, Events, Poller};
use tungstenite::Connector;

use super::link::{CloseInfo, Link, LinkOpenParams, RelayTarget, relay_socket_url};
use super::proto::ids::{b64std, b64std_decode};
use super::proto::inner::Inner;
use super::proto::{CLIENT_PROTOCOL, TOKEN_PROTOCOL_PREFIX};
use super::secrets::{RelayInfo, RelaySecrets};
use crate::model::auth::{
    AuthGate, DEFAULT_RETRY_AFTER_S, RELAY_REVOKED_MESSAGE, now_ms, throttled_message,
};
use crate::model::servers;

pub const PING_INTERVAL: Duration = Duration::from_secs(25);
pub const IDLE_TIMEOUT: Duration = Duration::from_secs(75);
pub const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(15);
pub const DEFAULT_REQUEST_TIMEOUT: Duration = Duration::from_secs(30);

const BASE_BACKOFF_MS: u64 = 500;
const MAX_BACKOFF_MS: u64 = 15_000;
const OFFLINE_MAX_BACKOFF_MS: u64 = 60_000;
const BUSY_MIN_BACKOFF_MS: u64 = 5_000;
const STREAM_KEY: usize = 1;

/// Request headers forwarded through the relay (never `authorization`).
pub const REQUEST_HEADER_ALLOW: &[&str] = &[
    "accept",
    "accept-language",
    "content-type",
    "if-none-match",
    "if-modified-since",
];

/// Decoded HTTP response carried over the relay channel.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RelayResponse {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

/// Events emitted by a [`VirtualSocket`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum VirtualSocketEvent {
    Opened,
    Message(String),
    Closed { code: u16, reason: String },
}

type SocketCallback = Arc<dyn Fn(VirtualSocketEvent) + Send + Sync>;

/// Human text for a failed connection attempt (matches `frontend/src/relay/channel.ts`).
pub fn close_message(code: u16) -> &'static str {
    match code {
        4503 => "Machine is offline (relay has no tunnel to it)",
        4409 => "Relay is busy — too many connections",
        4400 => "Relay protocol error",
        _ => "Cannot reach relay",
    }
}

fn parse_retry_after_secs(reason: &str) -> i64 {
    let Some(idx) = reason.find("retry_after=") else {
        return DEFAULT_RETRY_AFTER_S;
    };
    let rest = &reason[idx + "retry_after=".len()..];
    let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
    match digits.parse::<i64>() {
        Ok(secs) if secs > 0 => secs,
        _ => DEFAULT_RETRY_AFTER_S,
    }
}

fn jittered_delay(base_ms: u64) -> Duration {
    let mut buf = [0u8; 8];
    let _ = getrandom::getrandom(&mut buf);
    let frac = (u64::from_le_bytes(buf) as f64) / (u64::MAX as f64);
    let half = (base_ms as f64) * 0.5;
    Duration::from_millis((half + frac * half).round() as u64)
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

struct PendingRequest {
    method: String,
    path: String,
    headers: Vec<(String, String)>,
    body: Option<Vec<u8>>,
    reply: Sender<Result<RelayResponse, String>>,
    sent: bool,
}

struct SocketEntry {
    path: String,
    protocols: Vec<String>,
    callback: SocketCallback,
    opened_sent: bool,
    closed: bool,
}

#[derive(Default)]
struct SharedState {
    requests: HashMap<u32, PendingRequest>,
    sockets: HashMap<u32, SocketEntry>,
}

enum Cmd {
    Wake,
    Cancel { id: u32 },
    WsSend { id: u32, text: String },
    WsClose { id: u32, code: u16, reason: String },
}

struct ChannelCore {
    shared: Mutex<SharedState>,
    closed: AtomicBool,
    next_id: AtomicU32,
    commands: Sender<Cmd>,
    poller: Arc<Poller>,
}

/// Handle to a virtual WebSocket multiplexed over a [`RelayChannel`].
pub struct VirtualSocket {
    id: u32,
    core: Arc<ChannelCore>,
    closed: AtomicBool,
}

impl VirtualSocket {
    pub fn send_text(&self, text: String) -> Result<(), String> {
        if self.closed.load(Ordering::Acquire) || self.core.closed.load(Ordering::Acquire) {
            return Err("socket is not open".to_owned());
        }
        self.core
            .commands
            .send(Cmd::WsSend { id: self.id, text })
            .map_err(|_| "connection lost".to_owned())?;
        let _ = self.core.poller.notify();
        Ok(())
    }

    pub fn close(&self, code: u16, reason: &str) {
        if self.closed.swap(true, Ordering::AcqRel) {
            return;
        }
        let _ = self.core.commands.send(Cmd::WsClose {
            id: self.id,
            code,
            reason: reason.to_owned(),
        });
        let _ = self.core.poller.notify();
    }
}

impl Drop for VirtualSocket {
    fn drop(&mut self) {
        self.close(1000, "");
    }
}

/// Encrypted multiplexed channel to a daemon through a relay.
pub struct RelayChannel {
    core: Arc<ChannelCore>,
}

impl RelayChannel {
    /// Spawns the channel's background thread. Does not connect until the first demand.
    pub fn start(
        info: RelayInfo,
        secrets: RelaySecrets,
        gate: Arc<AuthGate>,
        connector: Option<Connector>,
    ) -> Arc<Self> {
        let (commands, inbox) = channel();
        let poller = Arc::new(Poller::new().expect("poller available"));
        let core = Arc::new(ChannelCore {
            shared: Mutex::new(SharedState::default()),
            closed: AtomicBool::new(false),
            next_id: AtomicU32::new(1),
            commands,
            poller: Arc::clone(&poller),
        });
        let worker_core = Arc::clone(&core);
        let _ = std::thread::Builder::new()
            .name("mahcode-relay".into())
            .spawn(move || {
                run_worker(info, secrets, gate, connector, worker_core, inbox, poller);
            });
        Arc::new(Self { core })
    }

    /// Sends one HTTP request through the relay, blocking until the response arrives
    /// (up to [`DEFAULT_REQUEST_TIMEOUT`]).
    pub fn request(
        &self,
        method: &str,
        path: &str,
        headers: &[(String, String)],
        body: Option<Vec<u8>>,
    ) -> Result<RelayResponse, String> {
        self.request_timeout(method, path, headers, body, DEFAULT_REQUEST_TIMEOUT)
    }

    /// Sends one HTTP request through the relay with a caller-specified timeout.
    /// On timeout, forgets the request, sends `Cancel { id }`, and returns `"Request timed out"`.
    pub fn request_timeout(
        &self,
        method: &str,
        path: &str,
        headers: &[(String, String)],
        body: Option<Vec<u8>>,
        timeout: Duration,
    ) -> Result<RelayResponse, String> {
        if self.core.closed.load(Ordering::Acquire) {
            return Err("Disconnected".to_owned());
        }
        let filtered: Vec<(String, String)> = headers
            .iter()
            .filter(|(k, _)| REQUEST_HEADER_ALLOW.contains(&k.to_ascii_lowercase().as_str()))
            .map(|(k, v)| (k.to_ascii_lowercase(), v.clone()))
            .collect();
        let id = self.core.next_id.fetch_add(1, Ordering::Relaxed);
        let (tx, rx) = channel();
        {
            let mut state = lock(&self.core.shared);
            if self.core.closed.load(Ordering::Acquire) {
                return Err("Disconnected".to_owned());
            }
            state.requests.insert(
                id,
                PendingRequest {
                    method: method.to_owned(),
                    path: path.to_owned(),
                    headers: filtered,
                    body,
                    reply: tx,
                    sent: false,
                },
            );
        }
        if self.core.commands.send(Cmd::Wake).is_err() {
            lock(&self.core.shared).requests.remove(&id);
            return Err("Disconnected".to_owned());
        }
        let _ = self.core.poller.notify();
        match rx.recv_timeout(timeout) {
            Ok(res) => res,
            Err(RecvTimeoutError::Timeout) => {
                let was_sent = lock(&self.core.shared)
                    .requests
                    .remove(&id)
                    .is_some_and(|r| r.sent);
                if was_sent {
                    let _ = self.core.commands.send(Cmd::Cancel { id });
                    let _ = self.core.poller.notify();
                }
                Err("Request timed out".to_owned())
            }
            Err(RecvTimeoutError::Disconnected) => Err("Disconnected".to_owned()),
        }
    }

    /// Opens a virtual WebSocket (for `/api/ws`) over this channel.
    pub fn open_socket(
        &self,
        path: &str,
        protocols: Vec<String>,
        on_event: impl Fn(VirtualSocketEvent) + Send + Sync + 'static,
    ) -> VirtualSocket {
        let id = self.core.next_id.fetch_add(1, Ordering::Relaxed);
        let callback: SocketCallback = Arc::new(on_event);
        if self.core.closed.load(Ordering::Acquire) {
            callback(VirtualSocketEvent::Closed {
                code: 1006,
                reason: String::new(),
            });
            return VirtualSocket {
                id,
                core: Arc::clone(&self.core),
                closed: AtomicBool::new(true),
            };
        }
        lock(&self.core.shared).sockets.insert(
            id,
            SocketEntry {
                path: path.to_owned(),
                protocols,
                callback: Arc::clone(&callback),
                opened_sent: false,
                closed: false,
            },
        );
        let _ = self.core.commands.send(Cmd::Wake);
        let _ = self.core.poller.notify();
        VirtualSocket {
            id,
            core: Arc::clone(&self.core),
            closed: AtomicBool::new(false),
        }
    }

    /// Immediately fails all waiting callers with `"Disconnected"` and stops the worker thread.
    pub fn close(&self) {
        if self.core.closed.swap(true, Ordering::AcqRel) {
            return;
        }
        let (requests, sockets) = {
            let mut state = lock(&self.core.shared);
            let reqs: Vec<_> = state.requests.drain().map(|(_, r)| r).collect();
            let socks: Vec<_> = state.sockets.drain().map(|(_, s)| s.callback).collect();
            (reqs, socks)
        };
        for req in requests {
            let _ = req.reply.send(Err("Disconnected".to_owned()));
        }
        for cb in sockets {
            cb(VirtualSocketEvent::Closed {
                code: 1006,
                reason: String::new(),
            });
        }
        let _ = self.core.poller.notify();
    }
}

impl Drop for RelayChannel {
    fn drop(&mut self) {
        self.close();
    }
}

struct WorkerState {
    failures: u32,
    next_attempt_at: Option<Instant>,
    last_error: String,
    link_target: Option<RelayTarget>,
}

impl WorkerState {
    fn fail_all_waiting(&self, core: &ChannelCore, msg: &str) {
        let (requests, sockets) = {
            let mut state = lock(&core.shared);
            let reqs: Vec<_> = state.requests.drain().map(|(_, r)| r).collect();
            let socks: Vec<_> = state.sockets.drain().map(|(_, s)| s.callback).collect();
            (reqs, socks)
        };
        for req in requests {
            let _ = req.reply.send(Err(msg.to_owned()));
        }
        for cb in sockets {
            cb(VirtualSocketEvent::Closed {
                code: 1006,
                reason: String::new(),
            });
        }
    }

    fn record_close(&mut self, gate: &AuthGate, code: u16, reason: &str) -> String {
        if code == 4401 || code == 4403 {
            gate.reject();
            self.last_error = RELAY_REVOKED_MESSAGE.to_owned();
            return self.last_error.clone();
        }
        if code == 4429 {
            let secs = parse_retry_after_secs(reason);
            gate.throttle(secs);
            let now = now_ms();
            let until = now.saturating_add(secs.saturating_mul(1000));
            self.last_error = throttled_message(until, now);
            return self.last_error.clone();
        }
        self.failures = self.failures.saturating_add(1);
        let cap = if code == 4503 {
            OFFLINE_MAX_BACKOFF_MS
        } else {
            MAX_BACKOFF_MS
        };
        let exp = self.failures.saturating_sub(1).min(8);
        let base = cap.min(BASE_BACKOFF_MS.saturating_mul(1u64 << exp));
        let mut delay = jittered_delay(base);
        if code == 4409 {
            delay = delay.max(Duration::from_millis(BUSY_MIN_BACKOFF_MS));
        }
        self.next_attempt_at = Some(Instant::now() + delay);
        self.last_error = close_message(code).to_owned();
        self.last_error.clone()
    }
}

fn has_demand(core: &ChannelCore) -> bool {
    let state = lock(&core.shared);
    !state.requests.is_empty() || !state.sockets.is_empty()
}

fn drain_cmds(inbox: &Receiver<Cmd>) -> Option<Vec<Cmd>> {
    let mut out = Vec::new();
    loop {
        match inbox.try_recv() {
            Ok(cmd) => out.push(cmd),
            Err(TryRecvError::Empty) => return Some(out),
            Err(TryRecvError::Disconnected) => return None,
        }
    }
}

fn build_http_request(id: u32, req: &PendingRequest) -> Inner {
    let (body, body_b64) = match req.body.as_ref() {
        None => (None, None),
        Some(bytes) => match std::str::from_utf8(bytes) {
            Ok(text) => (Some(text.to_owned()), None),
            Err(_) => (None, Some(b64std(bytes))),
        },
    };
    Inner::HttpRequest {
        id,
        method: req.method.clone(),
        path: req.path.clone(),
        headers: req.headers.clone(),
        body,
        body_b64,
    }
}

fn run_worker(
    info: RelayInfo,
    secrets: RelaySecrets,
    gate: Arc<AuthGate>,
    connector: Option<Connector>,
    core: Arc<ChannelCore>,
    inbox: Receiver<Cmd>,
    poller: Arc<Poller>,
) {
    let mut ws_state = WorkerState {
        failures: 0,
        next_attempt_at: None,
        last_error: "Cannot reach relay".to_owned(),
        link_target: relay_socket_url(&info.relay_url, &format!("/v1/connect/{}", info.machine_id))
            .ok(),
    };
    let mut events = Events::new();

    loop {
        if core.closed.load(Ordering::Acquire) {
            ws_state.fail_all_waiting(&core, "Disconnected");
            return;
        }
        let Some(cmds) = drain_cmds(&inbox) else {
            ws_state.fail_all_waiting(&core, "Disconnected");
            return;
        };
        for cmd in cmds {
            if let Cmd::WsClose { id, .. } = cmd {
                lock(&core.shared).sockets.remove(&id);
            }
        }
        if !has_demand(&core) {
            events.clear();
            let _ = poller.wait(&mut events, None);
            continue;
        }

        // Refuse to send credentials over disallowed transports.
        if !servers::can_send_token(&info.relay_url) {
            ws_state.fail_all_waiting(&core, servers::TOKEN_TRANSPORT_MESSAGE);
            continue;
        }

        // Check auth gate before attempting to connect.
        let permit = match gate.enter() {
            Ok(permit) => permit,
            Err(msg) => {
                ws_state.last_error = msg.clone();
                ws_state.fail_all_waiting(&core, &msg);
                continue;
            }
        };

        // Fail fast while waiting out backoff.
        if let Some(until) = ws_state.next_attempt_at {
            if Instant::now() < until {
                permit.report_connection_error();
                let err = ws_state.last_error.clone();
                ws_state.fail_all_waiting(&core, &err);
                continue;
            }
            ws_state.next_attempt_at = None;
        }

        let Some(target) = ws_state.link_target.as_ref() else {
            permit.report_connection_error();
            ws_state.fail_all_waiting(&core, "Cannot reach relay");
            continue;
        };
        let (Ok(daemon_key), Ok(device_key)) =
            (info.daemon_key_bytes(), secrets.device_private_key_bytes())
        else {
            permit.report_connection_error();
            ws_state.fail_all_waiting(&core, "Invalid relay credentials");
            continue;
        };

        let protocols = vec![
            CLIENT_PROTOCOL.to_owned(),
            format!("{TOKEN_PROTOCOL_PREFIX}{}", secrets.client_token),
        ];
        let prologue =
            super::proto::noise::prologue(&info.machine_id, super::proto::noise::Purpose::Connect);
        let deadline = Instant::now() + HANDSHAKE_TIMEOUT;

        let link = match Link::open(LinkOpenParams {
            target,
            protocols: &protocols,
            prologue: &prologue,
            static_key: &device_key,
            remote_static: &daemon_key,
            connector: connector.as_ref(),
            deadline,
            cancel: &core.closed,
        }) {
            Ok(link) => link,
            Err(close) => {
                drop(permit);
                if core.closed.load(Ordering::Acquire) {
                    ws_state.fail_all_waiting(&core, "Disconnected");
                    return;
                }
                let msg = ws_state.record_close(&gate, close.code, &close.reason);
                ws_state.fail_all_waiting(&core, &msg);
                continue;
            }
        };

        if core.closed.load(Ordering::Acquire) {
            drop(permit);
            ws_state.fail_all_waiting(&core, "Disconnected");
            return;
        }
        permit.report_status(101, None);

        let close = run_session(link, deadline, &core, &inbox, &poller, &mut ws_state);
        if core.closed.load(Ordering::Acquire) {
            ws_state.fail_all_waiting(&core, "Disconnected");
            return;
        }
        let msg = ws_state.record_close(&gate, close.code, &close.reason);
        // Any request already sent fails with "Connection lost"; waiting ones get the mapped error.
        let (sent_reqs, unsent_reqs, sockets) = {
            let mut state = lock(&core.shared);
            let mut sent = Vec::new();
            let mut unsent = Vec::new();
            for (_, req) in state.requests.drain() {
                if req.sent {
                    sent.push(req);
                } else {
                    unsent.push(req);
                }
            }
            let socks: Vec<_> = state.sockets.drain().map(|(_, s)| s.callback).collect();
            (sent, unsent, socks)
        };
        for req in sent_reqs {
            let _ = req.reply.send(Err("Connection lost".to_owned()));
        }
        for req in unsent_reqs {
            let _ = req.reply.send(Err(msg.clone()));
        }
        for cb in sockets {
            cb(VirtualSocketEvent::Closed {
                code: 1006,
                reason: String::new(),
            });
        }
    }
}

fn queue_unsent(link: &mut Link, core: &ChannelCore) {
    let messages: Vec<Inner> = {
        let mut state = lock(&core.shared);
        let mut out = Vec::new();
        for (&id, req) in state.requests.iter_mut() {
            if !req.sent {
                req.sent = true;
                out.push(build_http_request(id, req));
            }
        }
        for (&id, sock) in state.sockets.iter_mut() {
            if !sock.opened_sent && !sock.closed {
                sock.opened_sent = true;
                out.push(Inner::WsOpen {
                    id,
                    path: sock.path.clone(),
                    protocols: sock.protocols.clone(),
                });
            }
        }
        out
    };
    for msg in messages {
        link.queue_json(&msg.to_bytes());
    }
}

fn run_session(
    mut link: Link,
    hello_deadline: Instant,
    core: &ChannelCore,
    inbox: &Receiver<Cmd>,
    poller: &Poller,
    ws_state: &mut WorkerState,
) -> CloseInfo {
    let Ok(stream) = link.clone_raw_stream() else {
        return CloseInfo::new(1006, "");
    };
    // SAFETY: `stream` is removed from `poller` before returning.
    if unsafe { poller.add(&stream, Ready::readable(STREAM_KEY)) }.is_err() {
        return CloseInfo::new(1006, "");
    }
    let close = serve_session(
        &mut link,
        &stream,
        hello_deadline,
        core,
        inbox,
        poller,
        ws_state,
    );
    let _ = poller.delete(&stream);
    close
}

fn handle_inner(
    msg: Inner,
    core: &ChannelCore,
    ready: &mut bool,
    ws_state: &mut WorkerState,
) -> Option<CloseInfo> {
    if !*ready {
        if let Inner::Hello { v, .. } = msg {
            if v != 1 {
                return Some(CloseInfo::new(4400, "unsupported_version"));
            }
            *ready = true;
            ws_state.failures = 0;
            ws_state.next_attempt_at = None;
        }
        return None;
    }

    match msg {
        Inner::HttpResponse {
            id,
            status,
            headers,
            body,
            body_b64,
        } => {
            let reply = lock(&core.shared).requests.remove(&id).map(|r| r.reply);
            if let Some(reply) = reply {
                let bytes = match (body, body_b64) {
                    (Some(text), _) => text.into_bytes(),
                    (None, Some(b64)) => b64std_decode(&b64).unwrap_or_default(),
                    (None, None) => Vec::new(),
                };
                let _ = reply.send(Ok(RelayResponse {
                    status,
                    headers,
                    body: bytes,
                }));
            }
        }
        Inner::WsOpened { id, .. } => {
            let cb = lock(&core.shared)
                .sockets
                .get(&id)
                .map(|s| Arc::clone(&s.callback));
            if let Some(cb) = cb {
                cb(VirtualSocketEvent::Opened);
            }
        }
        Inner::WsMessage { id, text, .. } => {
            let cb = lock(&core.shared)
                .sockets
                .get(&id)
                .map(|s| Arc::clone(&s.callback));
            if let (Some(cb), Some(text)) = (cb, text) {
                cb(VirtualSocketEvent::Message(text));
            }
        }
        Inner::WsClose {
            id, code, reason, ..
        } => {
            let cb = lock(&core.shared).sockets.remove(&id).map(|s| s.callback);
            if let Some(cb) = cb {
                cb(VirtualSocketEvent::Closed { code, reason });
            }
        }
        Inner::Error {
            id: Some(id),
            code,
            message,
        } => {
            let (req_reply, sock_cb) = {
                let mut state = lock(&core.shared);
                let req = state.requests.remove(&id).map(|r| r.reply);
                let sock = state.sockets.remove(&id).map(|s| s.callback);
                (req, sock)
            };
            if let Some(reply) = req_reply {
                let detail = if message.is_empty() { &code } else { &message };
                let _ = reply.send(Err(format!("Relay: {detail}")));
            }
            if let Some(cb) = sock_cb {
                cb(VirtualSocketEvent::Closed {
                    code: 1013,
                    reason: code,
                });
            }
        }
        _ => {}
    }
    None
}

fn serve_session(
    link: &mut Link,
    stream: &std::net::TcpStream,
    hello_deadline: Instant,
    core: &ChannelCore,
    inbox: &Receiver<Cmd>,
    poller: &Poller,
    ws_state: &mut WorkerState,
) -> CloseInfo {
    let mut ready = false;
    let mut last_inbound = Instant::now();
    let mut last_ping = Instant::now();
    let mut events = Events::new();

    loop {
        if core.closed.load(Ordering::Acquire) {
            link.close(1000, "client_closed");
            return CloseInfo::new(1000, "client_closed");
        }

        // Drain incoming frames first so reading is never starved by large writes.
        let mut received_msgs = Vec::new();
        let read_res = link.drain_reads(
            &mut || {
                last_inbound = Instant::now();
            },
            &mut |bytes| {
                received_msgs.push(bytes);
            },
        );
        for bytes in received_msgs {
            if let Ok(inner) = serde_json::from_slice::<Inner>(&bytes)
                && let Some(close) = handle_inner(inner, core, &mut ready, ws_state)
            {
                link.close(close.code, &close.reason);
                return close;
            }
        }
        if let Err(close) = read_res {
            return close;
        }

        let now = Instant::now();
        if !ready && now >= hello_deadline {
            link.close(4400, "handshake_timeout");
            return CloseInfo::new(4400, "handshake_timeout");
        }
        if ready && now.duration_since(last_inbound) > IDLE_TIMEOUT {
            link.close(4000, "idle");
            return CloseInfo::new(4000, "idle");
        }

        let Some(cmds) = drain_cmds(inbox) else {
            link.close(1000, "client_closed");
            return CloseInfo::new(1000, "client_closed");
        };
        for cmd in cmds {
            match cmd {
                Cmd::Wake => {}
                Cmd::Cancel { id } => {
                    if ready {
                        link.queue_json(&Inner::Cancel { id }.to_bytes());
                    }
                }
                Cmd::WsSend { id, text } => {
                    if ready {
                        let msg = Inner::WsMessage {
                            id,
                            text: Some(text),
                            binary_b64: None,
                        };
                        link.queue_json(&msg.to_bytes());
                    }
                }
                Cmd::WsClose { id, code, reason } => {
                    let existed = lock(&core.shared).sockets.remove(&id).is_some();
                    if existed && ready {
                        let msg = Inner::WsClose {
                            id,
                            code,
                            reason,
                            http_status: None,
                        };
                        link.queue_json(&msg.to_bytes());
                    }
                }
            }
        }

        if ready {
            queue_unsent(link, core);
            if now.duration_since(last_ping) >= PING_INTERVAL {
                last_ping = now;
                let nonce = (now_ms().unsigned_abs() % 1_000_000_000_000).to_string();
                link.queue_json(&Inner::Ping { nonce }.to_bytes());
            }
        }

        let flushed = match link.flush_writes() {
            Ok(flushed) => flushed,
            Err(close) => return close,
        };

        let timeout = if !ready {
            hello_deadline.saturating_duration_since(Instant::now())
        } else {
            let next_ping = PING_INTERVAL.saturating_sub(last_ping.elapsed());
            let next_idle = IDLE_TIMEOUT.saturating_sub(last_inbound.elapsed());
            next_ping.min(next_idle)
        };
        let interest = if flushed && !link.has_pending_write() {
            Ready::readable(STREAM_KEY)
        } else {
            Ready::all(STREAM_KEY)
        };
        if poller.modify(stream, interest).is_err() {
            return CloseInfo::new(1006, "");
        }
        events.clear();
        let _ = poller.wait(&mut events, Some(timeout));
    }
}
