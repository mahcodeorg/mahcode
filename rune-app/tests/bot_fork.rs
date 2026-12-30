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
use mahcode_app::ui::sidebar::bot_dialog::{MAX_BOT_NAME_CHARS, format_fork_bot_name};
use mahcode_app::ui::{self, Reply, Request, State};
use rune::{App, AppSpec, Env, Ime, Key, KeyEvent, Mods, Runtime};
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
            if first.starts_with("GET ") {
                let resp = if path.starts_with("/api/bot-permissions") {
                    permission_list().to_string()
                } else {
                    String::new()
                };
                let _ = stream.write_all(
                    format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{resp}",
                        resp.len()
                    )
                    .as_bytes(),
                );
                continue;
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

fn permission_list() -> Value {
    json!([
        {"key": "files", "label": "Files", "help": "Read and write files.", "default": true},
        {"key": "files_elsewhere", "label": "Files elsewhere", "help": "Outside its folder.",
         "default": false, "requires": "files"},
        {"key": "commands", "label": "Commands", "help": "Run commands.", "default": false,
         "requires": "files", "needs_unlock": true},
        {"key": "web", "label": "Web", "help": "Search the web.", "default": true}
    ])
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
    if personal {
        state.set_sidebar_tab(mahcode_app::ui::sidebar::Tab::Personal);
    }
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

fn fork_request(rx: &mpsc::Receiver<Request>) -> Option<Request> {
    std::iter::from_fn(|| rx.try_recv().ok()).find(|r| matches!(r, Request::ForkBot { .. }))
}

fn press(rt: &mut Runtime<State>, key: Key) {
    rt.key(KeyEvent {
        key,
        mods: Mods::default(),
    });
    settle(rt);
}

/// Answers whatever the app has asked for, as the loader thread would.
fn serve(rt: &mut Runtime<State>, rx: &mpsc::Receiver<Request>, source: &Source) {
    while let Ok(request) = rx.try_recv() {
        if let Some(reply) = loader::fetch(source, request) {
            rt.update(|st, _| st.apply(reply));
        }
    }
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
    let form = rt.state.sidebar.bot_dialog.as_ref().unwrap();
    assert_eq!(form.name.text, "Release Bot (fork)");
    assert_eq!(form.description.text, "Ships builds");
    assert_eq!(form.color, "emerald");
    assert_eq!(form.source_utility.as_deref(), Some("private"));
    assert!(!form.quota_resume_enabled);

    rt.update(|_, tx| tx.scroll_into_view("fork-color-blue"));
    settle(&mut rt);
    rt.click("fork-color-blue");
    settle(&mut rt);
    rt.click("fork-submit");
    settle(&mut rt);

    let req = fork_request(&rx).expect("expected ForkBot request");
    let reply = loader::fetch(&source, req).unwrap();
    rt.update(|st, _| st.apply(reply));
    settle(&mut rt);

    assert!(rt.presented("fork-bot-dialog").is_none());
    assert_eq!(rt.state.selected_bot_id(), Some("b-forked"));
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
        let f = st.sidebar.bot_dialog.as_mut().unwrap();
        f.name = rune::TextEdit::new("Custom Fork");
        f.description = rune::TextEdit::new("Keep this text");
    });
    settle(&mut rt);

    rt.click("fork-submit");
    settle(&mut rt);

    let req = fork_request(&rx).unwrap();
    let reply = loader::fetch(&source, req).unwrap();
    rt.update(|st, _| st.apply(reply));
    settle(&mut rt);

    assert!(rt.presented("fork-bot-dialog").is_some());
    assert!(rt.presented("fork-error").is_some());
    let f = rt.state.sidebar.bot_dialog.as_ref().unwrap();
    assert!(!f.pending);
    assert_eq!(f.error.as_deref(), Some("name already taken"));
    assert_eq!(f.name.text, "Custom Fork");
    assert_eq!(f.description.text, "Keep this text");
}

