//! End-to-end tests for switching between two local stub servers without state, draft, socket,
//! or worker thread leaks.

use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock, mpsc};
use std::time::{Duration, Instant};

use mahcode_app::connection::{self, StartOptions, Updater};
use mahcode_app::model::api::Client;
use mahcode_app::model::app_prefs::ThemePref;
use mahcode_app::model::composer_attachments::{
    AttachmentKind, ChatAttachments, ComposerAttachment, UploadPhase,
};
use mahcode_app::model::servers::{self, Server, ServerList};
use mahcode_app::model::source::Source;
use mahcode_app::model::store;
use mahcode_app::ui::{State, SwitchOutcome};
use serde_json::json;
use tungstenite::Message;

#[path = "servers_switch/prompt_history.rs"]
mod prompt_history;

const PATIENCE: Duration = Duration::from_secs(5);

pub(crate) fn isolated_state_dir() -> &'static PathBuf {
    static DIR: OnceLock<PathBuf> = OnceLock::new();
    DIR.get_or_init(|| {
        let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
            .join("servers-switch")
            .join(uuid::Uuid::new_v4().to_string());
        std::fs::create_dir_all(dir.join("mahcode-app")).unwrap();
        // SAFETY: initialized once per test binary before any store::path calls.
        unsafe { std::env::set_var("XDG_STATE_HOME", &dir) };
        dir
    })
}

struct StubState {
    bots_json: String,
    ws_closed: Arc<AtomicBool>,
    ws_connected: Arc<AtomicBool>,
    http_hits: Arc<AtomicUsize>,
    sent_messages: Arc<Mutex<Vec<String>>>,
    skills_hit: Arc<AtomicBool>,
    delay_skills_ms: Arc<AtomicU64>,
}

pub(crate) struct StubServer {
    pub(crate) base_url: String,
    ws_closed: Arc<AtomicBool>,
    ws_connected: Arc<AtomicBool>,
    http_hits: Arc<AtomicUsize>,
    sent_messages: Arc<Mutex<Vec<String>>>,
    pub(crate) skills_hit: Arc<AtomicBool>,
    pub(crate) delay_skills_ms: Arc<AtomicU64>,
    stop: Arc<AtomicBool>,
}

impl StubServer {
    pub(crate) fn start(bot_id: &str, bot_name: &str, session_id: &str) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        listener.set_nonblocking(true).unwrap();
        let ws_closed = Arc::new(AtomicBool::new(false));
        let ws_connected = Arc::new(AtomicBool::new(false));
        let http_hits = Arc::new(AtomicUsize::new(0));
        let sent_messages = Arc::new(Mutex::new(Vec::new()));
        let skills_hit = Arc::new(AtomicBool::new(false));
        let delay_skills_ms = Arc::new(AtomicU64::new(0));
        let stop = Arc::new(AtomicBool::new(false));

        let bots_json = json!([{
            "id": bot_id,
            "session_id": session_id,
            "name": bot_name,
            "status": "idle",
            "details": { "project_id": "p1" }
        }])
        .to_string();

        let shared = Arc::new(StubState {
            bots_json,
            ws_closed: Arc::clone(&ws_closed),
            ws_connected: Arc::clone(&ws_connected),
            http_hits: Arc::clone(&http_hits),
            sent_messages: Arc::clone(&sent_messages),
            skills_hit: Arc::clone(&skills_hit),
            delay_skills_ms: Arc::clone(&delay_skills_ms),
        });
        let stop_c = Arc::clone(&stop);

        std::thread::spawn(move || {
            while !stop_c.load(Ordering::Relaxed) {
                match listener.accept() {
                    Ok((stream, _)) => {
                        let _ = stream.set_nonblocking(false);
                        let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
                        let shared = Arc::clone(&shared);
                        std::thread::spawn(move || {
                            handle_conn(stream, &shared);
                        });
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                        std::thread::sleep(Duration::from_millis(10));
                    }
                    Err(_) => break,
                }
            }
        });

        Self {
            base_url: format!("http://{addr}"),
            ws_closed,
            ws_connected,
            http_hits,
            sent_messages,
            skills_hit,
            delay_skills_ms,
            stop,
        }
    }
}

