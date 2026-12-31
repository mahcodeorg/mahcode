//! Local HTTP fixture and headless picker test harness.

use std::collections::VecDeque;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::thread;
use std::time::{Duration, Instant};

use mahcode_app::loader;
use mahcode_app::model::overview::api::{Data, Want};
use mahcode_app::model::overview::types::Session;
use mahcode_app::model::settings::SettingsPage;
use mahcode_app::model::sidebar::types::{Project, Workspace, WorkspaceKind};
use mahcode_app::model::source::Source;
use mahcode_app::model::types::{Bot, Model};
use mahcode_app::ui::{self, State};
use rune::{App, AppSpec, Env, Key, KeyEvent, Mods, Runtime};
use serde_json::{Value, json};

#[derive(Clone, Debug)]
pub(super) struct RecordedReq {
    pub(super) method: String,
    pub(super) path: String,
    pub(super) body: String,
}

#[derive(Clone)]
pub(super) struct QueuedResp {
    pub(super) status: u16,
    pub(super) body: String,
    pub(super) delay: Duration,
}

pub(super) struct FixtureServer {
    pub(super) addr: String,
    stop: Arc<AtomicBool>,
    recorded: Arc<Mutex<Vec<RecordedReq>>>,
    pub(super) session_get: Arc<Mutex<VecDeque<QueuedResp>>>,
    pub(super) session_patch: Arc<Mutex<VecDeque<QueuedResp>>>,
    pub(super) default_get: Arc<Mutex<String>>,
    join: Option<thread::JoinHandle<()>>,
}

impl FixtureServer {
    pub(super) fn start(default_session_json: Value) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind fixture server");
        listener.set_nonblocking(true).unwrap();
        let addr = format!("http://{}", listener.local_addr().unwrap());
        let stop = Arc::new(AtomicBool::new(false));
        let recorded = Arc::new(Mutex::new(Vec::new()));
        let session_get = Arc::new(Mutex::new(VecDeque::new()));
        let session_patch = Arc::new(Mutex::new(VecDeque::new()));
        let default_get = Arc::new(Mutex::new(default_session_json.to_string()));

        let stop_c = Arc::clone(&stop);
        let rec_c = Arc::clone(&recorded);
        let get_c = Arc::clone(&session_get);
        let patch_c = Arc::clone(&session_patch);
        let def_c = Arc::clone(&default_get);

        let join = thread::spawn(move || {
            while !stop_c.load(Ordering::Relaxed) {
                match listener.accept() {
                    Ok((mut stream, _)) => {
                        stream.set_nonblocking(false).unwrap();
                        let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
                        let _ = stream.set_write_timeout(Some(Duration::from_secs(2)));
                        handle_conn(&mut stream, &rec_c, &get_c, &patch_c, &def_c);
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                        thread::sleep(Duration::from_millis(5));
                    }
                    Err(_) => break,
                }
            }
        });

        Self {
            addr,
            stop,
            recorded,
            session_get,
            session_patch,
            default_get,
            join: Some(join),
        }
    }

    pub(super) fn take_patches(&self) -> Vec<RecordedReq> {
        self.take_recorded()
            .into_iter()
            .filter(|request| request.method == "PATCH")
            .collect()
    }

    pub(super) fn take_recorded(&self) -> Vec<RecordedReq> {
        std::mem::take(&mut *self.recorded.lock().unwrap())
    }
}

impl Drop for FixtureServer {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(j) = self.join.take() {
            let _ = j.join();
        }
    }
}

fn read_http_request(stream: &mut TcpStream) -> Option<(String, String, String)> {
    let mut buf = Vec::new();
    let mut chunk = [0_u8; 4096];
    let header_end = loop {
        match stream.read(&mut chunk) {
            Ok(0) => return None,
            Ok(n) => {
                buf.extend_from_slice(&chunk[..n]);
                if let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                    break pos + 4;
                }
            }
            Err(_) => return None,
        }
    };
    let head = String::from_utf8_lossy(&buf[..header_end]).to_string();
    let mut lines = head.lines();
    let first = lines.next()?;
    let mut parts = first.split_whitespace();
    let method = parts.next()?.to_owned();
    let path = parts.next()?.to_owned();
    let content_len = lines
        .find_map(|l| {
            let (k, v) = l.split_once(':')?;
            k.eq_ignore_ascii_case("content-length")
                .then(|| v.trim().parse::<usize>().ok())
                .flatten()
        })
        .unwrap_or(0);
    while buf.len() < header_end + content_len {
        match stream.read(&mut chunk) {
            Ok(0) | Err(_) => return None,
            Ok(n) => buf.extend_from_slice(&chunk[..n]),
        }
    }
    let body = String::from_utf8_lossy(&buf[header_end..header_end + content_len]).to_string();
    Some((method, path, body))
}

