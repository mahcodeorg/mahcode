//! The live connection to `/api/ws`, on its own thread. It reconnects with backoff, watches the
//! same chat again after every reconnect, and hands incoming messages over in small batches so a
//! fast stream does not redraw the window once per token.

use std::io::ErrorKind;
use std::net::{TcpStream, ToSocketAddrs};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, TryRecvError, channel};
use std::time::{Duration, Instant};

use polling::{Event as Ready, Events, Poller};
use tungstenite::client::IntoClientRequest;
use tungstenite::stream::MaybeTlsStream;
use tungstenite::{Connector, Message, WebSocket};

use super::auth::{AuthGate, AuthState};
use super::relay::{RelayChannel, VirtualSocketEvent};
use super::servers::{self, Token};
use super::wire::{self, Command, ServerMessage};

/// How long incoming messages are collected before they are handed over.
const BATCH: Duration = Duration::from_millis(24);
/// How often an idle connection is pinged.
const PING: Duration = Duration::from_secs(25);
/// A connection that delivers nothing for this long, not even a pong, is dead.
const STALE: Duration = Duration::from_secs(60);
const BACKOFF_MS: [u64; 6] = [500, 1_000, 2_000, 4_000, 8_000, 15_000];
const KEY: usize = 1;

/// What the thread reports.
#[derive(Clone, Debug, PartialEq)]
pub enum Incoming {
    Up,
    Down,
    /// The server refused the WebSocket handshake with an auth or rate-limit status (401 or 429).
    Refused {
        status: u16,
    },
    Messages(Vec<ServerMessage>),
}

/// Parsed WebSocket endpoint derived from an `http://` or `https://` base URL.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WsTarget {
    pub url: String,
    pub connect_addr: String,
    pub use_tls: bool,
}

/// Converts a daemon base URL (`http://...` or `https://...`, optionally with a path prefix) into
/// a WebSocket target ending in `/api/ws`.
pub fn ws_url(base: &str) -> Result<WsTarget, String> {
    let trimmed = base.trim().trim_end_matches('/');
    let uri: ureq::http::Uri = trimmed
        .parse()
        .map_err(|_| "invalid server URL".to_owned())?;
    let scheme = uri
        .scheme_str()
        .ok_or_else(|| "missing URL scheme".to_owned())?;
    let (ws_scheme, default_port, use_tls) = match scheme.to_ascii_lowercase().as_str() {
        "http" => ("ws", 80u16, false),
        "https" => ("wss", 443u16, true),
        other => return Err(format!("unsupported URL scheme: {other}")),
    };
    let host = uri
        .host()
        .filter(|h| !h.is_empty())
        .ok_or_else(|| "missing host in server URL".to_owned())?;
    let port = uri.port_u16().unwrap_or(default_port);
    let authority = uri
        .authority()
        .map(|a| a.as_str())
        .ok_or_else(|| "missing authority in server URL".to_owned())?;
    let path = uri.path().trim_end_matches('/');
    let url = format!("{ws_scheme}://{authority}{path}/api/ws");
    let connect_addr = format!("{host}:{port}");
    Ok(WsTarget {
        url,
        connect_addr,
        use_tls,
    })
}

/// The handle the app keeps. Dropping it ends the thread.
pub struct Socket {
    commands: Sender<Command>,
    poller: Arc<Poller>,
    stopped: Option<Arc<AtomicBool>>,
}

impl Socket {
    /// Connects to the daemon at `base` (`http://host:port` or `https://host/path`).
    pub fn start(
        base: &str,
        deliver: impl Fn(Incoming) + Send + 'static,
    ) -> std::io::Result<Socket> {
        Self::start_with_token(base, None, deliver)
    }

    /// Connects to the daemon at `base`, attaching `token` on the handshake when transport policy
    /// allows it.
    pub fn start_with_token(
        base: &str,
        token: Option<Token>,
        deliver: impl Fn(Incoming) + Send + 'static,
    ) -> std::io::Result<Socket> {
        Self::start_with_connector_and_gate(base, token, None, Arc::new(AuthGate::new()), deliver)
    }