impl Drop for StubServer {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

fn handle_conn(mut stream: TcpStream, state: &StubState) {
    let mut reader = BufReader::new(stream.try_clone().unwrap());
    let mut req_line = String::new();
    if reader.read_line(&mut req_line).unwrap_or(0) == 0 {
        return;
    }
    let path = req_line.split_whitespace().nth(1).unwrap_or("/");
    let mut is_ws = false;
    let mut raw_headers = String::new();
    loop {
        let mut line = String::new();
        let n = reader.read_line(&mut line).unwrap_or(0);
        if n == 0 || line == "\r\n" || line == "\n" {
            break;
        }
        if line.to_ascii_lowercase().starts_with("upgrade:")
            && line.to_ascii_lowercase().contains("websocket")
        {
            is_ws = true;
        }
        raw_headers.push_str(&line);
    }

    if is_ws && path.starts_with("/api/ws") {
        let key = raw_headers
            .lines()
            .find_map(|l| {
                let (k, v) = l.split_once(':')?;
                k.trim()
                    .eq_ignore_ascii_case("sec-websocket-key")
                    .then(|| v.trim().to_owned())
            })
            .unwrap_or_default();
        let accept = tungstenite::handshake::derive_accept_key(key.as_bytes());
        let resp = format!(
            "HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: {accept}\r\n\r\n"
        );
        if stream.write_all(resp.as_bytes()).is_err() {
            return;
        }
        let mut ws = tungstenite::WebSocket::from_raw_socket(
            stream,
            tungstenite::protocol::Role::Server,
            None,
        );
        state.ws_connected.store(true, Ordering::Relaxed);
        loop {
            match ws.read() {
                Ok(Message::Text(text)) => {
                    if let Ok(v) = serde_json::from_str::<serde_json::Value>(&text)
                        && v["command"] == "send_message"
                        && let Some(content) = v["content"].as_str()
                    {
                        state.sent_messages.lock().unwrap().push(content.to_owned());
                    }
                }
                Ok(Message::Close(_)) | Err(_) => {
                    state.ws_closed.store(true, Ordering::Relaxed);
                    return;
                }
                Ok(_) => {}
            }
        }
    }

    state.http_hits.fetch_add(1, Ordering::Relaxed);
    if path.starts_with("/api/skills") {
        state.skills_hit.store(true, Ordering::Release);
        let delay = state.delay_skills_ms.load(Ordering::Relaxed);
        if delay > 0 {
            std::thread::sleep(Duration::from_millis(delay));
        }
    }
    if path.ends_with("/handoff/stream") {
        // Unread bytes would reset the connection before the answer is read.
        let length = raw_headers
            .lines()
            .find_map(|l| {
                let (k, v) = l.split_once(':')?;
                k.eq_ignore_ascii_case("content-length")
                    .then(|| v.trim().parse::<usize>().ok())?
            })
            .unwrap_or(0);
        let _ = std::io::Read::read_exact(&mut reader, &mut vec![0; length]);
        std::thread::sleep(Duration::from_millis(400));
    }
    let body = match path {
        "/api/bots" => state.bots_json.as_str(),
        "/api/health" => r#"{"version":"1.0","os":"linux"}"#,
        "/api/ui-state" => r#"{"revision":1,"bot_order":[]}"#,
        "/api/models" => r#"[{"id":"lantern/ember","name":"Ember","provider":"lantern"}]"#,
        "/api/projects" | "/api/sessions" => "[]",
        _ if path.ends_with("/handoff/stream") => {
            "{\"type\":\"done\",\"session\":{\"id\":\"sess-new\"}}\n"
        }
        _ if path.starts_with("/api/skills") => "[]",
        _ if path.contains("/messages") => "[]",
        _ => "{}",
    };
    let resp = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    let _ = stream.write_all(resp.as_bytes());
}

pub(crate) type UpdateFn = Box<dyn FnOnce(&mut State, Option<&mut rune::Tx>) + Send>;

fn drain_until(
    rx: &mpsc::Receiver<UpdateFn>,
    state: &mut State,
    mut done: impl FnMut(&State) -> bool,
) {
    let deadline = Instant::now() + PATIENCE;
    while !done(state) {
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            panic!("timed out waiting for expected state");
        }
        if let Ok(f) = rx.recv_timeout(left.min(Duration::from_millis(50))) {
            f(state, None);
        }
    }
}

pub(crate) fn server_entry(id: &str, name: &str, url: &str) -> Server {
    Server {
        id: id.into(),
        name: name.into(),
        base_url: url.into(),
        has_token: false,
        remember_token: false,
        extra: Default::default(),
    }
}

#[test]
fn store_path_preserves_legacy_http_and_separates_https() {
    let _ = isolated_state_dir();
    let http = store::path("http://127.0.0.1:4040").unwrap();
    let https = store::path("https://127.0.0.1:4040").unwrap();
    assert_eq!(http.file_name().unwrap(), "127-0-0-1-4040.json");
    assert_ne!(http, https);
}

#[test]
fn nothing_is_saved_once_the_server_is_left() {
    let _ = isolated_state_dir();
    let path = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join("servers-stop")
        .join(format!("{}.json", uuid::Uuid::new_v4()));
    let stop = std::sync::atomic::AtomicBool::new(true);
    store::save_unless(&path, &store::Saved::default(), &stop).unwrap();
    assert!(!path.exists());
    store::save(&path, &store::Saved::default()).unwrap();
    assert!(path.exists());
}

