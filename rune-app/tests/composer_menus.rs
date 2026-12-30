//! Integration tests for composer slash commands, `@` mentions, and prompt history
//! (PARITY items 12, 13, 14).

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::thread;
use std::time::Duration;

use mahcode_app::loader;
use mahcode_app::model::overview::types::Session;
use mahcode_app::model::servers::{Server, ServerList};
use mahcode_app::model::sidebar::api::{Data, Want};
use mahcode_app::model::sidebar::types::{Project, Workspace, WorkspaceKind};
use mahcode_app::model::source::Source;
use mahcode_app::model::wire::Command;
use mahcode_app::ui::{self, ActivePage, State};
use rune::{App, AppSpec, Env, Ime, Key, KeyEvent, Mods, Runtime};
use serde_json::json;

struct FixtureServer {
    addr: String,
    stop: Arc<AtomicBool>,
    requests: Arc<Mutex<Vec<String>>>,
    skills_response: Arc<Mutex<(u16, String)>>,
    agents_response: Arc<Mutex<(u16, String)>>,
    files_response: Arc<Mutex<(u16, String)>>,
    delay_skills_ms: Arc<Mutex<u64>>,
    join: Option<thread::JoinHandle<()>>,
}

impl FixtureServer {
    fn start() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind fixture server");
        listener
            .set_nonblocking(true)
            .expect("nonblocking fixture server");
        let addr = format!("http://{}", listener.local_addr().unwrap());
        let stop = Arc::new(AtomicBool::new(false));
        let requests = Arc::new(Mutex::new(Vec::new()));
        let skills_response = Arc::new(Mutex::new((
            200,
            json!([
                {"name": "code-review", "description": "Review code", "source": "builtin"},
                {"name": "rust-verify", "description": "Verify rust", "source": "project"}
            ])
            .to_string(),
        )));
        let agents_response = Arc::new(Mutex::new((
            200,
            json!([
                {"name": "planner", "description": "Plans work", "source": "user"}
            ])
            .to_string(),
        )));
        let files_response = Arc::new(Mutex::new((
            200,
            json!([
                {"path": "src/main.rs", "kind": "file"},
                {"path": "src/my file.ts", "kind": "file"},
                {"path": "src", "kind": "dir"}
            ])
            .to_string(),
        )));
        let delay_skills_ms = Arc::new(Mutex::new(0));

        let stop_c = Arc::clone(&stop);
        let req_c = Arc::clone(&requests);
        let skills_c = Arc::clone(&skills_response);
        let agents_c = Arc::clone(&agents_response);
        let files_c = Arc::clone(&files_response);
        let delay_c = Arc::clone(&delay_skills_ms);

