//! Integration tests for the Memories page with a local fixture HTTP server.

use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::{Arc, Mutex, mpsc};
use std::thread;

use mahcode_app::loader;
use mahcode_app::model::api::Client;
use mahcode_app::model::overview::api::{Data, Want};
use mahcode_app::model::overview::types::{Automation, Session};
use mahcode_app::model::servers::{Server, ServerList};
use mahcode_app::model::settings::memory::{
    ListMemoriesQuery, MemoryKind, MemoryRecord, MemoryScope, MemorySource, MemoryStatus,
    ReflectionRunRecord, ReflectionRunStatus, ReflectionSettings, ReflectionTrigger,
    filter_fixture_memories,
};
use mahcode_app::model::settings::types::StampedCommand;
use mahcode_app::model::socket::Incoming;
use mahcode_app::model::source::Source;
use mahcode_app::model::wire::{Event, ServerMessage};
use mahcode_app::ui::automations::{
    AutomationRoute, actions as auto_actions, open_automations_page,
};
use mahcode_app::ui::memories::MemorySubTab;
use mahcode_app::ui::preferences;
use mahcode_app::ui::{self, ActivePage, Request, State, SwitchOutcome};
use rune::{App, AppSpec, Env, Runtime};
use serde_json::{Value, json};

const WIDE: (f32, f32) = (1200.0, 800.0);
const PHONE: (f32, f32) = (390.0, 800.0);

#[derive(Default)]
struct ServerState {
    settings: ReflectionSettings,
    runs: Vec<ReflectionRunRecord>,
    memories: Vec<MemoryRecord>,
    fail_settings_get: Option<String>,
    fail_settings_put: Option<String>,
    fail_memories_get: Option<String>,
    next_id: u64,
    requests: Vec<(String, String)>,
}

struct FakeServer {
    url: String,
    state: Arc<Mutex<ServerState>>,
    stop: Arc<std::sync::atomic::AtomicBool>,
    handle: Option<thread::JoinHandle<()>>,
}

