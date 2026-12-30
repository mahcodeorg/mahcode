//! Shared fixture server and headless runtime harness for `composer_menus` tests.

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::thread;
use std::time::Duration;

use mahcode_app::loader;
use mahcode_app::model::overview::types::Session;
use mahcode_app::model::sidebar::api::{Data, Want};
use mahcode_app::model::sidebar::types::{Project, Workspace, WorkspaceKind};
use mahcode_app::model::source::Source;
use mahcode_app::model::wire::Command;
use mahcode_app::ui::{self, State};
use rune::{App, AppSpec, Env, Ime, Key, KeyEvent, Mods, Runtime};
use serde_json::json;

pub struct FixtureServer {
    pub addr: String,
    stop: Arc<AtomicBool>,
    pub requests: Arc<Mutex<Vec<String>>>,
    pub skills_response: Arc<Mutex<(u16, String)>>,
    pub agents_response: Arc<Mutex<(u16, String)>>,
    pub files_response: Arc<Mutex<(u16, String)>>,
    pub delay_skills_ms: Arc<Mutex<u64>>,
    pub delay_files_ms: Arc<Mutex<u64>>,
    join: Option<thread::JoinHandle<()>>,
}

impl FixtureServer {
    pub fn start() -> Self {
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
        let delay_files_ms = Arc::new(Mutex::new(0));

        let stop_c = Arc::clone(&stop);
        let req_c = Arc::clone(&requests);
        let skills_c = Arc::clone(&skills_response);
        let agents_c = Arc::clone(&agents_response);
        let files_c = Arc::clone(&files_response);
        let delay_s_c = Arc::clone(&delay_skills_ms);
        let delay_f_c = Arc::clone(&delay_files_ms);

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
                            &delay_s_c,
                            &delay_f_c,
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
            delay_files_ms,
            join: Some(join),
        }
    }

    pub fn recorded(&self) -> Vec<String> {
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
    delay_files_ms: &Mutex<u64>,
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
    } else if path.starts_with("/api/skills") {
        let delay = *delay_skills_ms.lock().unwrap();
        if delay > 0 {
            thread::sleep(Duration::from_millis(delay));
        }
        skills_resp.lock().unwrap().clone()
    } else if path.starts_with("/api/agents") {
        agents_resp.lock().unwrap().clone()
    } else if path.starts_with("/api/workspaces/") && path.contains("/files") {
        let delay = *delay_files_ms.lock().unwrap();
        if delay > 0 {
            thread::sleep(Duration::from_millis(delay));
        }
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

pub struct Harness {
    pub rt: Runtime<State>,
    pub requests: mpsc::Receiver<ui::Request>,
    pub source: Source,
    pub sent_commands: Arc<Mutex<Vec<Command>>>,
    pub server: FixtureServer,
}

impl Harness {
    pub fn new(width: f32, height: f32) -> Self {
        Self::with_saved(width, height, None)
    }

    pub fn with_saved(width: f32, height: f32, saved_path: Option<PathBuf>) -> Self {
        let server = FixtureServer::start();
        let source = Source::Daemon(mahcode_app::model::api::Client::new(&server.addr));
        let (tx, requests) = mpsc::channel();
        let sent_commands = Arc::new(Mutex::new(Vec::new()));
        let cmd_c = Arc::clone(&sent_commands);

        let mut state = State::new("Fixture".to_owned(), tx);
        if let Some(path) = saved_path {
            state.saved_path = Some(path.clone());
            state.persists = true;
            state.restore(mahcode_app::model::store::load(&path));
            state.restore_history(mahcode_app::model::prompt_history::load_file(
                &mahcode_app::model::prompt_history::history_path(&path),
            ));
        }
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
                Session {
                    id: "child-1".to_owned(),
                    project_id: "p1".to_owned(),
                    workspace_id: Some("w1".to_owned()),
                    parent_session_id: Some("s1".to_owned()),
                    title: Some("Child".to_owned()),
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
            server,
        }
    }

    pub fn serve(&mut self) {
        let rt = &mut self.rt;
        let reqs = &self.requests;
        let src = &self.source;
        rt.update(|s, _| {
            loader::serve_pending(s, reqs, src);
        });
        self.settle();
    }

    pub fn settle(&mut self) {
        for _ in 0..20 {
            self.rt.frame(1.0 / 60.0);
        }
    }

    pub fn focus_draft(&mut self) {
        if let Some((r, _)) = self.rt.presented("draft") {
            let cx = r[0] + 20.0;
            let cy = r[1] + 15.0;
            self.rt.pointer_move(cx, cy);
            self.rt.pointer_down(cx, cy);
            self.rt.pointer_up(cx, cy);
            self.settle();
        }
    }

    pub fn click_key(&mut self, key: &str) {
        let (r, _) = self
            .rt
            .presented(key)
            .unwrap_or_else(|| panic!("expected element {key}"));
        let cx = r[0] + r[2] * 0.5;
        let cy = r[1] + r[3] * 0.5;
        self.rt.pointer_move(cx, cy);
        self.rt.pointer_down(cx, cy);
        self.rt.pointer_up(cx, cy);
        self.settle();
    }

    pub fn type_text(&mut self, text: &str) {
        self.rt.ime(Ime::Commit(text.to_owned()));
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
        self.rt
            .presented(key)
            .is_some_and(|(r, alpha)| r[3] > 0.0 && alpha > 0.0)
    }

    pub fn commands(&self) -> Vec<Command> {
        self.sent_commands.lock().unwrap().clone()
    }
}