        let join = thread::spawn(move || {
            while !stop_c.load(Ordering::Relaxed) {
                match listener.accept() {
                    Ok((mut stream, _)) => {
                        let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
                        let _ = stream.set_write_timeout(Some(Duration::from_secs(2)));
                        handle_conn(
                            &mut stream,
                            &req_c,
                            &skills_c,
                            &agents_c,
                            &files_c,
                            &delay_c,
                        );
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
            requests,
            skills_response,
            agents_response,
            files_response,
            delay_skills_ms,
            join: Some(join),
        }
    }

    fn recorded(&self) -> Vec<String> {
        self.requests.lock().unwrap().clone()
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

fn read_http_request(stream: &mut TcpStream) -> Option<(String, String)> {
    let mut buf = Vec::new();
    let mut chunk = [0u8; 1024];
    let header_end = loop {
        let n = stream.read(&mut chunk).ok()?;
        if n == 0 {
            return None;
        }
        buf.extend_from_slice(&chunk[..n]);
        if let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
            break pos + 4;
        }
    };
    let head = String::from_utf8_lossy(&buf[..header_end]).to_string();
    let content_len = head
        .lines()
        .find_map(|line| {
            let (k, v) = line.split_once(':')?;
            k.eq_ignore_ascii_case("content-length")
                .then(|| v.trim().parse::<usize>().ok())
                .flatten()
        })
        .unwrap_or(0);
    while buf.len() < header_end + content_len {
        let n = stream.read(&mut chunk).ok()?;
        if n == 0 {
            break;
        }
        buf.extend_from_slice(&chunk[..n]);
    }
    let first_line = head.lines().next().unwrap_or("");
    let mut parts = first_line.split_whitespace();
    let method = parts.next().unwrap_or("").to_owned();
    let path = parts.next().unwrap_or("").to_owned();
    Some((method, path))
}

fn handle_conn(
    stream: &mut TcpStream,
    requests: &Mutex<Vec<String>>,
    skills_resp: &Mutex<(u16, String)>,
    agents_resp: &Mutex<(u16, String)>,
    files_resp: &Mutex<(u16, String)>,
    delay_skills_ms: &Mutex<u64>,
) {
    let Some((method, path)) = read_http_request(stream) else {
        return;
    };
    requests.lock().unwrap().push(format!("{method} {path}"));

    let (status, body) = if path.starts_with("/api/bots") {
        (
            200,
            json!([
                {
                    "id": "b1",
                    "session_id": "s1",
                    "name": "Builder",
                    "description": "Writes code",
                    "icon": "avatar:201",
                    "status": "idle",
                    "details": { "project_id": "p1" }
                },
                {
                    "id": "b2",
                    "session_id": "s2",
                    "name": "Reviewer",
                    "description": "Reviews code",
                    "icon": "avatar:202",
                    "status": "idle",
                    "details": { "project_id": "p1" }
                }
            ])
            .to_string(),
        )
    } else if path == "/api/models" {
        (
            200,
            json!([
                {"id": "acme/swift", "name": "Swift", "provider": "acme"},
                {"id": "acme/deep", "name": "Deep", "provider": "acme"}
            ])
            .to_string(),
        )
    } else if path == "/api/models/refresh" && method == "POST" {
        (200, "{}".to_owned())
    } else if path == "/api/models/favorites" || path == "/api/models/engines" {
        (200, "[]".to_owned())
    } else if path == "/api/overview" {
        (
            200,
            json!({
                "projects": [{"id": "p1", "name": "Proj", "path": "/tmp/proj"}],
                "workspaces": [{"id": "w1", "project_id": "p1", "name": "main", "path": "/tmp/proj", "kind": "primary"}],
                "sessions": [
                    {"id": "s1", "project_id": "p1", "workspace_id": "w1", "title": "Builder", "agent": "Code", "status": "idle", "created_at": "2026-01-01T00:00:00Z"},
                    {"id": "s2", "project_id": "p1", "workspace_id": "w1", "title": "Reviewer", "agent": "Code", "status": "idle", "created_at": "2026-01-01T00:00:00Z"},
                    {"id": "worker-1", "project_id": "p1", "workspace_id": "w1", "title": "Worker", "agent": "Code", "status": "idle", "created_at": "2026-01-01T00:00:00Z"}
                ]
            })
            .to_string(),
        )
    } else if path.starts_with("/api/skills") {
        let delay = *delay_skills_ms.lock().unwrap();
        if delay > 0 {
            thread::sleep(Duration::from_millis(delay));
        }
        skills_resp.lock().unwrap().clone()
    } else if path.starts_with("/api/agents") {
        agents_resp.lock().unwrap().clone()
    } else if path.starts_with("/api/workspaces/") && path.contains("/files") {
        files_resp.lock().unwrap().clone()
    } else if path.starts_with("/api/sessions/") && method == "PATCH" {
        (200, "{}".to_owned())
    } else if path.starts_with("/api/sessions/") && path.contains("/messages") {
        (200, json!({"messages": [], "has_more": false}).to_string())
    } else {
        (200, "{}".to_owned())
    };

    let reason = if status == 200 { "OK" } else { "Error" };
    let resp = format!(
        "HTTP/1.1 {status} {reason}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    let _ = stream.write_all(resp.as_bytes());
}

struct Harness {
    rt: Runtime<State>,
    requests: mpsc::Receiver<ui::Request>,
    source: Source,
    sent_commands: Arc<Mutex<Vec<Command>>>,
    _server: FixtureServer,
}

impl Harness {
    fn new(width: f32, height: f32) -> Self {
        let server = FixtureServer::start();
        let source = Source::Daemon(mahcode_app::model::api::Client::new(&server.addr));
        let (tx, requests) = mpsc::channel();
        let sent_commands = Arc::new(Mutex::new(Vec::new()));
        let cmd_c = Arc::clone(&sent_commands);

        let mut state = State::new("Fixture".to_owned(), tx);
        state.online = true;
        state.link = Some(Box::new(move |cmd| {
            cmd_c.lock().unwrap().push(cmd);
        }));
        state.retry();
        loader::serve_pending(&mut state, &requests, &source);
        state.apply_sidebar(
            &Want::Projects,
            Ok(Data::Projects(vec![Project {
                id: "p1".to_owned(),
                name: "Proj".to_owned(),
                path: "/tmp/proj".to_owned(),
                ..Default::default()
            }])),
        );
        state.apply_sidebar(
            &Want::Workspaces("p1".to_owned()),
            Ok(Data::Workspaces(vec![Workspace {
                id: "w1".to_owned(),
                project_id: "p1".to_owned(),
                name: "main".to_owned(),
                path: "/tmp/proj".to_owned(),
                kind: WorkspaceKind::Primary,
                ..Default::default()
            }])),
        );
        state.apply_sidebar(
            &Want::Sessions,
            Ok(Data::Sessions(vec![
                Session {
                    id: "s1".to_owned(),
                    project_id: "p1".to_owned(),
                    workspace_id: Some("w1".to_owned()),
                    title: Some("Builder".to_owned()),
                    ..Default::default()
                },
                Session {
                    id: "s2".to_owned(),
                    project_id: "p1".to_owned(),
                    workspace_id: Some("w1".to_owned()),
                    title: Some("Reviewer".to_owned()),
                    ..Default::default()
                },
                Session {
                    id: "worker-1".to_owned(),
                    project_id: "p1".to_owned(),
                    workspace_id: Some("w1".to_owned()),
                    title: Some("Worker".to_owned()),
                    ..Default::default()
                },
            ])),
        );
        state.select("b1");
        loader::serve_pending(&mut state, &requests, &source);

        let mut spec = AppSpec::without_init("test", (width, height), ui::view);
        spec.poll = Some(ui::poll);
        let mut rt = App::new(spec)
            .init(move || state)
            .headless_runtime((width, height), Env::new(true, 1.0));
        rt.frame(1.0 / 60.0);
        sent_commands.lock().unwrap().clear();

        Self {
            rt,
            requests,
            source,
            sent_commands,
            _server: server,
        }
    }

    fn serve(&mut self) {
        let rt = &mut self.rt;
        let reqs = &self.requests;
        let src = &self.source;
        rt.update(|s, _| {
            loader::serve_pending(s, reqs, src);
        });
        rt.frame(1.0 / 60.0);
    }

    fn focus_draft(&mut self) {
        if let Some((r, _)) = self.rt.presented("draft") {
            let cx = r[0] + 20.0;
            let cy = r[1] + 15.0;
            self.rt.pointer_move(cx, cy);
            self.rt.pointer_down(cx, cy);
            self.rt.pointer_up(cx, cy);
            self.rt.frame(1.0 / 60.0);
        }
    }

    fn settle(&mut self) {
        for _ in 0..20 {
            self.rt.frame(1.0 / 60.0);
        }
    }

    fn type_text(&mut self, text: &str) {
        self.rt.ime(Ime::Commit(text.to_owned()));
        self.settle();
    }

    fn press(&mut self, key: Key) {
        self.rt.key(KeyEvent {
            key,
            mods: Mods::default(),
        });
        self.settle();
    }

    fn shows(&self, key: &str) -> bool {
        self.rt.presented(key).is_some()
    }

    fn commands(&self) -> Vec<Command> {
        self.sent_commands.lock().unwrap().clone()
    }
}

#[test]
fn slash_menu_opens_filters_navigates_and_runs_commands() {
    let mut h = Harness::new(1200.0, 900.0);
    h.focus_draft();

    // Typing `/` opens the menu without moving composer-box
    let before_box = h.rt.presented("composer-box").unwrap().0;
    h.type_text("/");
    assert!(h.shows("composer-menu"));
    assert!(h.shows("slash-model"));
    assert_eq!(h.rt.presented("composer-box").unwrap().0, before_box);

    // Filter `/re` -> /rename, /refresh-models
    h.type_text("re");
    assert!(h.shows("slash-rename"));
    assert!(h.shows("slash-refresh-models"));
    assert!(!h.shows("slash-model"));

    // Escape closes and clears draft
    h.press(Key::Escape);
    assert!(!h.shows("composer-menu"));
    assert_eq!(h.rt.state.draft.text, "");

    // Enter with menu open executes /model (opens picker) and never sends to model
    h.type_text("/mo");
    h.press(Key::Enter);
    assert!(h.rt.state.picker.open);
    assert!(h.commands().is_empty());
    h.rt.update(|s, _| s.picker.open = false);
    h.rt.frame(1.0 / 60.0);

    // Tab completes /wat -> /watchdog, Enter prefills "/watchdog "
    h.type_text("/wat");
    h.press(Key::Tab);
    assert_eq!(h.rt.state.draft.text, "/watchdog");
    h.press(Key::Enter);
    assert_eq!(h.rt.state.draft.text, "/watchdog ");
    assert!(h.commands().is_empty());

    // Submit `/watchdog` without arg -> usage toast, keeps text
    h.press(Key::Enter);
    assert_eq!(h.rt.state.draft.text, "/watchdog ");
    assert!(
        h.rt.state
            .toast
            .as_ref()
            .unwrap()
            .message
            .contains("Usage: /watchdog on|off")
    );

    // Submit `/watchdog on` -> sends SetWatchdogEnabled(true)
    h.type_text("on");
    h.press(Key::Enter);
    assert_eq!(h.rt.state.draft.text, "");
    assert!(h.commands().iter().any(|c| matches!(
        c,
        Command::SetWatchdogEnabled { session_id, enabled: true } if session_id == "s1"
    )));

    // `/compact` -> sends Compact
    h.type_text("/compact");
    h.press(Key::Enter);
    assert!(h.commands().iter().any(|c| matches!(
        c,
        Command::Compact { session_id, .. } if session_id == "s1"
    )));

    // `/refresh-models` -> calls POST /api/models/refresh
    h.type_text("/refresh-models");
    h.press(Key::Enter);
    h.serve();
    assert!(
        h._server
            .recorded()
            .iter()
            .any(|r| r == "POST /api/models/refresh")
    );
    assert!(
        h.rt.state
            .toast
            .as_ref()
            .unwrap()
            .message
            .contains("Model providers refreshed")
    );

    // `/rename` -> opens rename dialog
    h.type_text("/rename");
    h.press(Key::Enter);
    assert!(h.shows("rename-session-dialog"));
    h.rt.update(|s, tx| s.close_session_dialog(tx, false));
    h.rt.frame(1.0 / 60.0);

    // `/delete` -> opens delete confirmation dialog (never deletes without asking)
    h.type_text("/delete");
    h.press(Key::Enter);
    assert!(h.shows("delete-session-dialog"));
    h.rt.update(|s, tx| s.close_session_dialog(tx, false));
    h.rt.frame(1.0 / 60.0);

    // `/new` -> opens new-session draft page
    h.type_text("/new");
    h.press(Key::Enter);
    assert_eq!(h.rt.state.active_page, ActivePage::NewSession);
    h.rt.update(|s, _| s.close_draft());
    h.rt.frame(1.0 / 60.0);

    // Unknown command `/frobnicate` -> keeps text, never sends to model
    let cmds_before = h.commands().len();
    h.type_text("/frobnicate");
    h.press(Key::Enter);
    assert_eq!(h.rt.state.draft.text, "/frobnicate");
    assert_eq!(h.commands().len(), cmds_before);
    assert!(
        h.rt.state
            .toast
            .as_ref()
            .unwrap()
            .message
            .contains("Unknown command")
    );

    // Path `/Users/me/file.rs` -> sent as a normal message
    h.rt.update(|s, _| s.draft.clear());
    h.type_text("/Users/me/file.rs");
    h.press(Key::Enter);
    assert!(h.commands().iter().any(|c| matches!(
        c,
        Command::SendMessage { content, .. } if content == "/Users/me/file.rs"
    )));
}

#[test]
fn mentions_load_skills_agents_files_handle_errors_and_late_replies() {
    let mut h = Harness::new(1200.0, 900.0);
    h.focus_draft();

    // Email address opens nothing
    h.type_text("mail a@b.com");
    assert!(!h.shows("composer-menu"));
    h.rt.update(|s, _| s.draft.clear());
    h.rt.frame(1.0 / 60.0);

    // `@` opens mention menu and loads skills & agents
    h.type_text("@");
    assert!(h.shows("composer-menu"));
    h.serve();
    assert!(h.shows("mention-skill-code-review"));
    assert!(h.shows("mention-agent-planner"));

    // ArrowDown + Enter inserts `@rust-verify ` (or next item)
    h.type_text("rvfy");
    h.press(Key::Enter);
    assert_eq!(h.rt.state.draft.text, "@rust-verify ");

    // File search after debounce (120ms)
    *h._server.files_response.lock().unwrap() = (
        200,
        json!([
            {"path": "src/main.rs", "kind": "file"},
            {"path": "src/my file.ts", "kind": "file"},
            {"path": "src", "kind": "dir"}
        ])
        .to_string(),
    );
    h.type_text("@src/ma");
    h.rt.frame(0.15);
    h.serve();
    assert!(h.shows("mention-file-src/main.rs"));
    assert!(h.shows("mention-dir-src"));

    // Selecting dir inserts `@src/` with no trailing space
    h.press(Key::Down);
    h.press(Key::Down);
    h.press(Key::Enter);
    assert_eq!(h.rt.state.draft.text, "@rust-verify @src/");

    // Server error shows in menu instead of empty list
    h.press(Key::Escape);
    h.rt.update(|s, _| s.draft.clear());
    *h._server.skills_response.lock().unwrap() = (500, r#"{"error":"boom"}"#.to_owned());
    *h._server.agents_response.lock().unwrap() = (500, r#"{"error":"boom"}"#.to_owned());
    h.type_text("@");
    h.serve();
    assert!(h.shows("composer-menu"));

    // Chat switch while a list is loading drops late reply and closes menu
    h.press(Key::Escape);
    h.rt.update(|s, _| s.draft.clear());
    h.type_text(" ");
    *h._server.delay_skills_ms.lock().unwrap() = 80;
    h.type_text("@");
    assert!(h.shows("composer-menu"));
    h.rt.update(|s, _| {
        s.select("b2");
    });
    h.settle();
    assert!(!h.shows("composer-menu"));
    thread::sleep(Duration::from_millis(120));
    h.serve();
    assert!(!h.shows("composer-menu"));
}

#[test]
fn prompt_history_arrows_draft_page_worker_session_and_server_switch() {
    let mut h = Harness::new(1200.0, 900.0);
    h.focus_draft();

    // Send two messages in s1
    h.type_text("first");
    h.press(Key::Enter);
    h.type_text("second");
    h.press(Key::Enter);

    // Type unsent draft, move caret to start, ArrowUp -> second -> first, ArrowDown -> second -> wip
    h.type_text("wip");
    h.rt.update(|s, _| s.draft.set_caret(0));
    h.press(Key::Up);
    assert_eq!(h.rt.state.draft.text, "second");
    h.press(Key::Up);
    assert_eq!(h.rt.state.draft.text, "first");
    h.press(Key::Down);
    assert_eq!(h.rt.state.draft.text, "second");
    h.press(Key::Down);
    assert_eq!(h.rt.state.draft.text, "wip");

    // Draft page: `/` and `@` do NOT open menus
    h.rt.update(|s, _| s.open_draft_in_workspace("w1", None));
    h.rt.frame(1.0 / 60.0);
    if let Some((r, _)) = h.rt.presented("new-session-text") {
        h.rt.pointer_move(r[0] + 10.0, r[1] + 10.0);
        h.rt.pointer_down(r[0] + 10.0, r[1] + 10.0);
        h.rt.pointer_up(r[0] + 10.0, r[1] + 10.0);
        h.rt.frame(1.0 / 60.0);
    }
    h.type_text("/");
    assert!(!h.shows("composer-menu"));

    // Worker session: has `/` menu
    h.rt.update(|s, _| s.open_session("worker-1"));
    h.rt.frame(1.0 / 60.0);
    h.focus_draft();
    h.type_text("/");
    assert!(h.shows("composer-menu"));

    // Switching server resets menu and prompt history
    h.rt.update(|s, _| {
        let mut s1 = Server::local();
        s1.id = "srv1".to_owned();
        let mut s2 = Server::local();
        s2.id = "srv2".to_owned();
        s2.base_url = "http://127.0.0.1:2".to_owned();
        s.servers = ServerList {
            servers: vec![s1, s2],
            selected: Some("srv1".to_owned()),
            ..Default::default()
        };
        s.active_server_id = Some("srv1".to_owned());
        s.switch_server_anyway("srv2");
    });
    h.rt.frame(1.0 / 60.0);
    assert!(!h.shows("composer-menu"));
    assert_eq!(h.rt.state.draft.text, "");
}