impl FakeServer {
    fn start(initial: ServerState) -> Self {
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

fn read_http_request(stream: &mut std::net::TcpStream) -> (String, String, String) {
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

fn decode_query(raw: &str) -> ListMemoriesQuery {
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

fn handle_request(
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
        ("POST", "/api/memory/reflect") => (202, json!({ "started": true }).to_string()),
        ("GET", "/api/memory/runs") => (200, json!({ "runs": st.runs }).to_string()),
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

struct Harness {
    rt: Runtime<State>,
    requests: mpsc::Receiver<Request>,
    pref_rx: mpsc::Receiver<StampedCommand>,
    source: Source,
    _server: FakeServer,
}

impl Harness {
    fn new(initial: ServerState, size: (f32, f32), dark: bool) -> Self {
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

    fn settle(&mut self) {
        for _ in 0..6 {
            self.rt.frame(1.0 / 60.0);
        }
    }

    fn serve(&mut self) {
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

    fn has(&self, key: &str) -> bool {
        self.rt.presented(key).is_some()
    }
}

fn sample_server_state() -> ServerState {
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

#[test]
fn reflection_settings_save_fail_and_runs_list() {
    let mut h = Harness::new(sample_server_state(), WIDE, true);
    assert_eq!(h.rt.state.active_page, ActivePage::Memories);
    assert!(h.has("memories-reflection-section"));
    assert!(h.has("memories-runs-section"));
    assert!(h.has("memories-run-r1"));
    assert!(h.has("memories-run-r2"));
    assert!(!h.rt.has_layer_effects_in_chunks());

    // Toggle nightly self-reflection -> dirty -> Save changes
    h.rt.click("memories-reflection-enabled");
    h.settle();
    h.rt.click("memories-reflection-save-btn");
    h.serve();
    assert!(!h.rt.state.memories.draft.enabled);
    assert!(!h.rt.state.memories.saved.enabled);
    assert!(h.rt.state.memories.reflection_error.is_none());

    // Failed save surfaces error
    {
        let mut st = h._server.state.lock().unwrap();
        st.fail_settings_put = Some("invalid run_at".into());
    }
    h.rt.click("memories-reflection-enabled");
    h.settle();
    h.rt.click("memories-reflection-save-btn");
    h.serve();
    assert_eq!(
        h.rt.state.memories.reflection_error.as_deref(),
        Some("invalid run_at")
    );
    assert!(h.has("memories-reflection-error"));
}

#[test]
fn memories_list_search_empty_create_edit_pin_reject_delete() {
    let mut h = Harness::new(sample_server_state(), WIDE, false);
    h.rt.update(|state, _| {
        state.set_memories_sub_tab(MemorySubTab::Memories);
    });
    h.settle();
    assert!(h.has("memories-group-global"));
    assert!(h.has("memories-group-project:p1"));
    assert!(h.has("memories-row-m1"));
    assert!(h.has("memories-row-m2"));
    assert!(!h.rt.has_layer_effects_in_chunks());

    // Search narrows list and empty shows empty state
    h.rt.update(|state, _| {
        state.memories.search_edit.text = "clippy".into();
        state.on_memories_search_change();
    });
    h.serve();
    assert!(h.has("memories-row-m1"));
    assert!(!h.has("memories-row-m2"));

    h.rt.update(|state, _| {
        state.memories.search_edit.text = "nonexistent-xyz".into();
        state.on_memories_search_change();
    });
    h.serve();
    assert!(h.has("memories-empty"));

    // Clear search
    h.rt.update(|state, _| {
        state.memories.search_edit.text.clear();
        state.on_memories_search_change();
    });
    h.serve();

    // Create memory
    h.rt.click("memories-add-toggle");
    h.settle();
    assert!(h.has("memories-add-form"));
    h.rt.update(|state, _| {
        state.memories.new_content.text = "Prefer early returns".into();
    });
    h.settle();
    h.rt.click("memories-new-save");
    h.serve();
    assert!(!h.rt.state.memories.adding);
    assert!(h.has("memories-row-m-new-1"));

    // Pin toggle on m2
    h.rt.click("memories-pin-m2");
    h.serve();
    assert_eq!(
        h.rt.state
            .memories
            .memories
            .iter()
            .find(|m| m.id == "m2")
            .unwrap()
            .status,
        MemoryStatus::Pinned
    );

    // Edit m2
    h.rt.click("memories-edit-m2");
    h.settle();
    assert!(h.has("memories-edit-textarea"));
    h.rt.update(|state, _| {
        state.memories.edit_content.text = "Updated workflow note".into();
    });
    h.settle();
    h.rt.click("memories-save-edit-m2");
    h.serve();
    assert_eq!(
        h.rt.state
            .memories
            .memories
            .iter()
            .find(|m| m.id == "m2")
            .unwrap()
            .content,
        "Updated workflow note"
    );

    // Reject m-new-1 (removes from Active+Pinned view)
    h.rt.click("memories-reject-m-new-1");
    h.serve();
    assert!(!h.has("memories-row-m-new-1"));

    // Delete asks first, then deletes
    h.rt.click("memories-delete-m2");
    h.settle();
    assert!(h.has("memories-confirm-delete-m2"));
    assert!(h.has("memories-row-m2"));
    h.rt.click("memories-confirm-delete-m2");
    h.serve();
    assert!(!h.has("memories-row-m2"));
}

#[test]
fn memories_error_states_and_phone_layout() {
    let mut initial = sample_server_state();
    initial.fail_settings_get = Some("settings unavailable".into());
    initial.fail_memories_get = Some("memories unavailable".into());
    let mut h = Harness::new(initial, PHONE, true);
    assert!(h.has("memories-reflection-error"));
    h.rt.update(|state, _| {
        state.set_memories_sub_tab(MemorySubTab::Memories);
    });
    h.settle();
    assert!(h.has("memories-list-error"));
    assert!(!h.rt.has_layer_effects_in_chunks());
}

#[test]
fn memories_virtual_list_with_1000_items_builds_only_screenful() {
    let initial = ServerState {
        memories: (0..1000)
            .map(|i| MemoryRecord {
                id: format!("m-{i:04}"),
                scope: MemoryScope::Global,
                kind: MemoryKind::UserPreference,
                content: format!("Memory preference #{i:04}"),
                confidence: 0.9,
                confirm_count: 1,
                status: MemoryStatus::Active,
                source: MemorySource::Reflection,
                last_confirmed_at: format!("2026-12-{:02}T00:00:00Z", 1 + (i % 28)),
                ..Default::default()
            })
            .collect(),
        ..Default::default()
    };

    let mut h = Harness::new(initial, WIDE, true);
    h.rt.update(|state, _| {
        state.set_memories_sub_tab(MemorySubTab::Memories);
        // Expand Global group so all 1000 rows are in the virtual list.
        state.toggle_memory_group_expanded("global".into());
    });
    h.settle();

    assert!(h.has("memories-virtual-list"));
    let built_rows = (0..1000)
        .filter(|i| h.has(&format!("memories-row-m-{i:04}")))
        .count();
    assert!(
        built_rows > 0 && built_rows <= 30,
        "expected only a screenful of virtual rows to be built, got {built_rows}"
    );
    assert!(!h.has("memories-row-m-0950"));
    assert!(!h.rt.has_layer_effects_in_chunks());

    let ver_before = h.rt.state.memories.list_cache.borrow().version;
    h.settle();
    let ver_after = h.rt.state.memories.list_cache.borrow().version;
    assert_eq!(
        ver_before, ver_after,
        "redraws without data changes must reuse cached virtual rows"
    );
}

#[test]
fn picking_a_chat_or_managed_session_closes_memories_page() {
    let mut h = Harness::new(sample_server_state(), WIDE, true);
    let bot_id = h.rt.state.bots[0].id.clone();
    // Test both initial open and re-selecting the already-selected bot.
    for _ in 0..2 {
        h.rt.update(|state, _| {
            state.open_memories_page();
            assert_eq!(state.active_page, ActivePage::Memories);
            state.select(&bot_id);
        });
        h.serve();
        assert_eq!(h.rt.state.active_page, ActivePage::Chat);
        assert!(h.rt.presented("memories-view").is_none());
    }

    // Managed session also closes Memories page.
    h.rt.update(|state, _| {
        state.overview.store.apply(
            &Want::Sessions,
            Ok(Data::Sessions(vec![Session {
                id: "managed-1".into(),
                title: Some("Managed".into()),
                ..Default::default()
            }])),
        );
        state.open_memories_page();
        state.open_managed("managed-1");
    });
    h.serve();
    assert_eq!(h.rt.state.active_page, ActivePage::Chat);
    assert_eq!(h.rt.state.managed.as_deref(), Some("managed-1"));
}

#[test]
fn server_switch_resets_memories_and_automations_state() {
    let server_a = FakeServer::start(sample_server_state());
    let server_b = FakeServer::start(ServerState::default());
    let (send, _requests) = mpsc::channel();
    let mut state = State::new(server_a.url.clone(), send);
    state.servers = ServerList {
        selected: Some("a".into()),
        servers: vec![
            Server {
                id: "a".into(),
                name: "A".into(),
                base_url: server_a.url.clone(),
                has_token: false,
                remember_token: false,
                extra: Default::default(),
            },
            Server {
                id: "b".into(),
                name: "B".into(),
                base_url: server_b.url.clone(),
                has_token: false,
                remember_token: false,
                extra: Default::default(),
            },
        ],
        extra: Default::default(),
    };
    state.active_server_id = Some("a".into());

    // Populate both Memories and Automations page state including open editors and pending flags.
    state.open_memories_page();
    state.memories.memories = sample_server_state().memories;
    state.memories.adding = true;
    state.memories.new_content.text = "unsaved note".into();
    state.memories.editing_id = Some("m1".into());
    state.memories.saving_edit_id = Some("m1".into());
    state.memories.confirm_delete_id = Some("m2".into());
    state.memories.deleting_id = Some("m2".into());
    state.memories.busy_ids.insert("m1".into());

    state.automations.open = true;
    state.automations.items = vec![Automation {
        id: "auto-1".into(),
        name: "Nightly".into(),
        ..Default::default()
    }];
    auto_actions::navigate(&mut state, AutomationRoute::New { from: None });
    state.automations.deleting = Some(Automation {
        id: "auto-1".into(),
        ..Default::default()
    });

    assert_eq!(state.switch_server("b"), SwitchOutcome::Switched);

    assert_eq!(state.active_page, ActivePage::Chat);
    assert!(state.memories.memories.is_empty());
    assert!(!state.memories.adding);
    assert!(state.memories.new_content.text.is_empty());
    assert!(state.memories.editing_id.is_none());
    assert!(state.memories.saving_edit_id.is_none());
    assert!(state.memories.confirm_delete_id.is_none());
    assert!(state.memories.deleting_id.is_none());
    assert!(state.memories.busy_ids.is_empty());

    assert!(!state.automations.open);
    assert!(state.automations.items.is_empty());
    assert!(state.automations.editor.is_none());
    assert!(state.automations.deleting.is_none());
    assert_eq!(state.automations.route, AutomationRoute::List);
}

#[test]
fn reconnect_refreshes_open_memories_page() {
    let mut h = Harness::new(sample_server_state(), WIDE, true);
    h.rt.update(|state, _| {
        state.set_memories_sub_tab(MemorySubTab::Memories);
    });
    h.settle();
    assert_eq!(h.rt.state.memories.memories.len(), 2);

    h._server.state.lock().unwrap().memories.clear();
    h.rt.update(|state, _| {
        state.live(Incoming::Down);
        state.live(Incoming::Up);
    });
    h.serve();
    assert!(h.rt.state.memories.memories.is_empty());
}

#[test]
fn mark_read_is_skipped_under_memories_and_automations_pages() {
    let mut h = Harness::new(sample_server_state(), WIDE, true);
    let bot_id = h.rt.state.bots[0].id.clone();
    let session_id = h.rt.state.bots[0].session_id.clone();

    // Select bot, then open Memories page while bot becomes unread.
    h.rt.update(|state, _| {
        state.select(&bot_id);
        state.marks_read = true;
        state.focused = true;
        state.bots[0].unread = true;
        state.open_memories_page();
        // Incoming message while hidden behind Memories page must not mark read.
        state.live(Incoming::Messages(vec![ServerMessage::Event(
            Event::MessageAdded {
                session_id: session_id.clone(),
                message_id: "msg-1".into(),
                role: "assistant".into(),
                content: "hi".into(),
            },
        )]));
        state.set_focused(true);
    });
    h.settle();
    assert!(h.rt.state.bots[0].unread);
    assert!(
        !h.requests
            .try_iter()
            .any(|r| matches!(r, Request::MarkRead { .. }))
    );

    // Same under Automations page.
    h.rt.update(|state, _| {
        state.close_memories_page();
    });
    let _ = h.requests.try_iter().count();
    h.rt.update(|state, _| {
        state.bots[0].unread = true;
        open_automations_page(state);
        state.set_focused(true);
    });
    h.settle();
    assert!(h.rt.state.bots[0].unread);
    assert!(
        !h.requests
            .try_iter()
            .any(|r| matches!(r, Request::MarkRead { .. }))
    );

    // Closing the page marks the revealed chat read.
    h.rt.update(|state, _| {
        state.close_automations_page();
    });
    h.settle();
    assert!(!h.rt.state.bots[0].unread);
    assert!(
        h.requests
            .try_iter()
            .any(|r| matches!(r, Request::MarkRead { .. }))
    );
}

#[test]
fn late_save_or_delete_reply_does_not_close_other_editor() {
    let mut h = Harness::new(sample_server_state(), WIDE, true);
    h.rt.update(|state, _| {
        state.set_memories_sub_tab(MemorySubTab::Memories);
        // Start deleting m1, then switch to editing m2 before the delete reply lands.
        state.ask_delete_memory("m1".into());
        state.confirm_delete_memory("m1".into());
        state.start_edit_memory("m2".into(), "Keep unit tests".into());
    });
    h.serve();
    assert!(
        !h.rt.state.memories.memories.iter().any(|m| m.id == "m1"),
        "m1 should be deleted"
    );
    assert_eq!(
        h.rt.state.memories.editing_id.as_deref(),
        Some("m2"),
        "m2 editor must remain open after m1 delete finishes"
    );

    // Start saving m2, cancel and open add-memory form before save reply lands.
    h.rt.update(|state, _| {
        state.memories.edit_content.text = "Edited m2".into();
        state.save_edit_memory("m2".into());
        state.cancel_edit_memory();
        state.toggle_add_memory();
        state.memories.new_content.text = "In-progress new memory".into();
    });
    h.serve();
    assert!(h.rt.state.memories.adding);
    assert_eq!(
        h.rt.state.memories.new_content.text,
        "In-progress new memory"
    );
}