fn handle_conn(
    stream: &mut TcpStream,
    recorded: &Arc<Mutex<Vec<RecordedReq>>>,
    session_get: &Arc<Mutex<VecDeque<QueuedResp>>>,
    session_patch: &Arc<Mutex<VecDeque<QueuedResp>>>,
    default_get: &Arc<Mutex<String>>,
) {
    let Some((method, path, body)) = read_http_request(stream) else {
        return;
    };
    recorded.lock().unwrap().push(RecordedReq {
        method: method.clone(),
        path: path.clone(),
        body: body.clone(),
    });

    let is_session_root = path
        .strip_prefix("/api/sessions/")
        .is_some_and(|rest| !rest.is_empty() && !rest.contains('/'));
    let (status, resp_body, delay) = if method == "POST" && path == "/api/workspaces/ws-1/sessions"
    {
        (
            200,
            json!({"session_id": "sess-new"}).to_string(),
            Duration::ZERO,
        )
    } else if method == "POST" && path == "/api/sessions" {
        (
            200,
            json!({"id": "sess-new", "project_id": "p1", "agent": "mahcode", "status": "idle"})
                .to_string(),
            Duration::ZERO,
        )
    } else if method == "GET" && is_session_root {
        if let Some(q) = session_get.lock().unwrap().pop_front() {
            (q.status, q.body, q.delay)
        } else {
            (200, default_get.lock().unwrap().clone(), Duration::ZERO)
        }
    } else if method == "PATCH" && is_session_root {
        let queued = session_patch.lock().unwrap().pop_front();
        let reply = queued.unwrap_or_else(|| QueuedResp {
            status: 200,
            body: json!({"id": path.trim_start_matches("/api/sessions/")}).to_string(),
            delay: Duration::ZERO,
        });
        if reply.status == 200 {
            let payload: Value = serde_json::from_str(&body).unwrap();
            let mut stored = default_get.lock().unwrap();
            let mut record: Value = serde_json::from_str(&stored).unwrap();
            if let Some(mode) = payload.get("permission_mode") {
                record["permission_mode"] = mode.clone();
                record["effective_permission_mode"] = if mode.is_null() {
                    json!("full-access")
                } else {
                    mode.clone()
                };
            }
            *stored = record.to_string();
        }
        (reply.status, reply.body, reply.delay)
    } else if path.contains("/messages") || path == "/api/sessions" {
        (200, "[]".to_owned(), Duration::ZERO)
    } else {
        (200, "{}".to_owned(), Duration::ZERO)
    };

    if !delay.is_zero() {
        thread::sleep(delay);
    }
    let resp = format!(
        "HTTP/1.1 {status} OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{resp_body}",
        resp_body.len()
    );
    let _ = stream.write_all(resp.as_bytes());
}

pub(super) struct Harness {
    pub(super) rt: Runtime<State>,
    rep_rx: mpsc::Receiver<mahcode_app::ui::Reply>,
}

impl Harness {
    pub(super) fn new(server: &FixtureServer, size: (f32, f32), dark: bool) -> Self {
        let (req_tx, req_rx) = mpsc::channel();
        let (rep_tx, rep_rx) = mpsc::channel();
        let mut state = State::new("Fixture".into(), req_tx);
        state.online = true;
        state.bots_loaded = true;
        state.link = Some(Box::new(|_| {}));
        state.models = vec![Model {
            id: "anthropic/claude-sonnet-4".into(),
            name: "Claude Sonnet 4".into(),
            ..Default::default()
        }];
        state.choices = state.models.clone();
        state.bots = vec![Bot {
            id: "bot-1".into(),
            session_id: "sess-1".into(),
            name: "Helper".into(),
            status: "idle".into(),
            ..Default::default()
        }];
        state.sidebar.store.projects = vec![Project {
            id: "p1".into(),
            name: "Demo".into(),
            path: "/fictional/greenhouse".into(),
            ..Default::default()
        }];
        state.sidebar.store.workspaces.insert(
            "p1".into(),
            vec![Workspace {
                id: "ws-1".into(),
                project_id: "p1".into(),
                name: "main".into(),
                kind: WorkspaceKind::Primary,
                ..Default::default()
            }],
        );
        let source = Source::Daemon(mahcode_app::model::api::Client::with_token(
            &server.addr,
            None,
        ));
        thread::spawn(move || {
            while let Ok(req) = req_rx.recv_timeout(Duration::from_secs(10)) {
                if let Some(rep) = loader::fetch(&source, req)
                    && rep_tx.send(rep).is_err()
                {
                    break;
                }
            }
        });
        let spec = AppSpec::without_init("test", size, ui::view);
        let mut rt = App::new(spec)
            .init(move || state)
            .headless_runtime(size, Env::new(dark, 1.0));
        rt.update(|s, _| s.select("bot-1"));
        let mut h = Self { rt, rep_rx };
        h.wait_until(|s| s.session_permissions.contains_key("sess-1"));
        h
    }

