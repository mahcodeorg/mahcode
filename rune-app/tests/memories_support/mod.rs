//! Fixture daemon and harness shared by the Memories page tests.
#![allow(dead_code)]

use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::{Arc, Mutex, mpsc};
use std::thread;

use mahcode_app::loader;
use mahcode_app::model::api::Client;
use mahcode_app::model::settings::memory::{
    ListMemoriesQuery, MemoryKind, MemoryRecord, MemoryScope, MemorySource, MemoryStatus,
    ReflectionRunRecord, ReflectionRunStatus, ReflectionSettings, ReflectionTrigger,
    filter_fixture_memories,
};
use mahcode_app::model::settings::types::StampedCommand;
use mahcode_app::model::source::Source;
use mahcode_app::ui::preferences;
use mahcode_app::ui::{self, Request, State};
use rune::{App, AppSpec, Env, Runtime};
use serde_json::{Value, json};

pub const WIDE: (f32, f32) = (1200.0, 800.0);
pub const PHONE: (f32, f32) = (390.0, 800.0);

#[derive(Default)]
pub struct ServerState {
    pub settings: ReflectionSettings,
    pub runs: Vec<ReflectionRunRecord>,
    pub memories: Vec<MemoryRecord>,
    pub fail_settings_get: Option<String>,
    pub fail_settings_put: Option<String>,
    pub fail_runs_get: Option<String>,
    pub fail_memories_get: Option<String>,
    pub next_id: u64,
    pub requests: Vec<(String, String)>,
}

pub struct FakeServer {
    pub url: String,
    pub state: Arc<Mutex<ServerState>>,
    pub stop: Arc<std::sync::atomic::AtomicBool>,
    pub handle: Option<thread::JoinHandle<()>>,
}

impl FakeServer {
    pub fn start(initial: ServerState) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let addr = listener.local_addr().unwrap();
        let state = Arc::new(Mutex::new(initial));
        let stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let st = Arc::clone(&state);
        let stop_flag = Arc::clone(&stop);

        let handle = thread::spawn(move || {
            while !stop_flag.load(std::sync::atomic::Ordering::Relaxed) {
                match listener.accept() {
                    Ok((mut stream, _)) => {
                        let _ = stream.set_nonblocking(false);
                        let (method, path, body) = read_http_request(&mut stream);
                        let (status, resp_body) = handle_request(&st, &method, &path, &body);
                        let reply = format!(
                            "HTTP/1.1 {status} OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{resp_body}",
                            resp_body.len()
                        );
                        let _ = stream.write_all(reply.as_bytes());
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                        thread::sleep(std::time::Duration::from_millis(5));
                    }
                    Err(_) => break,
                }
            }
        });

        Self {
            url: format!("http://{addr}"),
            state,
            stop,
            handle: Some(handle),
        }
    }
}

impl Drop for FakeServer {
    fn drop(&mut self) {
        self.stop.store(true, std::sync::atomic::Ordering::Relaxed);
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
    }
}

pub fn read_http_request(stream: &mut std::net::TcpStream) -> (String, String, String) {
    let mut buf = Vec::new();
    let mut tmp = [0u8; 4096];
    let mut header_end = None;
    let mut content_len = 0usize;
    loop {
        match stream.read(&mut tmp) {
            Ok(0) => break,
            Ok(n) => {
                buf.extend_from_slice(&tmp[..n]);
                if header_end.is_none()
                    && let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n")
                {
                    header_end = Some(pos + 4);
                    let headers = String::from_utf8_lossy(&buf[..pos]);
                    for line in headers.lines() {
                        if let Some((k, v)) = line.split_once(':')
                            && k.trim().eq_ignore_ascii_case("content-length")
                        {
                            content_len = v.trim().parse().unwrap_or(0);
                        }
                    }
                }
                if let Some(end) = header_end
                    && buf.len() >= end + content_len
                {
                    break;
                }
            }
            Err(_) => break,
        }
    }
    let end = header_end.unwrap_or(buf.len());
    let head = String::from_utf8_lossy(&buf[..end]).to_string();
    let body = String::from_utf8_lossy(&buf[end..]).to_string();
    let mut first = head.lines().next().unwrap_or("").split_whitespace();
    let method = first.next().unwrap_or("GET").to_owned();
    let path = first.next().unwrap_or("/").to_owned();
    (method, path, body)
}