#[test]
fn switch_server_waits_for_pending_attachments_unless_forced() {
    let _ = isolated_state_dir();
    let a = StubServer::start("bot-a", "Alpha", "sess-a");
    let b = StubServer::start("bot-b", "Beta", "sess-b");
    let (unused_tx, _unused_rx) = mpsc::channel();
    let (upd_tx, upd_rx) = mpsc::channel();
    let updater = Updater::from_fn(move |f| {
        let _ = upd_tx.send(f);
    });

    let mut state = State::new("Server A".into(), unused_tx);
    state.servers = ServerList {
        selected: Some("a".into()),
        servers: vec![
            server_entry("a", "Server A", &a.base_url),
            server_entry("b", "Server B", &b.base_url),
        ],
        extra: Default::default(),
    };
    state.active_server_id = Some("a".into());
    state.updater = Some(updater.clone());
    let server_a = state.servers.servers[0].clone();
    state.connection = Some(connection::start_with_updater(
        updater,
        &mut state,
        Source::Daemon(Client::new(&a.base_url)),
        Some(&server_a),
        0,
        StartOptions {
            headless: true,
            ..Default::default()
        },
    ));

    let mut chat_att = ChatAttachments::default();
    chat_att.items.push(ComposerAttachment {
        id: "att-1".into(),
        name: "photo.png".into(),
        size: 100,
        kind: AttachmentKind::Preparing,
        phase: UploadPhase::Uploading,
        progress: 0.5,
        stored: None,
        upload_id: None,
    });
    // A failed one would be lost as well, so it counts.
    let mut failed = chat_att.items[0].clone();
    failed.id = "att-2".into();
    failed.phase = UploadPhase::Failed("too large".into());
    chat_att.items.push(failed);
    state.attachments.insert("sess-a".into(), chat_att);

    assert_eq!(
        state.switch_server("b"),
        SwitchOutcome::PendingAttachments { count: 2 }
    );
    assert_eq!(state.active_server_id.as_deref(), Some("a"));

    assert_eq!(state.switch_server_anyway("b"), SwitchOutcome::Switched);
    assert_eq!(state.active_server_id.as_deref(), Some("b"));
    assert!(state.attachments.is_empty());

    drain_until(&upd_rx, &mut state, |s| {
        s.bots.iter().any(|bot| bot.id == "bot-b")
    });
    state.connection.take();
}