    pub(super) fn open_general(&mut self) {
        self.rt
            .update(|s, _| s.open_preferences("bot-1", SettingsPage::General));
        self.rt.frame(1.0 / 60.0);
    }

    /// Puts a non-bot session in the sessions list and opens its overview card.
    pub(super) fn open_session(&mut self, id: &str) {
        self.open_session_with(id, false);
    }

    pub(super) fn open_session_with(&mut self, id: &str, private: bool) {
        self.rt.update(|s, _| {
            let session = Session {
                id: id.into(),
                private,
                ..Default::default()
            };
            s.overview
                .store
                .apply(&Want::Sessions, Ok(Data::Sessions(vec![session])));
            s.open_managed(id);
        });
        self.rt.frame(1.0 / 60.0);
        if !private {
            let deadline = Instant::now() + Duration::from_secs(3);
            while !self.rt.state.session_permissions.contains_key(id) {
                if Instant::now() >= deadline {
                    panic!(
                        "timed out opening {id}; chat={:?} ses={:?}",
                        self.rt.state.chat_id(),
                        self.rt.state.session_permissions.keys().collect::<Vec<_>>()
                    );
                }
                if let Ok(rep) = self.rep_rx.recv_timeout(Duration::from_millis(25)) {
                    self.rt.update(|s, _| s.apply(rep));
                    self.rt.frame(1.0 / 60.0);
                }
            }
            self.rt.frame(1.0 / 60.0);
        }
    }

    pub(super) fn drain_replies(&mut self) {
        let deadline = Instant::now() + Duration::from_millis(250);
        while Instant::now() < deadline {
            if let Ok(rep) = self.rep_rx.recv_timeout(Duration::from_millis(25)) {
                self.rt.update(|s, _| s.apply(rep));
            } else {
                break;
            }
        }
        self.rt.frame(1.0 / 60.0);
    }

    pub(super) fn wait_until(&mut self, mut cond: impl FnMut(&State) -> bool) {
        let deadline = Instant::now() + Duration::from_secs(3);
        while !cond(&self.rt.state) {
            assert!(Instant::now() < deadline, "timed out waiting for state");
            if let Ok(rep) = self.rep_rx.recv_timeout(Duration::from_millis(25)) {
                self.rt.update(|s, _| s.apply(rep));
                self.rt.frame(1.0 / 60.0);
            }
        }
        self.rt.frame(1.0 / 60.0);
    }
}

pub(super) fn a11y(rt: &Runtime<State>) -> Value {
    serde_json::from_str(&rt.accessibility_json().to_string()).unwrap()
}

pub(super) fn find_el<'a>(v: &'a Value, key: &str) -> Option<&'a Value> {
    if v.get("key").and_then(Value::as_str) == Some(key) {
        return Some(v);
    }
    if let Some(arr) = v.get("children").and_then(Value::as_array) {
        return arr.iter().find_map(|child| find_el(child, key));
    }
    None
}

pub(super) fn collect_names(v: &Value, out: &mut Vec<String>) {
    if let Some(name) = v.get("name").and_then(Value::as_str) {
        out.push(name.to_owned());
    }
    if let Some(arr) = v.get("children").and_then(Value::as_array) {
        for c in arr {
            collect_names(c, out);
        }
    }
}

pub(super) fn key_event(key: Key) -> KeyEvent {
    KeyEvent {
        key,
        mods: Mods::default(),
    }
}