    /// Connects to the daemon at `base`, sharing `gate` with the HTTP client.
    pub fn start_with_gate(
        base: &str,
        token: Option<Token>,
        gate: Arc<AuthGate>,
        deliver: impl Fn(Incoming) + Send + 'static,
    ) -> std::io::Result<Socket> {
        Self::start_with_connector_and_gate(base, token, None, gate, deliver)
    }

    /// Connects using an optional caller-supplied TLS `Connector` (used by tests to trust a local
    /// self-signed root certificate without ever disabling verification).
    #[doc(hidden)]
    pub fn start_with_connector(
        base: &str,
        token: Option<Token>,
        connector: Option<Connector>,
        deliver: impl Fn(Incoming) + Send + 'static,
    ) -> std::io::Result<Socket> {
        Self::start_with_connector_and_gate(
            base,
            token,
            connector,
            Arc::new(AuthGate::new()),
            deliver,
        )
    }

    /// Connects using an optional TLS `Connector` and shared [`AuthGate`].
    #[doc(hidden)]
    pub fn start_with_connector_and_gate(
        base: &str,
        token: Option<Token>,
        connector: Option<Connector>,
        gate: Arc<AuthGate>,
        deliver: impl Fn(Incoming) + Send + 'static,
    ) -> std::io::Result<Socket> {
        let target = ws_url(base)
            .map_err(|msg| std::io::Error::new(std::io::ErrorKind::InvalidInput, msg))?;
        let (commands, inbox) = channel();
        let poller = Arc::new(Poller::new()?);
        let waker = poller.clone();
        std::thread::Builder::new()
            .name("mahcode-ws".into())
            .spawn(move || {
                run(
                    &target,
                    token.as_ref(),
                    connector,
                    &gate,
                    &inbox,
                    &waker,
                    &deliver,
                )
            })?;
        Ok(Socket {
            commands,
            poller,
            stopped: None,
        })
    }

    /// Connects to `/api/ws` as a virtual WebSocket over a [`RelayChannel`].
    /// Uses the same handle type, `Incoming` events, 24 ms batching, remembered `Watch`, backoff,
    /// and 401/429 refusal semantics as direct connections. The channel handles keepalive pings.
    pub fn start_through_relay(
        channel: Arc<RelayChannel>,
        gate: Arc<AuthGate>,
        deliver: impl Fn(Incoming) + Send + Sync + 'static,
    ) -> std::io::Result<Socket> {
        let (commands, inbox) = mpsc_pair();
        let poller = Arc::new(Poller::new()?);
        let waker = poller.clone();
        let stopped = Arc::new(AtomicBool::new(false));
        let stop_flag = Arc::clone(&stopped);
        std::thread::Builder::new()
            .name("mahcode-ws-relay".into())
            .spawn(move || run_relay(channel, &gate, &inbox, &waker, &stop_flag, &deliver))?;
        Ok(Socket {
            commands,
            poller,
            stopped: Some(stopped),
        })
    }

    /// Queues a command. While the connection is down it is dropped: the app keeps what has to
    /// survive and offers it again.
    pub fn send(&self, command: Command) {
        let _ = self.commands.send(command);
        let _ = self.poller.notify();
    }
}

impl Drop for Socket {
    fn drop(&mut self) {
        if let Some(stopped) = &self.stopped {
            stopped.store(true, Ordering::Release);
        }
        // Closes the channel first, so the woken thread sees it is over.
        let (closed, _) = channel();
        self.commands = closed;
        let _ = self.poller.notify();
    }
}

enum ConnectResult {
    Connected(Box<WebSocket<MaybeTlsStream<TcpStream>>>),
    Refused {
        status: u16,
        retry_after: Option<String>,
    },
    Failed,
}

fn raw_stream(socket: &WebSocket<MaybeTlsStream<TcpStream>>) -> &TcpStream {
    match socket.get_ref() {
        MaybeTlsStream::Plain(s) => s,
        MaybeTlsStream::Rustls(s) => s.get_ref(),
        _ => unreachable!("only Plain and Rustls streams are enabled"),
    }
}

