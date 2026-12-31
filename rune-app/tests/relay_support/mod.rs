//! In-process fake relay + daemon peer for relay channel and pairing tests.

#![allow(dead_code)]

use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::Duration;

use mahcode_app::model::relay::proto::ids::b64url;
use mahcode_app::model::relay::proto::inner::{Inner, Reassembler, chunks};
use mahcode_app::model::relay::proto::noise::{
    Handshake, Purpose, Transport, generate_private_key, prologue, public_key, sas,
};
use mahcode_app::model::relay::{RelayInfo, RelaySecrets};
use tungstenite::handshake::server::{ErrorResponse, Request, Response};
use tungstenite::protocol::CloseFrame;
use tungstenite::{Message, WebSocket};

pub const TEST_MACHINE_ID: &str = "00112233445566778899aabbccddeeff";
pub const TEST_DEVICE_ID: &str = "abcdef0123456789";
pub const TEST_TOKEN: &str = "tok-test-secret";

pub struct PeerHandle {
    ws: Arc<Mutex<WebSocket<TcpStream>>>,
    transport: Arc<Mutex<Transport>>,
    pub handshake_hash: [u8; 32],
    pub offered_protocols: Vec<String>,
    pub path: String,
    pub remote_static: Option<[u8; 32]>,
}

impl PeerHandle {
    pub fn sas(&self) -> String {
        sas(&self.handshake_hash)
    }

    pub fn send(&self, msg: &Inner) -> Result<(), ()> {
        let bytes = msg.to_bytes();
        let mut ws = self.ws.lock().unwrap();
        let mut tr = self.transport.lock().unwrap();
        for chunk in chunks(&bytes) {
            let ct = tr.encrypt(&chunk).map_err(|_| ())?;
            ws.send(Message::Binary(ct.into())).map_err(|_| ())?;
        }
        ws.flush().map_err(|_| ())
    }

    pub fn send_raw(&self, bytes: Vec<u8>) -> Result<(), ()> {
        let mut ws = self.ws.lock().unwrap();
        ws.send(Message::Binary(bytes.into())).map_err(|_| ())?;
        ws.flush().map_err(|_| ())
    }

    pub fn close(&self, code: u16, reason: &str) {
        let mut ws = self.ws.lock().unwrap();
        let _ = ws.close(Some(CloseFrame {
            code: code.into(),
            reason: reason.to_owned().into(),
        }));
        let _ = ws.flush();
    }

    pub fn drop_tcp(&self) {
        let ws = self.ws.lock().unwrap();
        let _ = ws.get_ref().shutdown(std::net::Shutdown::Both);
    }
}

pub enum AcceptAction {
    Proceed,
    Close(u16, String),
}

pub type OnAcceptFn = dyn Fn(&str, &[String]) -> AcceptAction + Send + Sync;
pub type OnConnectedFn = dyn Fn(Arc<PeerHandle>) + Send + Sync;
pub type OnMessageFn = dyn Fn(Inner, Arc<PeerHandle>) + Send + Sync;

pub struct FakeRelay {
    pub url: String,
    pub daemon_private: [u8; 32],
    pub daemon_public: [u8; 32],
    pub device_private: [u8; 32],
    pub device_public: [u8; 32],
    pub machine_id: String,
    pub connections: Arc<AtomicUsize>,
    pub raw_bytes_seen: Arc<Mutex<Vec<Vec<u8>>>>,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl FakeRelay {
    pub fn start(
        purpose: Purpose,
        machine_id: impl Into<String>,
        on_accept: Arc<OnAcceptFn>,
        on_connected: Option<Arc<OnConnectedFn>>,
        on_message: Arc<OnMessageFn>,
    ) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let addr = listener.local_addr().unwrap();
        let url = format!("http://{addr}");

        let daemon_private = generate_private_key();
        let daemon_public = public_key(&daemon_private);
        let device_private = generate_private_key();
        let device_public = public_key(&device_private);
        let machine_id = machine_id.into();
        let connections = Arc::new(AtomicUsize::new(0));
        let raw_bytes_seen = Arc::new(Mutex::new(Vec::new()));
        let stop = Arc::new(AtomicBool::new(false));

        let mid_c = machine_id.clone();
        let conns_c = Arc::clone(&connections);
        let raw_c = Arc::clone(&raw_bytes_seen);
        let stop_c = Arc::clone(&stop);

        let thread = std::thread::spawn(move || {
            while !stop_c.load(Ordering::Acquire) {
                match listener.accept() {
                    Ok((stream, _)) => {
                        let _ = stream.set_nonblocking(false);
                        let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
                        let _ = stream.set_write_timeout(Some(Duration::from_secs(5)));
                        conns_c.fetch_add(1, Ordering::SeqCst);
                        let mid = mid_c.clone();
                        let on_accept = Arc::clone(&on_accept);
                        let on_connected = on_connected.clone();
                        let on_message = Arc::clone(&on_message);
                        let raw = Arc::clone(&raw_c);
                        let stop_conn = Arc::clone(&stop_c);
                        std::thread::spawn(move || {
                            serve_conn(
                                stream,
                                purpose,
                                &mid,
                                &daemon_private,
                                on_accept,
                                on_connected,
                                on_message,
                                raw,
                                stop_conn,
                            );
                        });
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                        std::thread::sleep(Duration::from_millis(5));
                    }
                    Err(_) => break,
                }
            }
        });

        Self {
            url,
            daemon_private,
            daemon_public,
            device_private,
            device_public,
            machine_id,
            connections,
            raw_bytes_seen,
            stop,
            thread: Some(thread),
        }
    }