pub fn decode_query(raw: &str) -> ListMemoriesQuery {
    let mut q = ListMemoriesQuery::default();
    for pair in raw.split('&').filter(|s| !s.is_empty()) {
        let (k, v) = pair.split_once('=').unwrap_or((pair, ""));
        let val = v.replace("%20", " ").replace('+', " ").replace("%2C", ",");
        match k {
            "scope" => q.scope = MemoryScope::parse(&val),
            "project_id" => q.project_id = Some(val),
            "status" => q.status = Some(val),
            "kind" => q.kind = MemoryKind::parse(&val),
            "q" => q.q = Some(val),
            "limit" => q.limit = val.parse().ok(),
            "offset" => q.offset = val.parse().ok(),
            _ => {}
        }
    }
    q
}

pub fn handle_request(
    state: &Arc<Mutex<ServerState>>,
    method: &str,
    path: &str,
    body: &str,
) -> (u16, String) {
    let mut st = state.lock().unwrap();
    st.requests.push((method.to_owned(), path.to_owned()));
    let (route, query_str) = path.split_once('?').unwrap_or((path, ""));

    match (method, route) {
        ("GET", "/api/bots") => (
            200,
            json!([{
                "id": "b1",
                "session_id": "s1",
                "name": "Builder",
                "icon": "avatar:202",
                "status": "idle",
                "kind": "project"
            }])
            .to_string(),
        ),
        ("GET", "/api/models") => (
            200,
            json!([
                {
                    "id": "anthropic/claude-sonnet-4-6",
                    "name": "Claude Sonnet 4.6",
                    "provider": "anthropic",
                    "reasoning": true
                },
                {
                    "id": "claude-code/sonnet",
                    "name": "Claude Code Sonnet",
                    "provider": "claude-code",
                    "reasoning": true
                }
            ])
            .to_string(),
        ),
        ("GET", "/api/projects") => (
            200,
            json!([{ "id": "p1", "name": "Alpha", "path": "/work/alpha" }]).to_string(),
        ),
        ("GET", "/api/memory/settings") => {
            if let Some(msg) = &st.fail_settings_get {
                return (500, json!({ "detail": msg }).to_string());
            }
            (200, serde_json::to_string(&st.settings).unwrap())
        }
        ("PUT", "/api/memory/settings") => {
            if let Some(msg) = &st.fail_settings_put {
                return (400, json!({ "detail": msg }).to_string());
            }
            let next: ReflectionSettings = serde_json::from_str(body).unwrap();
            st.settings = next.clone();
            (200, serde_json::to_string(&next).unwrap())
        }
        ("POST", "/api/memory/reflect") => {
            st.runs.insert(
                0,
                ReflectionRunRecord {
                    id: "r-live".into(),
                    trigger: ReflectionTrigger::Manual,
                    started_at: "2026-12-30T01:00:00Z".into(),
                    status: ReflectionRunStatus::Running,
                    ..Default::default()
                },
            );
            (202, json!({ "started": true }).to_string())
        }
        ("GET", "/api/memory/runs") => {
            if let Some(msg) = &st.fail_runs_get {
                return (500, json!({ "detail": msg }).to_string());
            }
            (200, json!({ "runs": st.runs }).to_string())
        }
        ("GET", "/api/memories") => {
            if let Some(msg) = &st.fail_memories_get {
                return (500, json!({ "detail": msg }).to_string());
            }
            let q = decode_query(query_str);
            let filtered = filter_fixture_memories(st.memories.clone(), &q);
            (200, json!({ "memories": filtered }).to_string())
        }
        ("POST", "/api/memories") => {
            let v: Value = serde_json::from_str(body).unwrap();
            st.next_id += 1;
            let rec = MemoryRecord {
                id: format!("m-new-{}", st.next_id),
                scope: v["scope"]
                    .as_str()
                    .and_then(MemoryScope::parse)
                    .unwrap_or(MemoryScope::Global),
                project_id: v["project_id"].as_str().map(str::to_owned),
                kind: v["kind"]
                    .as_str()
                    .and_then(MemoryKind::parse)
                    .unwrap_or(MemoryKind::UserPreference),
                content: v["content"].as_str().unwrap_or("").to_owned(),
                confidence: 1.0,
                confirm_count: 1,
                status: MemoryStatus::Active,
                source: MemorySource::User,
                created_at: "2026-12-30T00:00:00Z".into(),
                updated_at: "2026-12-30T00:00:00Z".into(),
                last_confirmed_at: "2026-12-30T00:00:00Z".into(),
                ..Default::default()
            };
            st.memories.push(rec.clone());
            (201, serde_json::to_string(&rec).unwrap())
        }
        ("PATCH", p) if p.starts_with("/api/memories/") => {
            let id = p.trim_start_matches("/api/memories/");
            let v: Value = serde_json::from_str(body).unwrap();
            if let Some(m) = st.memories.iter_mut().find(|m| m.id == id) {
                if let Some(c) = v["content"].as_str() {
                    m.content = c.to_owned();
                }
                if let Some(s) = v["status"].as_str() {
                    m.status = match s {
                        "pinned" => MemoryStatus::Pinned,
                        "rejected" => MemoryStatus::Rejected,
                        "superseded" => MemoryStatus::Superseded,
                        _ => MemoryStatus::Active,
                    };
                }
                return (200, serde_json::to_string(m).unwrap());
            }
            (404, json!({ "detail": "not found" }).to_string())
        }
        ("DELETE", p) if p.starts_with("/api/memories/") => {
            let id = p.trim_start_matches("/api/memories/");
            st.memories.retain(|m| m.id != id);
            (200, json!({ "deleted": true }).to_string())
        }
        _ => (200, "{}".into()),
    }
}

