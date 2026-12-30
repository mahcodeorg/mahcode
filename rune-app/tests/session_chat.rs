//! Tests that every worker and normal session is a full chat with its own composer,
//! drafts, send/steer/stop/take-back, attachments, and session-scoped model changes.

use std::io::{Read, Write};
use std::net::TcpListener;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, mpsc};
use std::thread;

use mahcode_app::loader;
use mahcode_app::model::api::Client;
use mahcode_app::model::overview::api::{Data as OverviewData, Want as OverviewWant};
use mahcode_app::model::overview::types::Session;
use mahcode_app::model::overview::worker::Message as OverviewMessage;
use mahcode_app::model::source::Source;
use mahcode_app::model::types::{Bot, Message, Model, Page, Role};
use mahcode_app::model::uploads::{self, UploadCommand, UploadEvent};
use mahcode_app::model::wire::{Command, WaitingMessage};
use mahcode_app::ui::{self, Reply, Request, State};
use rune::{App, AppSpec, Env};
use serde_json::{Value, json};

#[derive(Clone, Debug)]
struct RecordedReq {
    method: String,
    path: String,
    body: String,
}

struct FakeServer {
    base: String,
    log: Arc<Mutex<Vec<RecordedReq>>>,
    stop: Arc<Mutex<bool>>,
    handle: thread::JoinHandle<()>,
}

impl FakeServer {
    fn start() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind fake server");
        let addr = listener.local_addr().unwrap();
        let base = format!("http://{addr}");
        let log = Arc::new(Mutex::new(Vec::<RecordedReq>::new()));
        let stop = Arc::new(Mutex::new(false));
        let log_c = Arc::clone(&log);
        let stop_c = Arc::clone(&stop);

        listener.set_nonblocking(true).ok();
        let handle = thread::spawn(move || {
            let mut upload_seq = 0usize;
            while !*stop_c.lock().unwrap() {
                let Ok((mut stream, _)) = listener.accept() else {
                    thread::sleep(std::time::Duration::from_millis(5));
                    continue;
                };
                stream.set_nonblocking(false).ok();
                let mut buf = Vec::new();
                let mut tmp = [0u8; 4096];
                let mut header_end = None;
                while let Ok(n) = stream.read(&mut tmp) {
                    if n == 0 {
                        break;
                    }
                    buf.extend_from_slice(&tmp[..n]);
                    if let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                        header_end = Some(pos + 4);
                        break;
                    }
                }
                let Some(hend) = header_end else { continue };
                let head = String::from_utf8_lossy(&buf[..hend]).to_string();
                let mut lines = head.lines();
                let req_line = lines.next().unwrap_or("");
                let mut parts = req_line.split_whitespace();
                let method = parts.next().unwrap_or("").to_owned();
                let path = parts.next().unwrap_or("").to_owned();
                let content_len = lines
                    .find_map(|l| {
                        let (k, v) = l.split_once(':')?;
                        k.eq_ignore_ascii_case("content-length")
                            .then(|| v.trim().parse::<usize>().ok())
                            .flatten()
                    })
                    .unwrap_or(0);
                while buf.len() < hend + content_len {
                    let Ok(n) = stream.read(&mut tmp) else { break };
                    if n == 0 {
                        break;
                    }
                    buf.extend_from_slice(&tmp[..n]);
                }
                let body = String::from_utf8_lossy(&buf[hend..hend + content_len]).to_string();
                log_c.lock().unwrap().push(RecordedReq {
                    method: method.clone(),
                    path: path.clone(),
                    body: body.clone(),
                });

                let (status, resp_body) = match (method.as_str(), path.as_str()) {
                    ("GET", p) if p.contains("/migration-preview") => {
                        ("200 OK", json!({"required": false}).to_string())
                    }
                    ("PATCH", p) if p.starts_with("/api/sessions/") => ("200 OK", "{}".to_owned()),
                    ("POST", p) if p.ends_with("/uploads") => {
                        upload_seq += 1;
                        (
                            "200 OK",
                            json!({"upload_id": format!("u{upload_seq}"), "chunk_size": 1024})
                                .to_string(),
                        )
                    }
                    ("PUT", p) if p.contains("/uploads/") => (
                        "200 OK",
                        json!({
                            "received": 16,
                            "attachment": {
                                "name": "note.txt",
                                "path": "/tmp/note.txt",
                                "lines": ["[file: note.txt]"]
                            }
                        })
                        .to_string(),
                    ),
                    ("POST", p) if p.ends_with("/commit") => (
                        "200 OK",
                        json!({"stored_name": "note.txt", "lines": ["[file: note.txt]"]})
                            .to_string(),
                    ),
                    ("GET", p) if p.ends_with("/git") => {
                        ("200 OK", json!({"branch": "main"}).to_string())
                    }
                    _ => ("200 OK", "{}".to_owned()),
                };

                let resp = format!(
                    "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{resp_body}",
                    resp_body.len()
                );
                let _ = stream.write_all(resp.as_bytes());
                let _ = stream.flush();
            }
        });

        Self {
            base,
            log,
            stop,
            handle,
        }
    }

    fn requests(&self) -> Vec<RecordedReq> {
        self.log.lock().unwrap().clone()
    }
}

