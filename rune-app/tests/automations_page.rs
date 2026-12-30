//! Integration tests for the main-area Automations page against a fixture HTTP server:
//! list, empty, detail+runs, create, edit, toggle, run now, delete asks then deletes, error states.

use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::{Arc, Mutex, mpsc};
use std::thread;

use mahcode_app::loader;
use mahcode_app::model::api::Client;

use mahcode_app::model::overview::types::Automation;
use mahcode_app::model::settings::types::StampedCommand;
use mahcode_app::model::socket::Incoming;
use mahcode_app::model::source::Source;
use mahcode_app::model::wire::{Event, ServerMessage};
use mahcode_app::ui::automations::{AutomationRoute, actions, open_automations_page};
use mahcode_app::ui::preferences;
use mahcode_app::ui::{self, Request, State};
use rune::{App, AppSpec, Env, Ime, Key, Runtime};
use serde_json::{Value, json};

const WIDE: (f32, f32) = (1200.0, 800.0);

#[derive(Default)]
struct ServerState {
    automations: Vec<Value>,
    runs: Vec<Value>,
    projects: Vec<Value>,
    list_status: Option<u16>,
    requests: Vec<(String, String, Value)>,
}

struct FixtureServer {
    base_url: String,
    state: Arc<Mutex<ServerState>>,
}

impl FixtureServer {
    fn start(initial: ServerState) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let state = Arc::new(Mutex::new(initial));
        let st = Arc::clone(&state);
        thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let st = Arc::clone(&st);
                thread::spawn(move || handle_conn(stream, st));
            }
        });
        Self {
            base_url: format!("http://{addr}"),
            state,
        }
    }
}

fn handle_conn(mut stream: std::net::TcpStream, state: Arc<Mutex<ServerState>>) {
    let mut data = Vec::new();
    let mut buf = [0u8; 8192];
    let header_end = loop {
        let n = match stream.read(&mut buf) {
            Ok(0) | Err(_) => return,
            Ok(n) => n,
        };
        data.extend_from_slice(&buf[..n]);
        if let Some(pos) = data.windows(4).position(|w| w == b"\r\n\r\n") {
            break pos + 4;
        }
    };
    let headers = String::from_utf8_lossy(&data[..header_end]).to_string();
    let content_len: usize = headers
        .lines()
        .find_map(|l| {
            let (k, v) = l.split_once(':')?;
            k.trim()
                .eq_ignore_ascii_case("content-length")
                .then(|| v.trim().parse().ok())
                .flatten()
        })
        .unwrap_or(0);
    while data.len() < header_end + content_len {
        let n = match stream.read(&mut buf) {
            Ok(0) | Err(_) => break,
            Ok(n) => n,
        };
        data.extend_from_slice(&buf[..n]);
    }
    let first = headers.lines().next().unwrap_or("");
    let mut parts = first.split_whitespace();
    let method = parts.next().unwrap_or("GET").to_owned();
    let path = parts.next().unwrap_or("/").to_owned();
    let body_str = String::from_utf8_lossy(&data[header_end..]);
    let body_json: Value = serde_json::from_str(&body_str).unwrap_or(Value::Null);

    let (status, resp_body) = {
        let mut st = state.lock().unwrap();
        st.requests
            .push((method.clone(), path.clone(), body_json.clone()));
        route(&mut st, &method, &path, &body_json)
    };

    let reason = match status {
        200 => "OK",
        201 => "Created",
        204 => "No Content",
        404 => "Not Found",
        405 => "Method Not Allowed",
        _ => "Internal Server Error",
    };
    let resp = format!(
        "HTTP/1.1 {status} {reason}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
        resp_body.len(),
        resp_body
    );
    let _ = stream.write_all(resp.as_bytes());
}

