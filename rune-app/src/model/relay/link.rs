//! One non-blocking relay WebSocket carrying a Noise IK initiator session.
//!
//! Outgoing chunks are queued as plaintext and encrypted only right before writing, so the
//! Noise nonce order always matches the wire order even across partial non-blocking writes.

use std::collections::VecDeque;
use std::io::ErrorKind;
use std::net::{TcpStream, ToSocketAddrs};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use polling::{Event as Ready, Events, Poller};
use tungstenite::client::IntoClientRequest;
use tungstenite::protocol::CloseFrame;
use tungstenite::stream::MaybeTlsStream;
use tungstenite::{Connector, Message, WebSocket};

use super::proto::inner::{Reassembler, chunks};
use super::proto::noise::{Handshake, Transport};

const CONNECT_TIMEOUT: Duration = Duration::from_secs(4);
const HANDSHAKE_IO_TIMEOUT: Duration = Duration::from_secs(8);
const HANDSHAKE_KEY: usize = 2;

/// Parsed relay WebSocket endpoint derived from an `http://` or `https://` relay URL.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RelayTarget {
    pub url: String,
    pub connect_addr: String,
    pub use_tls: bool,
}

/// Converts a relay base URL (`https://...` or `http://...`) plus `path` into a WS/WSS target.
pub fn relay_socket_url(relay_url: &str, path: &str) -> Result<RelayTarget, String> {
    let mut url = url::Url::parse(relay_url.trim()).map_err(|_| "invalid relay URL".to_owned())?;
    let (ws_scheme, default_port, use_tls) = match url.scheme() {
        "https" => ("wss", 443u16, true),
        "http" => ("ws", 80u16, false),
        other => return Err(format!("unsupported relay scheme: {other}")),
    };
    let host = url
        .host_str()
        .filter(|h| !h.is_empty())
        .ok_or_else(|| "missing host in relay URL".to_owned())?
        .to_owned();
    let port = url.port().unwrap_or(default_port);
    let _ = url.set_scheme(ws_scheme);
    let trimmed_path = url.path().trim_end_matches('/').to_owned();
    url.set_path(&format!("{trimmed_path}{path}"));
    url.set_query(None);
    url.set_fragment(None);
    Ok(RelayTarget {
        url: url.to_string(),
        connect_addr: format!("{host}:{port}"),
        use_tls,
    })
}

/// Close code and reason observed on a relay WebSocket.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CloseInfo {
    pub code: u16,
    pub reason: String,
}

impl CloseInfo {
    pub fn new(code: u16, reason: impl Into<String>) -> Self {
        Self {
            code,
            reason: reason.into(),
        }
    }

    pub fn from_frame(frame: Option<CloseFrame>) -> Self {
        match frame {
            Some(f) => Self::new(f.code.into(), f.reason.as_str()),
            None => Self::new(1000, ""),
        }
    }
}

pub struct LinkOpenParams<'a> {
    pub target: &'a RelayTarget,
    pub protocols: &'a [String],
    pub prologue: &'a [u8],
    pub static_key: &'a [u8; 32],
    pub remote_static: &'a [u8; 32],
    pub connector: Option<&'a Connector>,
    pub deadline: Instant,
    pub cancel: &'a AtomicBool,
}