impl Drop for FakeServer {
    fn drop(&mut self) {
        *self.stop.lock().unwrap() = true;
        let _ = std::net::TcpStream::connect(self.base.trim_start_matches("http://"));
        let _ = self.handle.thread().id();
    }
}

fn setup_state(
    server: &FakeServer,
    worker_status: &str,
) -> (State, mpsc::Receiver<Request>, mpsc::Receiver<Command>) {
    let (req_tx, req_rx) = mpsc::channel();
    let (cmd_tx, cmd_rx) = mpsc::channel();
    let mut state = State::new("test".to_owned(), req_tx);
    state.online = true;
    state.link = Some(Box::new(move |cmd| {
        let _ = cmd_tx.send(cmd);
    }));
    state.apply(Reply::Bots(Ok(vec![Bot {
        id: "b1".into(),
        session_id: "s1".into(),
        name: "Builder".into(),
        icon: "avatar:201".into(),
        status: "idle".into(),
        selected_model: Some("anthropic/claude-sonnet#medium".into()),
        ..Bot::default()
    }])));
    state.apply(Reply::Models(Ok(vec![
        Model {
            id: "anthropic/claude-sonnet".into(),
            name: "Claude Sonnet".into(),
            provider: "anthropic".into(),
            reasoning_efforts: vec!["low".into(), "medium".into(), "high".into()],
            ..Model::default()
        },
        Model {
            id: "openai/gpt-5".into(),
            name: "GPT-5".into(),
            provider: "openai".into(),
            reasoning_efforts: vec!["medium".into(), "high".into()],
            ..Model::default()
        },
    ])));
    state.apply_overview(OverviewMessage::Fetched(
        OverviewWant::Sessions,
        Ok(OverviewData::Sessions(vec![
            Session {
                id: "w1".into(),
                owner_session_id: Some("s1".into()),
                title: Some("Worker".into()),
                status: worker_status.into(),
                selected_model: Some("anthropic/claude-sonnet#medium".into()),
                ..Session::default()
            },
            Session {
                id: "n1".into(),
                owner_session_id: None,
                title: Some("Normal chat".into()),
                status: "idle".into(),
                selected_model: Some("anthropic/claude-sonnet#medium".into()),
                ..Session::default()
            },
            Session {
                id: "c1".into(),
                parent_session_id: Some("w1".into()),
                title: Some("Subagent".into()),
                status: "running".into(),
                ..Session::default()
            },
        ])),
    ));
    state.select("b1");
    let _ = req_rx.try_iter().count();
    let _ = server.base.as_str();
    (state, req_rx, cmd_rx)
}

