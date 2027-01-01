//! An invented daemon on a local port and a system side that only records.

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use mahcode_app::model::push::controller::Target;
use mahcode_app::model::push::{PushInfo, PushNative, PushPermission};
use mahcode_app::model::servers::Server;

pub const TOKEN: &str = "0123456789abcdef0123456789abcdef0123456789abcdefFEDCBA9876543210";
pub const SESSION: &str = "11111111-2222-3333-4444-555555555555";

#[derive(Default)]
pub struct Daemon {
    /// `METHOD path` and the body of every request.
    pub requests: Vec<(String, String)>,
    /// Answers `GET /api/push` with 404, as an older daemon does.
    pub old: bool,
    /// Rows registered and not yet deleted.
    pub devices: Vec<String>,
}

impl Daemon {
    pub fn lines(&self) -> Vec<&str> {
        self.requests
            .iter()
            .map(|(line, _)| line.as_str())
            .collect()
    }
}

fn read_request(stream: &mut TcpStream) -> Option<(String, String)> {
    stream.set_read_timeout(Some(Duration::from_secs(5))).ok()?;
    let mut raw = Vec::new();
    let mut chunk = [0; 4096];
    let head = loop {
        if let Some(at) = raw.windows(4).position(|w| w == b"\r\n\r\n") {
            break at + 4;
        }
        let n = stream.read(&mut chunk).ok().filter(|n| *n > 0)?;
        raw.extend_from_slice(&chunk[..n]);
    };
    let text = String::from_utf8_lossy(&raw[..head]).into_owned();
    let length: usize = text
        .lines()
        .find_map(|l| {
            let (name, value) = l.split_once(':')?;
            name.eq_ignore_ascii_case("content-length")
                .then(|| value.trim().parse().ok())?
        })
        .unwrap_or(0);
    while raw.len() < head + length {
        let n = stream.read(&mut chunk).ok().filter(|n| *n > 0)?;
        raw.extend_from_slice(&chunk[..n]);
    }
    let mut words = text.split_whitespace();
    let line = format!("{} {}", words.next()?, words.next()?);
    Some((line, String::from_utf8_lossy(&raw[head..]).into_owned()))
}

fn answer(daemon: &mut Daemon, line: &str) -> (u16, String) {
    let not_found = (
        404,
        r#"{"error":"not_found","message":"not found"}"#.to_owned(),
    );
    if line == "GET /api/push" {
        if daemon.old {
            return not_found;
        }
        let devices: Vec<String> = daemon
            .devices
            .iter()
            .map(|id| {
                format!(
                    r#"{{"id":"{id}","platform":"apns","token_suffix":"543210","app_id":"dev.mahcode.app"}}"#
                )
            })
            .collect();
        return (
            200,
            format!(
                r#"{{"available":true,"reason":null,"machine_id":"machine-1","devices":[{}]}}"#,
                devices.join(",")
            ),
        );
    }
    if line == "POST /api/push/devices" {
        if daemon.devices.is_empty() {
            daemon.devices.push("row-1".to_owned());
        }
        return (200, format!(r#"{{"id":"{}"}}"#, daemon.devices[0]));
    }
    if line.ends_with("/test") {
        return (200, r#"{"status":"sent"}"#.to_owned());
    }
    if let Some(id) = line.strip_prefix("DELETE /api/push/devices/") {
        daemon.devices.retain(|d| d != id);
        return (204, String::new());
    }
    if line == format!("GET /api/sessions/{SESSION}") {
        return (
            200,
            format!(r#"{{"id":"{SESSION}","title":"Invented session","status":"idle"}}"#),
        );
    }
    not_found
}

/// Starts the daemon; returns its address.
pub fn daemon() -> (String, Arc<Mutex<Daemon>>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let state = Arc::new(Mutex::new(Daemon::default()));
    let shared = Arc::clone(&state);
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { continue };
            let shared = Arc::clone(&shared);
            std::thread::spawn(move || {
                let Some((line, body)) = read_request(&mut stream) else {
                    return;
                };
                let (status, reply) = {
                    let mut daemon = shared.lock().unwrap();
                    daemon.requests.push((line.clone(), body));
                    answer(&mut daemon, &line)
                };
                let _ = write!(
                    stream,
                    "HTTP/1.1 {status} OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{reply}",
                    reply.len()
                );
            });
        }
    });
    (url, state)
}

#[derive(Default)]
pub struct Phone {
    pub asked: usize,
    pub registered: usize,
    pub unregistered: usize,
    pub open_session: Option<String>,
    pub permission: PushPermission,
}

#[derive(Clone, Default)]
pub struct FakeNative(pub Arc<Mutex<Phone>>);

impl PushNative for FakeNative {
    fn is_mac(&self) -> bool {
        false
    }

    fn info(&self) -> PushInfo {
        PushInfo {
            configured: true,
            environment: "production".to_owned(),
            app_id: "dev.mahcode.app".to_owned(),
            device_name: "Invented phone".to_owned(),
        }
    }

    fn permission(&self) -> PushPermission {
        self.0.lock().unwrap().permission
    }

    fn request_permission(&self) -> PushPermission {
        let mut phone = self.0.lock().unwrap();
        phone.asked += 1;
        phone.permission = PushPermission::Granted;
        phone.permission
    }

    fn register(&self) {
        self.0.lock().unwrap().registered += 1;
    }

    fn unregister(&self) {
        self.0.lock().unwrap().unregistered += 1;
    }

    fn set_open_session(&self, session_id: Option<&str>) {
        self.0.lock().unwrap().open_session = session_id.map(str::to_owned);
    }
}

pub fn server(id: &str, url: &str) -> Server {
    Server {
        id: id.to_owned(),
        name: "Studio Mac".to_owned(),
        base_url: url.to_owned(),
        has_token: false,
        remember_token: false,
        ..Server::local()
    }
}

pub fn target(server: Server) -> Target {
    Target {
        server,
        token: None,
        live: None,
    }
}