fn clone_connector(connector: &Connector) -> Connector {
    match connector {
        Connector::Plain => Connector::Plain,
        Connector::Rustls(cfg) => Connector::Rustls(Arc::clone(cfg)),
        _ => unreachable!("only Plain and Rustls connectors are enabled"),
    }
}

fn connect(
    target: &WsTarget,
    token: Option<&Token>,
    connector: Option<&Connector>,
) -> ConnectResult {
    let resolved = target.connect_addr.to_socket_addrs();
    let Some(stream) = resolved.ok().and_then(|mut it| {
        it.find_map(|a| TcpStream::connect_timeout(&a, Duration::from_secs(4)).ok())
    }) else {
        return ConnectResult::Failed;
    };
    if stream.set_nodelay(true).is_err()
        || stream
            .set_read_timeout(Some(Duration::from_secs(8)))
            .is_err()
        || stream
            .set_write_timeout(Some(Duration::from_secs(8)))
            .is_err()
    {
        return ConnectResult::Failed;
    }
    let Ok(mut request) = target.url.as_str().into_client_request() else {
        return ConnectResult::Failed;
    };
    if let Some(tok) = token {
        let trimmed = tok.expose().trim();
        if !trimmed.is_empty()
            && servers::can_send_token(&target.url)
            && let Ok(val) = tungstenite::http::HeaderValue::from_str(&format!("Bearer {trimmed}"))
        {
            request
                .headers_mut()
                .insert(tungstenite::http::header::AUTHORIZATION, val);
        }
    }
    if target.use_tls {
        let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
    }
    match tungstenite::client_tls_with_config(request, stream, None, connector.map(clone_connector))
    {
        Ok((socket, _)) => {
            if raw_stream(&socket).set_nonblocking(true).is_err() {
                return ConnectResult::Failed;
            }
            ConnectResult::Connected(Box::new(socket))
        }
        Err(tungstenite::HandshakeError::Failure(tungstenite::Error::Http(resp))) => {
            let status = resp.status().as_u16();
            if status == 401 || status == 429 {
                let retry_after = resp
                    .headers()
                    .get(tungstenite::http::header::RETRY_AFTER)
                    .and_then(|v| v.to_str().ok())
                    .map(str::to_owned);
                ConnectResult::Refused {
                    status,
                    retry_after,
                }
            } else {
                ConnectResult::Failed
            }
        }
        Err(_) => ConnectResult::Failed,
    }
}

/// Commands waiting in the channel; `None` once the handle is gone.
fn drain(inbox: &Receiver<Command>) -> Option<Vec<Command>> {
    let mut out = Vec::new();
    loop {
        match inbox.try_recv() {
            Ok(command) => out.push(command),
            Err(TryRecvError::Empty) => return Some(out),
            Err(TryRecvError::Disconnected) => return None,
        }
    }
}

fn mpsc_pair<T>() -> (Sender<T>, Receiver<T>) {
    channel()
}

fn backoff_wait(failures: &mut usize) -> Duration {
    let w = Duration::from_millis(BACKOFF_MS[(*failures).min(BACKOFF_MS.len() - 1)]);
    *failures += 1;
    w
}

/// Sleeps until `until`, waking on `poller`, keeping only the latest `Watch` command.
/// Returns `None` once the `Socket` handle is dropped.
fn sleep_collecting_watch(
    until: Instant,
    watch: &mut Option<Command>,
    inbox: &Receiver<Command>,
    poller: &Poller,
) -> Option<()> {
    let mut events = Events::new();
    while let Some(left) = until.checked_duration_since(Instant::now()) {
        events.clear();
        let _ = poller.wait(&mut events, Some(left));
        let commands = drain(inbox)?;
        for command in commands {
            if matches!(command, Command::Watch { .. }) {
                *watch = Some(command);
            }
        }
    }
    Some(())
}

/// Blocks without retrying until the `Socket` handle is dropped.
fn wait_until_dropped(inbox: &Receiver<Command>, poller: &Poller) {
    let mut events = Events::new();
    loop {
        events.clear();
        let _ = poller.wait(&mut events, None);
        if drain(inbox).is_none() {
            return;
        }
    }
}