#[test]
fn an_untouched_fork_sends_what_the_web_sends() {
    let (url, seen) = spawn_fork_server(None);
    let (mut rt, rx, source) = harness(&url, false);
    open_fork_via_menu(&mut rt);
    rt.click("fork-submit");
    settle(&mut rt);
    serve(&mut rt, &rx, &source);
    let (_, body) = seen.lock().unwrap().clone().unwrap();
    assert_eq!(
        body,
        json!({
            "name": "Release Bot (fork)",
            "description": "Ships builds",
            "icon": "avatar:202",
            "color": "emerald",
            "instructions": "Check CI before release",
            "model": "anthropic/claude-4",
            "auto_compact_tokens": 250000,
            "auto_compact_on_idle": true,
            "context_enabled": true,
            "quota_resume_enabled": false,
        })
    );
}

#[test]
fn a_personal_fork_carries_its_permissions_folder_and_owner() {
    let (url, seen) = spawn_fork_server(None);
    let (mut rt, rx, source) = harness(&url, true);
    rt.update(|st, _| {
        st.bots[0].details.permissions =
            [("files", true), ("web", true), ("files_elsewhere", false)]
                .map(|(k, v)| (k.to_owned(), v))
                .into();
    });
    open_fork_via_menu(&mut rt);
    serve(&mut rt, &rx, &source);
    assert!(rt.presented("fork-permission-web").is_some());

    // Unlocking asks first.
    rt.update(|_, tx| tx.scroll_into_view("fork-permission-files_elsewhere"));
    settle(&mut rt);
    rt.click("fork-permission-files_elsewhere");
    settle(&mut rt);
    assert!(rt.presented("fork-unlock-question").is_some());
    assert!(
        rt.state
            .sidebar
            .bot_dialog
            .as_ref()
            .unwrap()
            .chosen
            .is_none()
    );
    rt.update(|_, tx| tx.scroll_into_view("fork-unlock"));
    settle(&mut rt);
    rt.click("fork-unlock");
    settle(&mut rt);

    rt.update(|_, tx| tx.scroll_into_view("fork-folder-existing"));
    settle(&mut rt);
    rt.click("fork-folder-existing");
    settle(&mut rt);
    // An existing folder needs a path.
    assert!(!rt.state.sidebar.bot_dialog.as_ref().unwrap().can_submit());
    rt.update(|_, tx| tx.scroll_into_view("fork-folder-input"));
    settle(&mut rt);
    rt.click("fork-folder-input");
    rt.ime(Ime::Commit("/srv/family".into()));
    settle(&mut rt);
    rt.click("fork-submit");
    settle(&mut rt);
    serve(&mut rt, &rx, &source);

    let (_, body) = seen.lock().unwrap().clone().unwrap();
    assert_eq!(body["belongs_to"], json!("Sam"));
    assert_eq!(body["folder"], json!("/srv/family"));
    assert_eq!(
        body["permissions"],
        json!({"files": true, "web": true, "files_elsewhere": true})
    );
}

#[test]
fn instructions_take_several_lines_and_return_elsewhere_submits_once() {
    let (url, _) = spawn_fork_server(None);
    let (mut rt, rx, source) = harness(&url, false);
    open_fork_via_menu(&mut rt);
    serve(&mut rt, &rx, &source);
    rt.update(|st, _| st.sidebar.bot_dialog.as_mut().unwrap().instructions.clear());
    rt.update(|_, tx| tx.scroll_into_view("fork-instructions-input"));
    settle(&mut rt);
    rt.click("fork-instructions-input");
    rt.ime(Ime::Commit("One".into()));
    press(&mut rt, Key::Enter);
    rt.ime(Ime::Commit("Two".into()));
    settle(&mut rt);
    let form = rt.state.sidebar.bot_dialog.as_ref().unwrap();
    assert_eq!(form.instructions.text, "One\nTwo");
    assert!(!form.pending);

    rt.update(|_, tx| tx.scroll_into_view("fork-name-input"));
    settle(&mut rt);
    rt.click("fork-name-input");
    press(&mut rt, Key::Enter);
    press(&mut rt, Key::Enter);
    rt.click("fork-submit");
    rt.click("fork-submit");
    settle(&mut rt);
    let sent = std::iter::from_fn(|| rx.try_recv().ok())
        .filter(|r| matches!(r, Request::ForkBot { .. }))
        .count();
    assert_eq!(sent, 1);
    // Nothing closes it while the fork is on its way.
    press(&mut rt, Key::Escape);
    assert!(rt.state.sidebar.bot_dialog.is_some());
}

