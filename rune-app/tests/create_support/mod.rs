//! An own fixture server that answers by method and path and records every request, and a window
//! over it whose requests are served only when the test says so: that is how a test acts while a
//! creation is on its way.
#![allow(dead_code)]

use std::collections::HashMap;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::time::Duration;

use mahcode_app::loader;
use mahcode_app::model::api::Client;
use mahcode_app::model::overview::types::Session;
use mahcode_app::model::sidebar::api::{Data, Want};
use mahcode_app::model::sidebar::types::{Project, Workspace, WorkspaceKind};
use mahcode_app::model::source::Source;
use mahcode_app::model::types::Model;
use mahcode_app::model::wire::Command;
use mahcode_app::ui::{self, Request, State};
use rune::{App, AppSpec, Env, Ime, Key, KeyEvent, Mods, Runtime};
use serde_json::{Value, json};

pub const WIDE: (f32, f32) = (1200.0, 820.0);
pub const PHONE: (f32, f32) = (390.0, 844.0);

#[derive(Clone, Debug)]
pub struct Recorded {
    pub method: String,
    pub path: String,
    pub body: String,
}

impl Recorded {
    pub fn line(&self) -> String {
        format!("{} {}", self.method, self.path)
    }

    pub fn json(&self) -> Value {
        serde_json::from_str(&self.body).unwrap_or(Value::Null)
    }
}

#[derive(Default)]
struct Routes {
    /// The next answers of a route, before its usual one.
    once: HashMap<String, Vec<(u16, String)>>,
}

pub struct Server {
    pub base: String,
    seen: Arc<Mutex<Vec<Recorded>>>,
    routes: Arc<Mutex<Routes>>,
    stop: Arc<AtomicBool>,
}

pub fn session_json(id: &str, workspace: Option<&str>, model: Option<&str>) -> Value {
    json!({
        "id": id, "title": "Interactive Session", "status": "idle", "project_id": "p1",
        "workspace_id": workspace, "selected_model": model,
        "created_at": "2026-12-30T10:00:00Z", "updated_at": "2026-12-30T10:00:00Z",
    })
}

/// What a daemon with one project answers.
fn usual(method: &str, path: &str, body: &str) -> (u16, String) {
    let body: Value = serde_json::from_str(body).unwrap_or(Value::Null);
    let model = body["model"].as_str().or(body["selected_model"].as_str());
    let answer = match (method, path) {
        ("POST", "/api/workspaces/w1/sessions" | "/api/workspaces/w2/sessions") => {
            json!({ "session_id": "made" })
        }
        ("GET", "/api/sessions/made") => session_json("made", Some("w1"), Some("acme/swift")),
        ("PATCH", "/api/sessions/made") => session_json("made", Some("w1"), model),
        ("POST", "/api/sessions") => session_json("made", None, None),
        ("GET", "/api/health") => json!({ "version": "1.0.0", "os": "linux" }),
        ("GET", p) if p.contains("/messages") => json!({ "messages": [] }),
        ("GET", p) if p.ends_with("/processes") => json!([]),
        _ => json!({}),
    };
    (200, answer.to_string())
}

impl Server {
    pub fn start() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind fixture server");
        listener.set_nonblocking(true).expect("nonblocking");
        let base = format!("http://{}", listener.local_addr().expect("address"));
        let seen = Arc::new(Mutex::new(Vec::new()));
        let routes = Arc::new(Mutex::new(Routes::default()));
        let stop = Arc::new(AtomicBool::new(false));
        let (log, table, halt) = (seen.clone(), routes.clone(), stop.clone());
        std::thread::spawn(move || {
            while !halt.load(Ordering::Relaxed) {
                match listener.accept() {
                    Ok((stream, _)) => serve(stream, &log, &table),
                    Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                        std::thread::sleep(Duration::from_millis(3));
                    }
                    Err(_) => break,
                }
            }
        });
        Self {
            base,
            seen,
            routes,
            stop,
        }
    }

    /// The next request of `line` ("POST /api/sessions") is answered with this.
    pub fn once(&self, line: &str, status: u16, body: Value) {
        self.routes
            .lock()
            .unwrap()
            .once
            .entry(line.to_owned())
            .or_default()
            .push((status, body.to_string()));
    }

    pub fn refuse(&self, line: &str, why: &str) {
        self.once(line, 500, json!({ "message": why }));
    }

    pub fn all(&self) -> Vec<Recorded> {
        self.seen.lock().unwrap().clone()
    }

    /// The requests that change something, as "METHOD /path".
    pub fn writes(&self) -> Vec<String> {
        self.all()
            .iter()
            .filter(|r| r.method != "GET")
            .map(Recorded::line)
            .collect()
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

fn serve(mut stream: TcpStream, log: &Mutex<Vec<Recorded>>, routes: &Mutex<Routes>) {
    let _ = stream.set_nonblocking(false);
    let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(2)));
    let Some(request) = read(&mut stream) else {
        return;
    };
    let line = request.line();
    let queued = routes
        .lock()
        .unwrap()
        .once
        .get_mut(&line)
        .filter(|q| !q.is_empty())
        .map(|q| q.remove(0));
    let (status, body) =
        queued.unwrap_or_else(|| usual(&request.method, &request.path, &request.body));
    log.lock().unwrap().push(request);
    // Status 0: the connection closes with no answer.
    if status == 0 {
        return;
    }
    let reply = format!(
        "HTTP/1.1 {status} X\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    let _ = stream.write_all(reply.as_bytes());
}