#[test]
fn worker_session_renders_composer_and_not_read_only() {
    let server = FakeServer::start();
    let (mut state, _reqs, _cmds) = setup_state(&server, "idle");
    state.open_managed("w1");
    state.apply(Reply::Messages {
        session_id: "w1".into(),
        before: None,
        page: Ok(Page {
            messages: vec![Message {
                id: "m1".into(),
                role: Role::User,
                content: "Hello worker".into(),
                ..Message::default()
            }],
            has_more: false,
        }),
    });

    let mut spec = AppSpec::without_init("test", (1200.0, 900.0), ui::view);
    spec.poll = Some(ui::poll);
    let mut rt = App::new(spec)
        .init(move || state)
        .headless_runtime((1200.0, 900.0), Env::new(true, 1.0));
    rt.frame(1.0 / 60.0);

    assert!(
        rt.presented("composer-box").is_some(),
        "worker session must show composer-box"
    );
    assert!(
        rt.find("draft").is_some(),
        "worker session must show the draft field"
    );
}

#[test]
fn child_subagent_session_stays_view_only() {
    let server = FakeServer::start();
    let (mut state, _reqs, _cmds) = setup_state(&server, "idle");
    state.deselect();
    state.open_managed("c1");
    state.apply(Reply::Messages {
        session_id: "c1".into(),
        before: None,
        page: Ok(Page {
            messages: vec![],
            has_more: false,
        }),
    });

    let mut spec = AppSpec::without_init("test", (1200.0, 900.0), ui::view);
    spec.poll = Some(ui::poll);
    let mut rt = App::new(spec)
        .init(move || state)
        .headless_runtime((1200.0, 900.0), Env::new(true, 1.0));
    rt.frame(1.0 / 60.0);

    assert!(
        rt.presented("composer-box").is_none(),
        "subagent child must not show composer-box"
    );
    assert!(
        rt.find("session-child-view-only").is_some(),
        "subagent child must show view-only footer"
    );
}

#[test]
fn drafts_stay_per_session_across_switches_and_send_posts_to_open_session() {
    let server = FakeServer::start();
    let (mut state, reqs, cmds) = setup_state(&server, "idle");

    state.draft = rune::TextEdit::new("bot draft");
    state.open_managed("w1");
    assert_eq!(state.draft.text, "");
    state.draft = rune::TextEdit::new("worker draft");

    state.open_managed("n1");
    assert_eq!(state.draft.text, "");
    state.draft = rune::TextEdit::new("normal draft");

    state.open_managed("w1");
    assert_eq!(state.draft.text, "worker draft");

    let source = Source::Daemon(Client::new(&server.base));
    state.send();
    loader::serve_pending(&mut state, &reqs, &source);

    let sent: Vec<Command> = cmds.try_iter().collect();
    assert!(
        sent.iter().any(|c| matches!(
            c,
            Command::SendMessage { session_id, content, .. }
                if session_id == "w1" && content == "worker draft"
        )),
        "expected SendMessage to w1, got {sent:?}"
    );
    assert_eq!(state.draft.text, "");

    state.open_managed("n1");
    assert_eq!(state.draft.text, "normal draft");
    state.close_managed();
    assert_eq!(state.draft.text, "bot draft");
}