#[test]
fn switch_server_isolates_bots_drafts_socket_and_late_replies() {
    let tmp = isolated_state_dir();

    let a = StubServer::start("bot-a", "Alpha", "sess-a");
    let b = StubServer::start("bot-b", "Beta", "sess-b");
    let (unused_tx, _unused_rx) = mpsc::channel();
    let (upd_tx, upd_rx) = mpsc::channel();
    let updater = Updater::from_fn(move |f| {
        let _ = upd_tx.send(f);
    });

    let servers_path = tmp
        .join("mahcode-app")
        .join(format!("servers-{}.json", uuid::Uuid::new_v4()));
    let list = ServerList {
        selected: Some("a".into()),
        servers: vec![
            server_entry("a", "Server A", &a.base_url),
            server_entry("b", "Server B", &b.base_url),
        ],
        extra: Default::default(),
    };
    servers::save(&servers_path, &list).unwrap();

    let mut state = State::new("Server A".into(), unused_tx);
    state.persist_in_headless = true;
    state.servers = list;
    state.servers_path = Some(servers_path.clone());
    state.active_server_id = Some("a".into());
    state.updater = Some(updater.clone());

    let server_a = state.servers.servers[0].clone();
    state.connection = Some(connection::start_with_updater(
        updater.clone(),
        &mut state,
        Source::Daemon(Client::new(&a.base_url)),
        Some(&server_a),
        0,
        StartOptions {
            headless: true,
            ..Default::default()
        },
    ));
    state.set_theme_pref(ThemePref::Dark);

    // Wait for server A's bots and WebSocket to come up.
    drain_until(&upd_rx, &mut state, |s| {
        s.bots.iter().any(|bot| bot.id == "bot-a") && a.ws_connected.load(Ordering::Relaxed)
    });
    state.select("bot-a");
    state.draft.text = "Draft strictly for A".into();

    // Switch to B.
    // Telemetry said by the server being left does not follow to the next one.
    state.live(mahcode_app::model::socket::Incoming::Messages(vec![
        mahcode_app::model::wire::parse(
            r#"{"kind":"event","type":"watchdog_status","session_id":"left","enabled":true}"#,
        )
        .unwrap(),
    ]));
    assert!(state.telemetry.knows("left"));
    assert_eq!(state.switch_server("b"), SwitchOutcome::Switched);
    assert!(!state.telemetry.knows("left"));
    assert_eq!(state.generation, 1);
    assert_eq!(state.dark, Some(true));
    assert!(state.bots.is_empty());
    assert!(state.draft.text.is_empty());
    assert!(state.drafts.is_empty());
    assert_eq!(servers::load(&servers_path).selected.as_deref(), Some("b"));

    // Server A's WebSocket must close promptly (within 2s).
    let close_deadline = Instant::now() + Duration::from_secs(2);
    while !a.ws_closed.load(Ordering::Relaxed) {
        assert!(
            Instant::now() < close_deadline,
            "server A socket was not closed within 2s"
        );
        std::thread::sleep(Duration::from_millis(20));
    }

    // Drain B's bots; confirm only B's bots are present and A's draft is never sent to B.
    drain_until(&upd_rx, &mut state, |s| {
        s.bots.iter().any(|bot| bot.id == "bot-b")
    });
    assert_eq!(state.bots.len(), 1);
    assert_eq!(state.bots[0].id, "bot-b");
    assert!(b.sent_messages.lock().unwrap().is_empty());

    // Inject a simulated late reply from generation 0 (server A) and verify it is ignored.
    let stale_gen = 0u64;
    let bot_count_before = state.bots.len();
    updater.update(move |s, _| {
        if s.generation == stale_gen {
            s.bots.clear();
        }
    });
    if let Ok(f) = upd_rx.recv_timeout(PATIENCE) {
        f(&mut state, None);
    }
    assert_eq!(state.bots.len(), bot_count_before);

    // Wait briefly for any requests already in flight at the instant of the switch to finish,
    // then verify server A receives zero further polling requests.
    std::thread::sleep(Duration::from_millis(200));
    let hits_after_settle = a.http_hits.load(Ordering::Relaxed);
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(a.http_hits.load(Ordering::Relaxed), hits_after_settle);

    // Switch back to A and verify the draft returned.
    assert_eq!(state.switch_server("a"), SwitchOutcome::Switched);
    assert_eq!(state.generation, 2);
    drain_until(&upd_rx, &mut state, |s| {
        s.bots.iter().any(|bot| bot.id == "bot-a")
    });
    state.select("bot-a");
    assert_eq!(state.draft.text, "Draft strictly for A");

    state.connection.take();
}

#[test]
fn a_handoff_that_ends_after_a_server_switch_opens_nothing() {
    let _ = isolated_state_dir();
    let a = StubServer::start("bot-a", "Alpha", "sess-a");
    let b = StubServer::start("bot-b", "Beta", "sess-b");
    let (unused_tx, _unused_rx) = mpsc::channel();
    let (upd_tx, upd_rx) = mpsc::channel();
    let updater = Updater::from_fn(move |f| {
        let _ = upd_tx.send(f);
    });
    let mut state = State::new("Server A".into(), unused_tx);
    state.servers = ServerList {
        selected: Some("a".into()),
        servers: vec![
            server_entry("a", "Server A", &a.base_url),
            server_entry("b", "Server B", &b.base_url),
        ],
        extra: Default::default(),
    };
    state.active_server_id = Some("a".into());
    state.updater = Some(updater.clone());
    let server_a = state.servers.servers[0].clone();
    state.connection = Some(connection::start_with_updater(
        updater,
        &mut state,
        Source::Daemon(Client::new(&a.base_url)),
        Some(&server_a),
        0,
        StartOptions {
            headless: true,
            ..Default::default()
        },
    ));
    drain_until(&upd_rx, &mut state, |s| {
        s.bots.iter().any(|bot| bot.id == "bot-a") && !s.models.is_empty()
    });
    state.select("bot-a");
    state.open_handoff();
    drain_until(&upd_rx, &mut state, |s| {
        s.handoff
            .dialog
            .as_ref()
            .is_some_and(|d| d.section.is_some())
    });
    state.confirm_handoff();
    assert!(state.handoff_locked("sess-a"));

    assert_eq!(state.switch_server("b"), SwitchOutcome::Switched);
    assert!(!state.handoff_locked("sess-a"));
    let settle = Instant::now() + Duration::from_millis(900);
    while Instant::now() < settle {
        if let Ok(f) = upd_rx.recv_timeout(Duration::from_millis(20)) {
            f(&mut state, None);
        }
        // Checked each time: the next list from B would wipe a row that did get in.
        assert!(state.overview.store.session("sess-new").is_none());
    }
    assert_ne!(state.chat_id().as_deref(), Some("sess-new"));
    state.connection.take();
}