#[derive(Default)]
struct Batcher {
    batch: Vec<ServerMessage>,
    due: Option<Instant>,
}

impl Batcher {
    fn push_text(&mut self, text: &str) {
        match wire::parse(text) {
            Some(ServerMessage::Pong | ServerMessage::Other) | None => {}
            Some(message) => self.batch.push(message),
        }
    }

    fn flush_if_due(&mut self, force: bool, deliver: &dyn Fn(Incoming)) {
        if self.batch.is_empty() {
            return;
        }
        let due = *self.due.get_or_insert_with(|| Instant::now() + BATCH);
        if force || Instant::now() >= due {
            deliver(Incoming::Messages(std::mem::take(&mut self.batch)));
            self.due = None;
        }
    }

    fn timeout(&self, default: Duration) -> Duration {
        match self.due {
            Some(due) => due.saturating_duration_since(Instant::now()),
            None => default,
        }
    }
}

fn run_relay(
    channel: Arc<RelayChannel>,
    gate: &AuthGate,
    inbox: &Receiver<Command>,
    poller: &Arc<Poller>,
    stopped: &AtomicBool,
    deliver: &dyn Fn(Incoming),
) {
    let emit = |msg: Incoming| {
        if !stopped.load(Ordering::Acquire) {
            deliver(msg);
        }
    };
    let mut watch: Option<Command> = None;
    let mut failures = 0usize;
    let mut last_refused: Option<u16> = None;

    loop {
        if stopped.load(Ordering::Acquire) {
            return;
        }
        let Some(pending) = drain(inbox) else {
            return;
        };
        for cmd in pending {
            if matches!(cmd, Command::Watch { .. }) {
                watch = Some(cmd);
            }
        }
        match gate.state() {
            AuthState::TokenRejected => {
                if last_refused != Some(401) {
                    emit(Incoming::Refused { status: 401 });
                }
                wait_until_dropped(inbox, poller);
                return;
            }
            AuthState::Throttled { .. } => {
                if last_refused != Some(429) {
                    last_refused = Some(429);
                    emit(Incoming::Refused { status: 429 });
                }
                let wait = gate.retry_wait().unwrap_or(Duration::from_millis(50));
                if sleep_collecting_watch(Instant::now() + wait, &mut watch, inbox, poller)
                    .is_none()
                {
                    return;
                }
                continue;
            }
            AuthState::Ok => {}
        }

        let (ev_tx, ev_rx) = mpsc_pair::<VirtualSocketEvent>();
        let ev_waker = Arc::clone(poller);
        let vs = channel.open_socket("/api/ws", Vec::new(), move |ev| {
            let _ = ev_tx.send(ev);
            let _ = ev_waker.notify();
        });

        let mut opened = false;
        let mut batcher = Batcher::default();
        let mut events = Events::new();
        let mut close_code: Option<u16> = None;

        'session: loop {
            if stopped.load(Ordering::Acquire) {
                drop(vs);
                return;
            }
            let mut broke = false;
            loop {
                match ev_rx.try_recv() {
                    Ok(VirtualSocketEvent::Opened) => {
                        opened = true;
                        failures = 0;
                        last_refused = None;
                        emit(Incoming::Up);
                        if let Some(cmd) = watch.as_ref()
                            && let Ok(text) = serde_json::to_string(cmd)
                        {
                            let _ = vs.send_text(text);
                        }
                    }
                    Ok(VirtualSocketEvent::Message(text)) => {
                        batcher.push_text(&text);
                    }
                    Ok(VirtualSocketEvent::Closed { code, .. }) => {
                        close_code = Some(code);
                        broke = true;
                        break;
                    }
                    Err(TryRecvError::Empty) => break,
                    Err(TryRecvError::Disconnected) => {
                        broke = true;
                        break;
                    }
                }
            }
            if stopped.load(Ordering::Acquire) {
                drop(vs);
                return;
            }
            batcher.flush_if_due(broke, &emit);
            if broke {
                break 'session;
            }

            match drain(inbox) {
                None => {
                    drop(vs);
                    return;
                }
                Some(cmds) => {
                    for cmd in cmds {
                        if matches!(cmd, Command::Watch { .. }) {
                            watch = Some(cmd.clone());
                        }
                        if opened && let Ok(text) = serde_json::to_string(&cmd) {
                            let _ = vs.send_text(text);
                        }
                    }
                }
            }

            // Every event source notifies `poller`; wait indefinitely (capped at 60 s).
            let timeout = batcher.timeout(Duration::from_secs(60));
            events.clear();
            let _ = poller.wait(&mut events, Some(timeout));
        }

        drop(vs);
        if stopped.load(Ordering::Acquire) {
            return;
        }
        let Some(pending) = drain(inbox) else {
            return;
        };
        for cmd in pending {
            if matches!(cmd, Command::Watch { .. }) {
                watch = Some(cmd);
            }
        }

        if matches!(close_code, Some(4401 | 4403)) || gate.state() == AuthState::TokenRejected {
            gate.reject();
            if last_refused != Some(401) {
                emit(Incoming::Refused { status: 401 });
            }
            wait_until_dropped(inbox, poller);
            return;
        }
        if matches!(gate.state(), AuthState::Throttled { .. }) {
            if last_refused != Some(429) {
                last_refused = Some(429);
                emit(Incoming::Refused { status: 429 });
            }
            let wait = gate.retry_wait().unwrap_or(Duration::from_millis(50));
            if sleep_collecting_watch(Instant::now() + wait, &mut watch, inbox, poller).is_none() {
                return;
            }
            continue;
        }

        if opened || (failures == 0 && last_refused.is_none()) {
            emit(Incoming::Down);
        }
        let wait = backoff_wait(&mut failures);
        if sleep_collecting_watch(Instant::now() + wait, &mut watch, inbox, poller).is_none() {
            return;
        }
    }
}

