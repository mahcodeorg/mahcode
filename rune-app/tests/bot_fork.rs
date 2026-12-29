//! Fork bot dialog tests using Rune's headless runtime and a fake HTTP daemon.

use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::{Arc, Mutex, mpsc};
use std::thread;

use mahcode_app::loader;
use mahcode_app::model::api::Client;
use mahcode_app::model::overview::types::BotDetails;
use mahcode_app::model::sidebar::types::{Project, Workspace, WorkspaceKind};
use mahcode_app::model::source::Source;
use mahcode_app::model::types::Bot;
use mahcode_app::ui::sidebar::fork::{MAX_BOT_NAME_CHARS, format_fork_bot_name};
use mahcode_app::ui::{self, Reply, Request, State};
use rune::{App, AppSpec, Env, Runtime};
use serde_json::{Value, json};

const WIDE: (f32, f32) = (1200.0, 820.0);

type SeenRequest = Arc<Mutex<Option<(String, Value)>>>;

fn spawn_fork_server(fail_message: Option<String>) -> (String, SeenRequest) {
    let seen = Arc::new(Mutex::new(None));
    let seen_bg = Arc::clone(&seen);
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let mut stream = stream;
            let mut buf = Vec::new();
            let mut tmp = [0u8; 4096];
            let header_end = loop {
                let n = stream.read(&mut tmp).unwrap_or(0);
                if n == 0 {
                    break None;
                }
                buf.extend_from_slice(&tmp[..n]);
                if let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                    break Some(pos + 4);
                }
            };
            let Some(header_end) = header_end else {
                continue;
            };
            let header = String::from_utf8_lossy(&buf[..header_end]).to_string();
            let first = header.lines().next().unwrap_or("");
            let path = first.split_whitespace().nth(1).unwrap_or("").to_owned();
            let content_len: usize = header
                .lines()
                .find_map(|l| {
                    let (k, v) = l.split_once(':')?;
                    k.eq_ignore_ascii_case("content-length")
                        .then(|| v.trim().parse().ok())
                        .flatten()
                })
                .unwrap_or(0);
            while buf.len() < header_end + content_len {
                let n = stream.read(&mut tmp).unwrap_or(0);
                if n == 0 {
                    break;
                }
                buf.extend_from_slice(&tmp[..n]);
            }
            let body: Value =
                serde_json::from_slice(&buf[header_end..header_end + content_len]).unwrap();
            *seen_bg.lock().unwrap() = Some((path, body.clone()));

            let (status, reason, resp) = match &fail_message {
                Some(msg) => (
                    422,
                    "Unprocessable Entity",
                    json!({ "error": "invalid_name", "message": msg }).to_string(),
                ),
                None => (
                    201,
                    "Created",
                    json!({
                        "id": "b-forked",
                        "session_id": "s-forked",
                        "project_id": "p1",
                        "name": body["name"],
                        "description": body["description"],
                        "icon": body["icon"],
                        "color": body["color"],
                        "created_at": 99,
                    })
                    .to_string(),
                ),
            };
            let reply = format!(
                "HTTP/1.1 {status} {reason}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{resp}",
                resp.len()
            );
            let _ = stream.write_all(reply.as_bytes());
        }
    });
    (format!("http://{addr}"), seen)
}

fn settle(rt: &mut Runtime<State>) {
    for _ in 0..20 {
        rt.frame(1.0 / 60.0);
    }
}

fn sample_bot(personal: bool) -> Bot {
    Bot {
        id: "b1".to_owned(),
        session_id: "s1".to_owned(),
        name: "Release Bot".to_owned(),
        description: "Ships builds".to_owned(),
        icon: "avatar:202".to_owned(),
        color: "emerald".to_owned(),
        kind: if personal { "personal" } else { "project" }.to_owned(),
        belongs_to: if personal { "Sam" } else { "" }.to_owned(),
        selected_model: Some("anthropic/claude-4".to_owned()),
        created_at: 1,
        details: BotDetails {
            project_id: "p1".to_owned(),
            instructions: "Check CI before release".to_owned(),
            auto_compact_tokens: Some(250_000),
            auto_compact_on_idle: true,
            context_enabled: true,
            quota_resume_enabled: Some(false),
            utility: Some("private".to_owned()),
            ..Default::default()
        },
        ..Bot::default()
    }
}