/// Up to the blank line, then all of `Content-Length`.
fn read(stream: &mut TcpStream) -> Option<Recorded> {
    let mut buf = Vec::new();
    let mut chunk = [0u8; 1024];
    let head_end = loop {
        let n = stream.read(&mut chunk).ok()?;
        if n == 0 {
            return None;
        }
        buf.extend_from_slice(&chunk[..n]);
        if let Some(at) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
            break at;
        }
    };
    let head = String::from_utf8_lossy(&buf[..head_end]).into_owned();
    let mut first = head.lines().next()?.split_whitespace();
    let method = first.next()?.to_owned();
    let path = first.next()?.to_owned();
    let length: usize = head
        .lines()
        .filter_map(|l| l.split_once(':'))
        .find(|(k, _)| k.eq_ignore_ascii_case("content-length"))
        .and_then(|(_, v)| v.trim().parse().ok())
        .unwrap_or(0);
    let start = head_end + 4;
    while buf.len() < start + length {
        let n = stream.read(&mut chunk).ok()?;
        if n == 0 {
            break;
        }
        buf.extend_from_slice(&chunk[..n]);
    }
    let body = String::from_utf8_lossy(&buf[start..buf.len().min(start + length)]).into_owned();
    Some(Recorded { method, path, body })
}

pub fn model(id: &str, name: &str, active: bool) -> Model {
    Model {
        id: id.to_owned(),
        name: name.to_owned(),
        provider: "acme".to_owned(),
        is_default: active,
        ..Model::default()
    }
}

pub fn workspace(id: &str, name: &str, kind: WorkspaceKind) -> Workspace {
    Workspace {
        id: id.to_owned(),
        project_id: "p1".to_owned(),
        kind,
        name: name.to_owned(),
        ..Default::default()
    }
}

/// One project "greenhouse" with its checkout and a worktree, one idle session in the worktree.
pub fn state(server: &Server) -> (State, mpsc::Receiver<Request>) {
    let (tx, rx) = mpsc::channel();
    let mut s = State::new(server.base.clone(), tx);
    s.bots_loaded = true;
    s.apply_sidebar(
        &Want::Projects,
        Ok(Data::Projects(vec![Project {
            id: "p1".to_owned(),
            name: "greenhouse".to_owned(),
            path: "/work/greenhouse".to_owned(),
            ..Default::default()
        }])),
    );
    s.apply_sidebar(
        &Want::Workspaces("p1".to_owned()),
        Ok(Data::Workspaces(vec![
            workspace("w1", "greenhouse", WorkspaceKind::Primary),
            workspace("w2", "sensors", WorkspaceKind::Managed),
        ])),
    );
    let old: Session = serde_json::from_value(session_json("old", Some("w2"), None)).unwrap();
    s.apply_sidebar(&Want::Sessions, Ok(Data::Sessions(vec![old])));
    s.sidebar.store.ui_state_loaded = true;
    s.models = vec![
        model("acme/quill", "Quill", false),
        model("acme/swift", "Swift", true),
    ];
    s.choices = s.models.clone();
    (s, rx)
}

pub struct Window {
    pub rt: Runtime<State>,
    pub rx: mpsc::Receiver<Request>,
    pub source: Source,
    /// What went out on the live connection.
    pub sent: Arc<Mutex<Vec<Command>>>,
}

impl Window {
    pub fn open(server: &Server, size: (f32, f32)) -> Self {
        let (mut s, rx) = state(server);
        let sent = Arc::new(Mutex::new(Vec::new()));
        let log = sent.clone();
        s.link = Some(Box::new(move |c| log.lock().unwrap().push(c)));
        s.online = true;
        let mut spec = AppSpec::without_init("test", size, ui::view);
        spec.poll = Some(ui::poll);
        let rt = App::new(spec)
            .init(move || s)
            .headless_runtime(size, Env::new(true, 1.0));
        let mut window = Self {
            rt,
            rx,
            source: Source::Daemon(Client::new(&server.base)),
            sent,
        };
        window.settle();
        window
    }

    pub fn settle(&mut self) {
        for _ in 0..12 {
            self.rt.frame(1.0 / 60.0);
        }
    }

    /// Answers everything asked so far, and what the answers ask.
    pub fn serve(&mut self) {
        while let Ok(request) = self.rx.try_recv() {
            if let Some(reply) = loader::fetch(&self.source, request) {
                self.rt.update(|s, _| s.apply(reply));
            }
        }
        self.settle();
    }

    pub fn click(&mut self, key: &str) {
        assert!(self.rt.presented(key).is_some(), "no {key} on screen");
        self.rt.click(key);
        self.settle();
    }

    pub fn type_text(&mut self, words: &str) {
        self.rt.ime(Ime::Commit(words.into()));
        self.settle();
    }

    pub fn press(&mut self, key: Key) {
        self.rt.key(KeyEvent {
            key,
            mods: Mods::default(),
        });
        self.settle();
    }

    pub fn shows(&self, key: &str) -> bool {
        self.rt.presented(key).is_some()
    }

    pub fn update(&mut self, change: impl FnOnce(&mut State)) {
        self.rt.update(|s, _| change(s));
        self.settle();
    }

    /// The messages sent to a session, as (session, text).
    pub fn messages(&self) -> Vec<(String, String)> {
        self.sent
            .lock()
            .unwrap()
            .iter()
            .filter_map(|c| match c {
                Command::SendMessage {
                    session_id,
                    content,
                    ..
                } => Some((session_id.clone(), content.clone())),
                _ => None,
            })
            .collect()
    }
}