    pub fn info(&self) -> RelayInfo {
        RelayInfo {
            relay_url: self.url.clone(),
            machine_id: self.machine_id.clone(),
            daemon_key: b64url(&self.daemon_public),
            device_id: TEST_DEVICE_ID.to_owned(),
        }
    }

    pub fn secrets(&self) -> RelaySecrets {
        RelaySecrets {
            client_token: TEST_TOKEN.to_owned(),
            device_private_key: b64url(&self.device_private),
        }
    }

    pub fn connection_count(&self) -> usize {
        self.connections.load(Ordering::SeqCst)
    }
}

impl Drop for FakeRelay {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn serve_conn(
    stream: TcpStream,
    purpose: Purpose,
    machine_id: &str,
    daemon_private: &[u8; 32],
    on_accept: Arc<OnAcceptFn>,
    on_connected: Option<Arc<OnConnectedFn>>,
    on_message: Arc<OnMessageFn>,
    raw_bytes_seen: Arc<Mutex<Vec<Vec<u8>>>>,
    stop: Arc<AtomicBool>,
) {
    let mut path = String::new();
    let mut offered = Vec::new();
    let Ok(mut ws) = tungstenite::accept_hdr(stream, |req: &Request, mut resp: Response| {
        path = req.uri().path().to_owned();
        if let Some(val) = req.headers().get("sec-websocket-protocol")
            && let Ok(s) = val.to_str()
        {
            offered = s.split(',').map(|p| p.trim().to_owned()).collect();
        }
        if offered.iter().any(|p| p == "mahcode-relay.v1") {
            resp.headers_mut().insert(
                "sec-websocket-protocol",
                "mahcode-relay.v1".parse().unwrap(),
            );
        }
        Ok::<Response, ErrorResponse>(resp)
    }) else {
        return;
    };

    if let AcceptAction::Close(code, reason) = on_accept(&path, &offered) {
        let _ = ws.close(Some(CloseFrame {
            code: code.into(),
            reason: reason.into(),
        }));
        let _ = ws.flush();
        return;
    }

    let msg1 = match ws.read() {
        Ok(Message::Binary(bytes)) => {
            raw_bytes_seen.lock().unwrap().push(bytes.to_vec());
            bytes
        }
        _ => return,
    };

    let prologue_bytes = prologue(machine_id, purpose);
    let mut hs = Handshake::responder(daemon_private, &prologue_bytes).unwrap();
    if hs.read(&msg1).is_err() {
        let _ = ws.close(Some(CloseFrame {
            code: 4400u16.into(),
            reason: "handshake_failed".into(),
        }));
        let _ = ws.flush();
        return;
    }
    let remote_static = hs.remote_static();
    let Ok(msg2) = hs.write() else {
        return;
    };
    if ws.send(Message::Binary(msg2.into())).is_err() || ws.flush().is_err() {
        return;
    }
    let Ok((transport, handshake_hash)) = hs.finish() else {
        return;
    };

    let read_stream = ws.get_ref().try_clone().unwrap();
    let _ = read_stream.set_read_timeout(Some(Duration::from_millis(50)));
    let ws = Arc::new(Mutex::new(ws));
    let transport = Arc::new(Mutex::new(transport));
    let peer = Arc::new(PeerHandle {
        ws: Arc::clone(&ws),
        transport: Arc::clone(&transport),
        handshake_hash,
        offered_protocols: offered,
        path,
        remote_static,
    });

    if matches!(purpose, Purpose::Connect) {
        let _ = peer.send(&Inner::Hello {
            v: 1,
            device_id: TEST_DEVICE_ID.to_owned(),
            machine_name: "Fake Mac".to_owned(),
            daemon_version: "0.1.0".to_owned(),
        });
    }
    if let Some(cb) = on_connected {
        cb(Arc::clone(&peer));
    }

    let mut reassembler = Reassembler::default();
    while !stop.load(Ordering::Acquire) {
        let next = {
            let mut guard = ws.lock().unwrap();
            let _ = guard
                .get_ref()
                .set_read_timeout(Some(Duration::from_millis(20)));
            guard.read()
        };
        match next {
            Ok(Message::Binary(bytes)) => {
                let pt = {
                    let mut tr = transport.lock().unwrap();
                    match tr.decrypt(&bytes) {
                        Ok(pt) => pt,
                        Err(_) => return,
                    }
                };
                match reassembler.push(&pt) {
                    Ok(Some(json_bytes)) => {
                        if let Ok(inner) = serde_json::from_slice::<Inner>(&json_bytes) {
                            on_message(inner, Arc::clone(&peer));
                        }
                    }
                    Ok(None) => {}
                    Err(_) => return,
                }
            }
            Ok(Message::Close(_)) => return,
            Ok(_) => {}
            Err(tungstenite::Error::Io(e))
                if matches!(
                    e.kind(),
                    std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
                ) =>
            {
                // The read holds the lock for its whole timeout. Without a pause this thread takes
                // the lock again at once, and a `PeerHandle::send` from another thread may wait
                // until the app's next ping (25 s).
                std::thread::sleep(Duration::from_millis(1));
            }
            Err(_) => return,
        }
    }
}

pub fn default_accept() -> Arc<OnAcceptFn> {
    Arc::new(|_, _| AcceptAction::Proceed)
}

pub fn test_device_public(relay: &FakeRelay) -> [u8; 32] {
    relay.device_public
}