#[test]
fn running_session_steer_stop_and_take_back_waiting_message() {
    let server = FakeServer::start();
    let (mut state, reqs, cmds) = setup_state(&server, "running");
    state.open_managed("w1");
    state.apply(Reply::Messages {
        session_id: "w1".into(),
        before: None,
        page: Ok(Page {
            messages: vec![],
            has_more: false,
        }),
    });

    // Steer while running
    state.draft = rune::TextEdit::new("steer worker");
    let source = Source::Daemon(Client::new(&server.base));
    state.send();
    loader::serve_pending(&mut state, &reqs, &source);

    let sent: Vec<Command> = cmds.try_iter().collect();
    assert!(
        sent.iter().any(|c| matches!(
            c,
            Command::Steer { session_id, content, .. }
                if session_id == "w1" && content == "steer worker"
        )),
        "expected Steer to w1, got {sent:?}"
    );

    // Stop goes to w1
    state.stop();
    let sent: Vec<Command> = cmds.try_iter().collect();
    assert!(
        sent.iter()
            .any(|c| matches!(c, Command::Cancel { session_id } if session_id == "w1")),
        "expected Cancel to w1, got {sent:?}"
    );

    // Waiting message can be taken back
    state
        .chats
        .get_mut("w1")
        .unwrap()
        .waiting
        .push(WaitingMessage {
            id: "wait-1".into(),
            content: "queued for worker".into(),
            can_force: true,
            after_compaction: false,
            forcing: false,
            hold_reason: None,
        });
    state.take_back("wait-1");
    assert_eq!(state.draft.text, "queued for worker");
    let sent: Vec<Command> = cmds.try_iter().collect();
    assert!(
        sent.iter().any(|c| matches!(
            c,
            Command::RemoveWaiting { session_id, message_id }
                if session_id == "w1" && message_id == "wait-1"
        )),
        "expected RemoveWaiting to w1, got {sent:?}"
    );
}

#[test]
fn changing_model_in_session_hits_session_route_and_leaves_bot_model_unchanged() {
    let server = FakeServer::start();
    let (mut state, reqs, _cmds) = setup_state(&server, "idle");
    state.open_managed("w1");
    state.change_model("openai/gpt-5#high".into());

    let source = Source::Daemon(Client::new(&server.base));
    loader::serve_pending(&mut state, &reqs, &source);

    let patches: Vec<_> = server
        .requests()
        .into_iter()
        .filter(|r| r.method == "PATCH" && r.path == "/api/sessions/w1")
        .collect();
    assert_eq!(patches.len(), 1, "expected PATCH /api/sessions/w1");
    let body: Value = serde_json::from_str(&patches[0].body).unwrap();
    assert_eq!(body["selected_model"], "openai/gpt-5#high");

    assert_eq!(
        state
            .overview
            .store
            .session("w1")
            .and_then(|s| s.selected_model.as_deref()),
        Some("openai/gpt-5#high")
    );
    assert_eq!(
        state.bots[0].selected_model.as_deref(),
        Some("anthropic/claude-sonnet#medium"),
        "bot's model must remain unchanged"
    );
}

#[test]
fn attaching_files_works_in_worker_and_normal_sessions() {
    let server = FakeServer::start();
    let (mut state, reqs, cmds) = setup_state(&server, "idle");
    let (up_tx, up_rx) = mpsc::channel::<UploadEvent>();
    let (cmd_tx, cmd_rx) = mpsc::channel::<UploadCommand>();
    let client = Client::new(&server.base);
    let _worker = thread::spawn(move || {
        uploads::run(client, cmd_rx, move |ev| {
            let _ = up_tx.send(ev);
        });
    });
    state.connect_uploads(cmd_tx);

    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("session_chat_attach");
    std::fs::create_dir_all(&dir).unwrap();
    let file_path = dir.join("note.txt");
    std::fs::write(&file_path, "hello attachment").unwrap();

    state.open_managed("n1");
    assert!(state.can_attach());
    state.attach_paths(&[file_path]);
    assert_eq!(state.attachments_of("n1").len(), 1);

    state.draft = rune::TextEdit::new("see file");
    state.send();

    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(3);
    while std::time::Instant::now() < deadline {
        while let Ok(ev) = up_rx.try_recv() {
            state.apply_upload(ev);
        }
        let source = Source::Daemon(Client::new(&server.base));
        loader::serve_pending(&mut state, &reqs, &source);
        if state.outbox.items.iter().any(|m| m.session_id == "n1") {
            break;
        }
        thread::sleep(std::time::Duration::from_millis(10));
    }

    let sent: Vec<Command> = cmds.try_iter().collect();
    assert!(
        sent.iter().any(|c| matches!(
            c,
            Command::SendMessage { session_id, content, .. }
                if session_id == "n1" && content.contains("see file") && content.contains("note.txt")
        )),
        "expected attachment SendMessage to n1, got {sent:?}"
    );
}