fn route(st: &mut ServerState, method: &str, path: &str, body: &Value) -> (u16, String) {
    let clean_path = path.split('?').next().unwrap_or(path);
    match (method, clean_path) {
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
        ("GET", "/api/models") => (200, json!({"models": []}).to_string()),
        ("GET", "/api/projects") => (200, Value::Array(st.projects.clone()).to_string()),
        ("GET", "/api/automations") => {
            if let Some(code) = st.list_status {
                return (
                    code,
                    json!({"error": "failed", "message": "server error"}).to_string(),
                );
            }
            (200, json!({"automations": st.automations}).to_string())
        }
        ("POST", "/api/automations") => {
            let mut created = body.clone();
            created["id"] = json!("a-new");
            created["project_name"] = json!("mahcode");
            created["schedule_description"] = json!("Weekdays at 09:00");
            created["next_run_at"] = json!("2027-01-04T09:00:00Z");
            st.automations.insert(0, created.clone());
            (201, created.to_string())
        }
        ("POST", "/api/automations/preview") => (
            200,
            json!({
                "valid": true,
                "error": null,
                "description": "Weekdays at 09:00",
                "next_runs": ["2027-01-04T09:00:00Z"]
            })
            .to_string(),
        ),
        ("PATCH", p) if p.starts_with("/api/automations/") => {
            let id = p.trim_start_matches("/api/automations/");
            if let Some(item) = st.automations.iter_mut().find(|a| a["id"] == id) {
                if let Some(obj) = body.as_object() {
                    for (k, v) in obj {
                        item[k] = v.clone();
                    }
                }
                return (200, item.clone().to_string());
            }
            (404, json!({"message": "not found"}).to_string())
        }
        ("DELETE", p) if p.starts_with("/api/automations/") => {
            let id = p.trim_start_matches("/api/automations/");
            st.automations.retain(|a| a["id"] != id);
            (204, String::new())
        }
        ("POST", p) if p.starts_with("/api/automations/") && p.ends_with("/run") => {
            let id = p
                .trim_start_matches("/api/automations/")
                .trim_end_matches("/run");
            let run = json!({
                "id": "r-now",
                "automation_id": id,
                "session_id": "s-now",
                "trigger": "manual",
                "scheduled_for": "2027-01-01T10:00:00Z",
                "started_at": "2027-01-01T10:00:00Z",
                "finished_at": null,
                "status": "running",
                "error": null
            });
            st.runs.insert(0, run.clone());
            (200, json!({ "run": run }).to_string())
        }
        ("GET", p) if p.starts_with("/api/automations/") && p.ends_with("/runs") => {
            (200, json!({ "runs": st.runs }).to_string())
        }
        _ => (404, "{}".to_owned()),
    }
}

struct Harness {
    rt: Runtime<State>,
    requests: mpsc::Receiver<Request>,
    pref_rx: mpsc::Receiver<StampedCommand>,
    source: Source,
    server: FixtureServer,
}

impl Harness {
    fn new(initial: ServerState) -> Self {
        let server = FixtureServer::start(initial);
        let source = Source::Daemon(Client::new(&server.base_url));
        let (send, requests) = mpsc::channel();
        let (pref_tx, pref_rx) = mpsc::channel();
        let mut state = State::new(source.name(), send);
        state.preferences.connect(pref_tx);
        state.retry();
        loader::serve_pending(&mut state, &requests, &source);
        open_automations_page(&mut state);

        let mut spec = AppSpec::without_init("test", WIDE, ui::view);
        spec.poll = Some(ui::poll);
        let rt = App::new(spec)
            .init(move || state)
            .headless_runtime(WIDE, Env::new(true, 1.0));
        let mut h = Self {
            rt,
            requests,
            pref_rx,
            source,
            server,
        };
        h.serve();
        assert!(
            h.rt.state.bots_loaded,
            "bots_loaded=false, bots_error={:?}",
            h.rt.state.bots_error
        );
        assert_eq!(
            h.rt.state.active_page,
            mahcode_app::ui::ActivePage::Automations
        );
        h
    }

    fn settle(&mut self) {
        for _ in 0..8 {
            self.rt.frame(1.0 / 60.0);
        }
    }