fn run(
    target: &WsTarget,
    token: Option<&Token>,
    connector: Option<Connector>,
    gate: &AuthGate,
    inbox: &Receiver<Command>,
    poller: &Poller,
    deliver: &dyn Fn(Incoming),
) {
    let mut watch: Option<Command> = None;
    let mut failures = 0usize;
    let mut last_refused: Option<u16> = None;
    loop {
        let permit = match gate.enter() {
            Ok(permit) => permit,
            Err(_) => {
                match gate.state() {
                    AuthState::TokenRejected => {
                        if last_refused != Some(401) {
                            deliver(Incoming::Refused { status: 401 });
                        }
                        // Never retry a rejected token automatically; wait until dropped.
                        loop {
                            let _ = poller.wait(&mut Events::new(), None);
                            if drain(inbox).is_none() {
                                return;
                            }
                        }
                    }
                    AuthState::Throttled { .. } => {
                        if last_refused != Some(429) {
                            last_refused = Some(429);
                            deliver(Incoming::Refused { status: 429 });
                        }
                        let wait = gate.retry_wait().unwrap_or(Duration::from_millis(50));
                        if sleep_collecting_watch(Instant::now() + wait, &mut watch, inbox, poller)
                            .is_none()
                        {
                            return;
                        }
                        continue;
                    }
                    // The gate was closed, or a lockout ended just now.
                    AuthState::Ok => {
                        if sleep_collecting_watch(
                            Instant::now() + Duration::from_millis(20),
                            &mut watch,
                            inbox,
                            poller,
                        )
                        .is_none()
                        {
                            return;
                        }
                        continue;
                    }
                }
            }
        };
        let wait = match connect(target, token, connector.as_ref()) {
            ConnectResult::Connected(socket) => {
                permit.report_status(101, None);
                failures = 0;
                last_refused = None;
                deliver(Incoming::Up);
                if session(*socket, inbox, poller, deliver, &mut watch).is_none() {
                    return;
                }
                deliver(Incoming::Down);
                backoff_wait(&mut failures)
            }
            ConnectResult::Refused {
                status,
                retry_after,
            } => {
                permit.report_status(status, retry_after.as_deref());
                failures = 0;
                if last_refused != Some(status) {
                    last_refused = Some(status);
                    deliver(Incoming::Refused { status });
                }
                if status == 401 {
                    // Never retry a rejected token automatically; wait until dropped.
                    wait_until_dropped(inbox, poller);
                    return;
                }
                gate.retry_wait().unwrap_or(Duration::from_millis(50))
            }
            ConnectResult::Failed => {
                permit.report_connection_error();
                if failures == 0 && last_refused.is_none() {
                    deliver(Incoming::Down);
                }
                backoff_wait(&mut failures)
            }
        };
        if sleep_collecting_watch(Instant::now() + wait, &mut watch, inbox, poller).is_none() {
            return;
        }
    }
}