/// Established non-blocking Noise IK WebSocket link.
pub struct Link {
    socket: WebSocket<MaybeTlsStream<TcpStream>>,
    transport: Transport,
    reassembler: Reassembler,
    /// Plaintext chunks (`flags || chunk`), encrypted just before writing.
    tx_queue: VecDeque<Vec<u8>>,
    /// False when tungstenite still holds unwritten bytes of an already-encrypted frame.
    flushed: bool,
    handshake_hash: [u8; 32],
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

fn wait_stream(
    poller: &Poller,
    stream: &TcpStream,
    interest: Ready,
    deadline: Instant,
    cancel: &AtomicBool,
) -> Result<(), CloseInfo> {
    let mut events = Events::new();
    loop {
        if cancel.load(Ordering::Acquire) {
            return Err(CloseInfo::new(1000, "cancelled"));
        }
        let Some(left) = deadline.checked_duration_since(Instant::now()) else {
            return Err(CloseInfo::new(4400, "handshake_timeout"));
        };
        let timeout = left.min(Duration::from_millis(200));
        poller
            .modify(stream, interest)
            .map_err(|_| CloseInfo::new(1006, ""))?;
        events.clear();
        let _ = poller.wait(&mut events, Some(timeout));
        if cancel.load(Ordering::Acquire) {
            return Err(CloseInfo::new(1000, "cancelled"));
        }
        if !events.is_empty() {
            return Ok(());
        }
    }
}

fn finish_handshake(
    socket: &mut WebSocket<MaybeTlsStream<TcpStream>>,
    params: &LinkOpenParams<'_>,
) -> Result<(Transport, [u8; 32]), CloseInfo> {
    let mut handshake =
        Handshake::initiator(params.static_key, params.remote_static, params.prologue)
            .map_err(|_| CloseInfo::new(4400, "handshake_failed"))?;
    let msg1 = handshake
        .write()
        .map_err(|_| CloseInfo::new(4400, "handshake_failed"))?;

    let stream = raw_stream(socket)
        .try_clone()
        .map_err(|_| CloseInfo::new(1006, ""))?;
    let poller = Poller::new().map_err(|_| CloseInfo::new(1006, ""))?;
    // SAFETY: `stream` is removed from `poller` before this function returns.
    unsafe { poller.add(&stream, Ready::writable(HANDSHAKE_KEY)) }
        .map_err(|_| CloseInfo::new(1006, ""))?;

    let res = (|| {
        match socket.send(Message::Binary(msg1.into())) {
            Ok(()) => {}
            Err(tungstenite::Error::Io(e)) if e.kind() == ErrorKind::WouldBlock => loop {
                wait_stream(
                    &poller,
                    &stream,
                    Ready::writable(HANDSHAKE_KEY),
                    params.deadline,
                    params.cancel,
                )?;
                match socket.flush() {
                    Ok(()) => break,
                    Err(tungstenite::Error::Io(e)) if e.kind() == ErrorKind::WouldBlock => {}
                    Err(_) => return Err(CloseInfo::new(1006, "")),
                }
            },
            Err(_) => return Err(CloseInfo::new(1006, "")),
        }

        loop {
            if params.cancel.load(Ordering::Acquire) {
                return Err(CloseInfo::new(1000, "cancelled"));
            }
            match socket.read() {
                Ok(Message::Binary(bytes)) => {
                    handshake
                        .read(&bytes)
                        .map_err(|_| CloseInfo::new(4400, "handshake_failed"))?;
                    return handshake
                        .finish()
                        .map_err(|_| CloseInfo::new(4400, "handshake_failed"));
                }
                Ok(Message::Text(_)) => return Err(CloseInfo::new(4400, "text_frame")),
                Ok(Message::Close(frame)) => return Err(CloseInfo::from_frame(frame)),
                Ok(_) => {}
                Err(tungstenite::Error::Io(e)) if e.kind() == ErrorKind::WouldBlock => {
                    wait_stream(
                        &poller,
                        &stream,
                        Ready::readable(HANDSHAKE_KEY),
                        params.deadline,
                        params.cancel,
                    )?;
                }
                Err(_) => return Err(CloseInfo::new(1006, "")),
            }
        }
    })();

    let _ = poller.delete(&stream);
    res
}

impl Link {
    /// Opens the WebSocket, runs the Noise IK handshake, and switches to non-blocking mode.
    pub fn open(params: LinkOpenParams<'_>) -> Result<Self, CloseInfo> {
        if params.cancel.load(Ordering::Acquire) {
            return Err(CloseInfo::new(1000, "cancelled"));
        }
        let now = Instant::now();
        let Some(remaining) = params.deadline.checked_duration_since(now) else {
            return Err(CloseInfo::new(4400, "handshake_timeout"));
        };
        let connect_timeout = remaining.min(CONNECT_TIMEOUT);
        let addrs = params
            .target
            .connect_addr
            .to_socket_addrs()
            .map_err(|_| CloseInfo::new(1006, ""))?;
        let mut tcp = None;
        for addr in addrs {
            if params.cancel.load(Ordering::Acquire) {
                return Err(CloseInfo::new(1000, "cancelled"));
            }
            if let Ok(stream) = TcpStream::connect_timeout(&addr, connect_timeout) {
                tcp = Some(stream);
                break;
            }
        }
        let tcp = tcp.ok_or_else(|| CloseInfo::new(1006, ""))?;
        let io_timeout = params
            .deadline
            .saturating_duration_since(Instant::now())
            .min(HANDSHAKE_IO_TIMEOUT)
            .max(Duration::from_millis(50));
        tcp.set_nodelay(true)
            .map_err(|_| CloseInfo::new(1006, ""))?;
        tcp.set_read_timeout(Some(io_timeout))
            .map_err(|_| CloseInfo::new(1006, ""))?;
        tcp.set_write_timeout(Some(io_timeout))
            .map_err(|_| CloseInfo::new(1006, ""))?;

        let mut request = params
            .target
            .url
            .as_str()
            .into_client_request()
            .map_err(|_| CloseInfo::new(4400, "bad_url"))?;
        if !params.protocols.is_empty() {
            let header_val = params.protocols.join(", ");
            let val = tungstenite::http::HeaderValue::from_str(&header_val)
                .map_err(|_| CloseInfo::new(4400, "bad_protocol"))?;
            request
                .headers_mut()
                .insert(tungstenite::http::header::SEC_WEBSOCKET_PROTOCOL, val);
        }

        if params.target.use_tls {
            let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
        }
        let (mut socket, _) = tungstenite::client_tls_with_config(
            request,
            tcp,
            None,
            params.connector.map(clone_connector),
        )
        .map_err(|_| CloseInfo::new(1006, ""))?;
        raw_stream(&socket)
            .set_nonblocking(true)
            .map_err(|_| CloseInfo::new(1006, ""))?;

        let (transport, handshake_hash) = finish_handshake(&mut socket, &params)?;
        Ok(Self {
            socket,
            transport,
            reassembler: Reassembler::default(),
            tx_queue: VecDeque::new(),
            flushed: true,
            handshake_hash,
        })
    }