pub struct Harness {
    pub rt: Runtime<State>,
    pub requests: mpsc::Receiver<Request>,
    pub pref_rx: mpsc::Receiver<StampedCommand>,
    pub source: Source,
    pub _server: FakeServer,
}

impl Harness {
    pub fn new(initial: ServerState, size: (f32, f32), dark: bool) -> Self {
        let server = FakeServer::start(initial);
        let source = Source::Daemon(Client::new(&server.url));
        let (send, requests) = mpsc::channel();
        let (pref_tx, pref_rx) = mpsc::channel();
        let mut state = State::new(source.name(), send);
        state.preferences.connect(pref_tx);
        state.sidebar.store.projects = vec![mahcode_app::model::sidebar::types::Project {
            id: "p1".into(),
            name: "Alpha".into(),
            path: "/work/alpha".into(),
            ..Default::default()
        }];
        state.retry();
        loader::serve_pending(&mut state, &requests, &source);
        state.open_memories_page();
        let mut spec = AppSpec::without_init("test", size, ui::view);
        spec.poll = Some(ui::poll);
        let rt = App::new(spec)
            .init(move || state)
            .headless_runtime(size, Env::new(dark, 1.0));
        let mut h = Self {
            rt,
            requests,
            pref_rx,
            source,
            _server: server,
        };
        h.serve();
        h
    }

    pub fn settle(&mut self) {
        for _ in 0..6 {
            self.rt.frame(1.0 / 60.0);
        }
    }

    pub fn serve(&mut self) {
        for _ in 0..4 {
            self.settle();
            let _ = self.requests.try_iter().count();
            let pref_rx = &self.pref_rx;
            let source = &self.source;
            self.rt.update(|state, _| {
                preferences::serve_pending(state, pref_rx, source);
            });
        }
        self.settle();
    }

    pub fn has(&self, key: &str) -> bool {
        self.rt.presented(key).is_some()
    }
}

pub fn sample_server_state() -> ServerState {
    ServerState {
        settings: ReflectionSettings {
            enabled: true,
            model: Some("anthropic/claude-sonnet-4-6".into()),
            run_at: "03:00".into(),
            min_idle_minutes: 60,
            max_sessions_per_run: 50,
            expose_to_agents: true,
        },
        runs: vec![
            ReflectionRunRecord {
                id: "r1".into(),
                trigger: ReflectionTrigger::Schedule,
                model: "anthropic/claude-sonnet-4-6".into(),
                started_at: "2026-12-29T03:00:00Z".into(),
                status: ReflectionRunStatus::Succeeded,
                sessions_seen: 4,
                added: 2,
                updated: 1,
                superseded: 0,
                ..Default::default()
            },
            ReflectionRunRecord {
                id: "r2".into(),
                trigger: ReflectionTrigger::Manual,
                model: "anthropic/claude-sonnet-4-6".into(),
                started_at: "2026-12-28T12:00:00Z".into(),
                status: ReflectionRunStatus::Failed,
                sessions_seen: 1,
                error: Some("rate limited".into()),
                ..Default::default()
            },
        ],
        memories: vec![
            MemoryRecord {
                id: "m1".into(),
                scope: MemoryScope::Global,
                kind: MemoryKind::CodingStyle,
                content: "Always run cargo clippy before committing".into(),
                confidence: 0.95,
                confirm_count: 3,
                status: MemoryStatus::Pinned,
                source: MemorySource::User,
                last_confirmed_at: "2026-12-29T10:00:00Z".into(),
                ..Default::default()
            },
            MemoryRecord {
                id: "m2".into(),
                scope: MemoryScope::Project,
                project_id: Some("p1".into()),
                kind: MemoryKind::Workflow,
                content: "Keep unit tests in *_tests.rs sibling files".into(),
                confidence: 0.88,
                confirm_count: 2,
                status: MemoryStatus::Active,
                source: MemorySource::Reflection,
                last_confirmed_at: "2026-12-28T10:00:00Z".into(),
                ..Default::default()
            },
        ],
        ..Default::default()
    }
}