#[test]
fn name_and_description_stop_at_their_limits() {
    let (url, _) = spawn_fork_server(None);
    let (mut rt, _rx, _source) = harness(&url, false);
    open_fork_via_menu(&mut rt);
    rt.click("fork-name-input");
    rt.ime(Ime::Commit("x".repeat(80)));
    settle(&mut rt);
    let form = rt.state.sidebar.bot_dialog.as_ref().unwrap();
    assert_eq!(form.name.text.chars().count(), MAX_BOT_NAME_CHARS);
}

#[test]
fn the_threshold_slider_has_the_webs_steps() {
    let (url, _) = spawn_fork_server(None);
    let (mut rt, _rx, _source) = harness(&url, false);
    open_fork_via_menu(&mut rt);
    rt.update(|_, tx| {
        tx.scroll_into_view("fork-compact");
        tx.focus("fork-compact", true);
    });
    settle(&mut rt);
    let tokens = |rt: &Runtime<State>| {
        rt.state
            .sidebar
            .bot_dialog
            .as_ref()
            .unwrap()
            .auto_compact_tokens
    };
    assert_eq!(tokens(&rt), 250_000);
    press(&mut rt, Key::Right);
    assert_eq!(tokens(&rt), 300_000);
    press(&mut rt, Key::End);
    assert_eq!(tokens(&rt), 900_000);
    press(&mut rt, Key::Home);
    assert_eq!(tokens(&rt), 100_000);
}

#[test]
fn utility_and_model_follow_the_webs_rules() {
    let (url, _) = spawn_fork_server(None);
    let (mut rt, _rx, _source) = harness(&url, false);
    rt.update(|st, _| {
        st.bots[0].details.compactor_model = Some("acme/small".to_owned());
    });
    open_fork_via_menu(&mut rt);
    let request = |rt: &Runtime<State>| rt.state.sidebar.bot_dialog.as_ref().unwrap().to_request();
    assert_eq!(request(&rt).utility, None);
    assert_eq!(request(&rt).compactor_model, None);
    // Another section starts at its default, which clears the copied model.
    rt.update(|st, _| {
        st.sidebar
            .bot_dialog
            .as_mut()
            .unwrap()
            .pick_section("general")
    });
    assert_eq!(request(&rt).utility.as_deref(), Some("general"));
    assert_eq!(request(&rt).compactor_model.as_deref(), Some(""));
    // Back to the source's section, its own model holds again.
    rt.update(|st, _| {
        st.sidebar
            .bot_dialog
            .as_mut()
            .unwrap()
            .pick_section("private")
    });
    assert_eq!(request(&rt).utility.as_deref(), Some("private"));
    assert_eq!(request(&rt).compactor_model, None);

    // The model picker opens over the dialog and Escape closes only it.
    rt.update(|st, _| {
        st.choices = vec![mahcode_app::model::types::Model {
            id: "acme/large".to_owned(),
            name: "Large".to_owned(),
            provider: "acme".to_owned(),
            ..Default::default()
        }];
    });
    rt.update(|_, tx| tx.scroll_into_view("fork-model"));
    settle(&mut rt);
    rt.click("fork-model");
    settle(&mut rt);
    assert!(rt.state.sidebar.bot_picker.open);
    press(&mut rt, Key::Escape);
    assert!(!rt.state.sidebar.bot_picker.open);
    assert!(rt.state.sidebar.bot_dialog.is_some());
    rt.click("fork-model");
    settle(&mut rt);
    rt.ime(Ime::Commit("large".into()));
    settle(&mut rt);
    press(&mut rt, Key::Enter);
    assert_eq!(request(&rt).model.as_deref(), Some("acme/large"));
    press(&mut rt, Key::Escape);
    assert!(rt.state.sidebar.bot_dialog.is_none());
}

#[test]
fn the_dialog_outlives_its_source_bot() {
    let (url, _) = spawn_fork_server(None);
    let (mut rt, _rx, _source) = harness(&url, false);
    open_fork_via_menu(&mut rt);
    rt.update(|st, _| st.apply(Reply::Bots(Ok(Vec::new()))));
    settle(&mut rt);
    assert!(rt.presented("fork-bot-dialog").is_some());
    rt.click("fork-cancel");
    settle(&mut rt);
    assert!(rt.state.sidebar.bot_dialog.is_none());
}