    fn serve(&mut self) {
        for _ in 0..3 {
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

    fn click(&mut self, key: &str) {
        self.rt.click(key);
        self.serve();
    }
}

fn sample_automations() -> Vec<Value> {
    vec![
        json!({
            "id": "a1",
            "name": "Morning triage",
            "project_id": "p1",
            "project_name": "mahcode",
            "prompt": "Summarize new issues.",
            "schedule": { "type": "cron", "expr": "0 9 * * 1-5", "timezone": "UTC" },
            "schedule_description": "Weekdays at 09:00",
            "enabled": true,
            "overlap": "skip",
            "catch_up": "skip",
            "next_run_at": "2027-01-04T09:00:00Z",
            "last_run": {
                "id": "r1",
                "automation_id": "a1",
                "session_id": "s-run1",
                "trigger": "schedule",
                "scheduled_for": "2026-12-29T09:00:00Z",
                "started_at": "2026-12-29T09:00:00Z",
                "finished_at": "2026-12-29T09:00:42Z",
                "status": "succeeded",
                "error": null
            }
        }),
        json!({
            "id": "a2",
            "name": "Nightly cleanup",
            "project_id": "p2",
            "project_name": "docs",
            "prompt": "Check broken links.",
            "schedule": { "type": "interval", "every_seconds": 3600 },
            "schedule_description": "Every hour",
            "enabled": false,
            "overlap": "skip",
            "catch_up": "skip"
        }),
    ]
}

fn sample_projects() -> Vec<Value> {
    vec![
        json!({ "id": "p1", "name": "mahcode", "path": "/repo/mahcode" }),
        json!({ "id": "p2", "name": "docs", "path": "/repo/docs" }),
    ]
}

#[test]
fn list_groups_stats_project_filter_and_intro() {
    let h_state = ServerState {
        automations: sample_automations(),
        projects: sample_projects(),
        ..Default::default()
    };
    let mut h = Harness::new(h_state);
    assert!(h.rt.presented("auto-stats").is_some());
    assert!(h.rt.presented("auto-project-filter").is_some());
    assert!(h.rt.presented("auto-group-Active").is_some());
    assert!(h.rt.presented("auto-group-Paused").is_some());
    assert!(h.rt.presented("auto-how-it-works").is_none());

    h.click("auto-intro-toggle");
    assert!(h.rt.presented("auto-how-it-works").is_some());

    h.click("auto-filter-p1");
    assert!(h.rt.presented("auto-row-a1").is_some());
    assert!(h.rt.presented("auto-row-a2").is_none());
    assert!(!h.rt.has_layer_effects_in_chunks());
}

#[test]
fn empty_state_renders_and_opens_editor() {
    let mut h = Harness::new(ServerState {
        projects: sample_projects(),
        ..Default::default()
    });
    assert!(h.rt.presented("auto-empty").is_some());
    h.click("auto-empty-new-btn");
    assert!(h.rt.presented("auto-editor-page").is_some());
}

#[test]
fn detail_shows_runs_and_run_now_creates_run() {
    let mut h = Harness::new(ServerState {
        automations: sample_automations(),
        projects: sample_projects(),
        runs: vec![json!({
            "id": "r1",
            "automation_id": "a1",
            "session_id": "s-run1",
            "trigger": "schedule",
            "scheduled_for": "2026-12-29T09:00:00Z",
            "started_at": "2026-12-29T09:00:00Z",
            "finished_at": "2026-12-29T09:00:42Z",
            "status": "succeeded",
            "error": null
        })],
        ..Default::default()
    });
    h.click("auto-row-open-a1");
    assert!(h.rt.presented("auto-detail-page-a1").is_some());
    assert!(h.rt.presented("auto-run-r1").is_some());

    h.click("auto-detail-run");
    assert!(h.rt.presented("auto-run-r-now").is_some());
    let reqs = &h.server.state.lock().unwrap().requests;
    assert!(
        reqs.iter()
            .any(|(m, p, _)| m == "POST" && p == "/api/automations/a1/run")
    );
}

#[test]
fn create_and_edit_automation() {
    let mut h = Harness::new(ServerState {
        projects: vec![json!({ "id": "p1", "name": "mahcode", "path": "/repo/mahcode" })],
        ..Default::default()
    });
    h.click("auto-empty-new-btn");
    h.click("auto-ed-name");
    h.rt.ime(Ime::Commit("CI Watcher".into()));
    h.serve();
    h.click("auto-ed-prompt");
    h.rt.ime(Ime::Commit("Check CI failures.".into()));
    h.serve();
    h.click("auto-ed-save");

    assert!(h.rt.presented("auto-detail-page-a-new").is_some());
    h.click("auto-detail-edit");
    assert!(h.rt.presented("auto-editor-page").is_some());
    h.click("auto-ed-name");
    h.rt.ime(Ime::Commit(" v2".into()));
    h.serve();
    h.click("auto-ed-save");
    assert!(h.rt.presented("auto-detail-page-a-new").is_some());

    let reqs = &h.server.state.lock().unwrap().requests;
    assert!(
        reqs.iter()
            .any(|(m, p, _)| m == "POST" && p == "/api/automations")
    );
    assert!(
        reqs.iter()
            .any(|(m, p, _)| m == "PATCH" && p == "/api/automations/a-new")
    );
}

#[test]
fn toggle_and_delete_asks_first() {
    let mut h = Harness::new(ServerState {
        automations: sample_automations(),
        projects: sample_projects(),
        ..Default::default()
    });
    h.click("auto-toggle-a1");
    {
        let a1: &Automation = h.rt.state.automations.find("a1").unwrap();
        assert!(!a1.enabled);
    }

    h.click("auto-menu-btn-a1");
    assert!(h.rt.presented("auto-action-menu").is_some());
    h.click("auto-menu-del");
    assert!(h.rt.presented("auto-del-dialog").is_some());

    h.key(Key::Escape);
    h.serve();
    assert!(h.rt.state.automations.find("a1").is_some());

    h.click("auto-menu-btn-a1");
    h.click("auto-menu-del");
    h.click("auto-del-confirm");
    assert!(h.rt.state.automations.find("a1").is_none());
}

impl Harness {
    fn key(&mut self, key: Key) {
        self.rt.key(key.into());
        self.serve();
    }
}

#[test]
fn error_and_unsupported_states() {
    let h_err = Harness::new(ServerState {
        list_status: Some(500),
        ..Default::default()
    });
    assert!(h_err.rt.presented("auto-load-error").is_some());
    assert!(h_err.rt.presented("auto-retry-btn").is_some());

    let h_unsup = Harness::new(ServerState {
        list_status: Some(404),
        ..Default::default()
    });
    assert!(h_unsup.rt.presented("auto-unsupported").is_some());
}

fn with_samples() -> Harness {
    Harness::new(ServerState {
        automations: sample_automations(),
        projects: sample_projects(),
        ..Default::default()
    })
}

#[test]
fn picking_a_chat_leaves_the_page() {
    let mut h = with_samples();
    let bot = h.rt.state.bots[0].id.clone();
    // Also when it is the bot that was open before.
    for _ in 0..2 {
        h.rt.update(|state, _| {
            open_automations_page(state);
            state.select(&bot);
        });
        h.serve();
        assert_eq!(h.rt.state.active_page, mahcode_app::ui::ActivePage::Chat);
        assert!(h.rt.presented("auto-header").is_none());
    }
}

#[test]
fn a_change_on_the_daemon_shows_up() {
    let mut h = with_samples();
    h.server.state.lock().unwrap().automations.clear();
    h.rt.update(|state, _| {
        state.live(Incoming::Messages(vec![ServerMessage::Event(
            Event::AutomationUpdated {},
        )]));
    });
    h.serve();
    assert!(h.rt.state.automations.items.is_empty());
}

#[test]
fn deleting_one_automation_keeps_the_editor_of_another() {
    let mut h = with_samples();
    h.rt.update(|state, _| {
        let a1 = state.automations.find("a1").cloned().unwrap();
        actions::ask_delete(state, a1);
        actions::confirm_delete(state);
        actions::navigate(state, AutomationRoute::Edit { id: "a2".into() });
    });
    h.serve();
    assert!(h.rt.state.automations.find("a1").is_none());
    assert!(h.rt.state.automations.editor.is_some());
}