    pub fn handshake_hash(&self) -> &[u8; 32] {
        &self.handshake_hash
    }

    pub fn clone_raw_stream(&self) -> std::io::Result<TcpStream> {
        raw_stream(&self.socket).try_clone()
    }

    /// Splits a serialized JSON message into plaintext chunks and queues them for writing.
    pub fn queue_json(&mut self, json_bytes: &[u8]) {
        for chunk in chunks(json_bytes) {
            self.tx_queue.push_back(chunk);
        }
    }

    /// True if there are queued plaintext chunks or buffered ciphertext bytes to flush.
    pub fn has_pending_write(&self) -> bool {
        !self.flushed || !self.tx_queue.is_empty()
    }

    /// Flushes buffered ciphertext and encrypts/writes queued chunks without blocking.
    /// Returns `Ok(true)` when everything is flushed, `Ok(false)` when `WouldBlock`.
    pub fn flush_writes(&mut self) -> Result<bool, CloseInfo> {
        if !self.flushed {
            match self.socket.flush() {
                Ok(()) => self.flushed = true,
                Err(tungstenite::Error::Io(e)) if e.kind() == ErrorKind::WouldBlock => {
                    return Ok(false);
                }
                Err(_) => return Err(CloseInfo::new(1006, "")),
            }
        }
        while let Some(chunk) = self.tx_queue.pop_front() {
            let ciphertext = self
                .transport
                .encrypt(&chunk)
                .map_err(|_| CloseInfo::new(4400, "encrypt_failed"))?;
            match self.socket.write(Message::Binary(ciphertext.into())) {
                Ok(()) => match self.socket.flush() {
                    Ok(()) => self.flushed = true,
                    Err(tungstenite::Error::Io(e)) if e.kind() == ErrorKind::WouldBlock => {
                        self.flushed = false;
                        return Ok(false);
                    }
                    Err(_) => return Err(CloseInfo::new(1006, "")),
                },
                Err(tungstenite::Error::Io(e)) if e.kind() == ErrorKind::WouldBlock => {
                    self.flushed = false;
                    return Ok(false);
                }
                Err(_) => return Err(CloseInfo::new(1006, "")),
            }
        }
        Ok(true)
    }

    /// Drains all currently readable WebSocket frames, decrypting and reassembling them.
    pub fn drain_reads(
        &mut self,
        on_chunk: &mut dyn FnMut(),
        on_message: &mut dyn FnMut(Vec<u8>),
    ) -> Result<(), CloseInfo> {
        loop {
            match self.socket.read() {
                Ok(Message::Binary(bytes)) => {
                    let plaintext = self
                        .transport
                        .decrypt(&bytes)
                        .map_err(|_| CloseInfo::new(4400, "decrypt_failed"))?;
                    on_chunk();
                    match self.reassembler.push(&plaintext) {
                        Ok(Some(msg)) => on_message(msg),
                        Ok(None) => {}
                        Err(err) => return Err(CloseInfo::new(err.close_code(), "bad_chunk")),
                    }
                }
                Ok(Message::Text(_)) => return Err(CloseInfo::new(4400, "text_frame")),
                Ok(Message::Close(frame)) => return Err(CloseInfo::from_frame(frame)),
                Ok(_) => on_chunk(),
                Err(tungstenite::Error::Io(e)) if e.kind() == ErrorKind::WouldBlock => {
                    return Ok(());
                }
                Err(_) => return Err(CloseInfo::new(1006, "")),
            }
        }
    }

    /// Best-effort WebSocket close frame.
    pub fn close(&mut self, code: u16, reason: &str) {
        let frame = CloseFrame {
            code: code.into(),
            reason: reason.to_owned().into(),
        };
        let _ = self.socket.close(Some(frame));
        let _ = self.socket.flush();
    }
}