fn harness(url: &str, personal: bool) -> (Runtime<State>, mpsc::Receiver<Request>, Source) {
    let (tx, rx) = mpsc::channel();
    let source = Source::Daemon(Client::new(url));
    let mut state = State::new(url.to_owned(), tx);
    state.sidebar.store.projects = vec![Project {
        id: "p1".to_owned(),
        name: "garden".to_owned(),
        ..Project::default()
    }];
    state.sidebar.store.projects_loaded = true;
    state.sidebar.store.workspaces.insert(
        "p1".to_owned(),
        vec![Workspace {
            id: "w1".to_owned(),
            project_id: "p1".to_owned(),
            kind: WorkspaceKind::Primary,
            name: "garden".to_owned(),
            ..Workspace::default()
        }],
    );
    state.apply(Reply::Bots(Ok(vec![sample_bot(personal)])));
    let spec = AppSpec::without_init("test", WIDE, ui::view);
    let mut rt = App::new(spec)
        .init(move || state)
        .headless_runtime(WIDE, Env::new(true, 1.0));
    settle(&mut rt);
    (rt, rx, source)
}

fn open_fork_via_menu(rt: &mut Runtime<State>) {
    let (rect, _) = rt.presented("bot-b1").unwrap();
    let (x, y) = (rect[0] + 40.0, rect[1] + rect[3] * 0.5);
    rt.pointer_move(x, y);
    rt.secondary_down(x, y);
    rt.secondary_up(x, y);
    settle(rt);
    rt.click("bot-menu-item-fork");
    settle(rt);
}

#[test]
fn formats_fork_name_within_max_chars() {
    assert_eq!(
        format_fork_bot_name("  Release Bot  "),
        "Release Bot (fork)"
    );
    let long = "a".repeat(80);
    let formatted = format_fork_bot_name(&long);
    assert_eq!(formatted.chars().count(), MAX_BOT_NAME_CHARS);
    assert!(formatted.ends_with(" (fork)"));
}

#[test]
fn forks_bot_via_menu_posts_payload_and_selects_new_bot() {
    let (url, seen) = spawn_fork_server(None);
    let (mut rt, rx, source) = harness(&url, false);
    open_fork_via_menu(&mut rt);

    assert!(rt.presented("fork-bot-dialog").is_some());
    let form = rt.state.sidebar.fork.as_ref().unwrap();
    assert_eq!(form.name.text, "Release Bot (fork)");
    assert_eq!(form.description.text, "Ships builds");
    assert_eq!(form.color, "emerald");
    assert_eq!(form.utility, "private");
    assert!(!form.quota_resume_enabled);

    rt.click("fork-color-blue");
    settle(&mut rt);
    rt.click("fork-submit");
    settle(&mut rt);

    let req = rx.try_recv().expect("expected ForkBot request");
    let reply = loader::fetch(&source, req).unwrap();
    rt.update(|st, _| st.apply(reply));
    settle(&mut rt);

    assert!(rt.presented("fork-bot-dialog").is_none());
    assert_eq!(rt.state.selected.as_deref(), Some("b-forked"));
    assert!(rt.state.bots.iter().any(|b| b.id == "b-forked"));

    let (path, body) = seen.lock().unwrap().clone().unwrap();
    assert_eq!(path, "/api/bots/b1/fork");
    assert_eq!(body["name"], json!("Release Bot (fork)"));
    assert_eq!(body["color"], json!("blue"));
    assert_eq!(body["icon"], json!("avatar:202"));
    assert_eq!(body["description"], json!("Ships builds"));
}

#[test]
fn error_stays_in_dialog_with_typed_fields_preserved() {
    let (url, _) = spawn_fork_server(Some("name already taken".to_owned()));
    let (mut rt, rx, source) = harness(&url, true);
    open_fork_via_menu(&mut rt);

    rt.update(|st, _| {
        let f = st.sidebar.fork.as_mut().unwrap();
        f.name = rune::TextEdit::new("Custom Fork");
        f.description = rune::TextEdit::new("Keep this text");
    });
    settle(&mut rt);

    rt.click("fork-submit");
    settle(&mut rt);

    let req = rx.try_recv().unwrap();
    let reply = loader::fetch(&source, req).unwrap();
    rt.update(|st, _| st.apply(reply));
    settle(&mut rt);

    assert!(rt.presented("fork-bot-dialog").is_some());
    assert!(rt.presented("fork-error").is_some());
    let f = rt.state.sidebar.fork.as_ref().unwrap();
    assert!(!f.pending);
    assert_eq!(f.error.as_deref(), Some("name already taken"));
    assert_eq!(f.name.text, "Custom Fork");
    assert_eq!(f.description.text, "Keep this text");
}