fn write(socket: &mut WebSocket<MaybeTlsStream<TcpStream>>, command: &Command) -> Result<(), ()> {
    let text = serde_json::to_string(command).map_err(|_| ())?;
    match socket.send(Message::text(text)) {
        Ok(()) => Ok(()),
        // Queued inside the socket; the next flush sends the rest.
        Err(tungstenite::Error::Io(e)) if e.kind() == ErrorKind::WouldBlock => Ok(()),
        Err(_) => Err(()),
    }
}

/// Serves one connection. `Some` when it broke, `None` when the app is done.
fn session(
    mut socket: WebSocket<MaybeTlsStream<TcpStream>>,
    inbox: &Receiver<Command>,
    poller: &Poller,
    deliver: &dyn Fn(Incoming),
    watch: &mut Option<Command>,
) -> Option<()> {
    let stream = raw_stream(&socket).try_clone().ok();
    let Some(stream) = stream else {
        return Some(());
    };
    // SAFETY: the stream is deleted from the poller below, before it is closed.
    if unsafe { poller.add(&stream, Ready::readable(KEY)) }.is_err() {
        return Some(());
    }
    let done = serve(&mut socket, &stream, inbox, poller, deliver, watch);
    let _ = poller.delete(&stream);
    done
}

fn serve(
    socket: &mut WebSocket<MaybeTlsStream<TcpStream>>,
    stream: &TcpStream,
    inbox: &Receiver<Command>,
    poller: &Poller,
    deliver: &dyn Fn(Incoming),
    watch: &mut Option<Command>,
) -> Option<()> {
    if let Some(command) = watch.as_ref()
        && write(socket, command).is_err()
    {
        return Some(());
    }
    let mut events = Events::new();
    let mut batcher = Batcher::default();
    let mut heard = Instant::now();
    let mut pinged = Instant::now();
    loop {
        // Drain everything already received, including bytes buffered by the handshake or TLS.
        let broken = loop {
            match socket.read() {
                Ok(Message::Text(text)) => {
                    heard = Instant::now();
                    batcher.push_text(&text);
                }
                Ok(Message::Close(_)) => break true,
                Ok(_) => heard = Instant::now(),
                Err(tungstenite::Error::Io(e)) if e.kind() == ErrorKind::WouldBlock => break false,
                Err(_) => break true,
            }
        };
        batcher.flush_if_due(broken, deliver);
        if broken || heard.elapsed() > STALE {
            return Some(());
        }
        if pinged.elapsed() >= PING {
            pinged = Instant::now();
            if write(socket, &Command::Ping).is_err() {
                return Some(());
            }
        }
        let flushed = match socket.flush() {
            Ok(()) => true,
            Err(tungstenite::Error::Io(e)) if e.kind() == ErrorKind::WouldBlock => false,
            Err(_) => return Some(()),
        };
        let timeout = batcher.timeout(PING.saturating_sub(pinged.elapsed()));
        let interest = if flushed {
            Ready::readable(KEY)
        } else {
            Ready::all(KEY)
        };
        if poller.modify(stream, interest).is_err() {
            return Some(());
        }
        events.clear();
        let _ = poller.wait(&mut events, Some(timeout));
        for command in drain(inbox)? {
            if matches!(command, Command::Watch { .. }) {
                *watch = Some(command.clone());
            }
            if write(socket, &command).is_err() {
                return Some(());
            }
        }
    }
}
