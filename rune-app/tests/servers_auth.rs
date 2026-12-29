//! Tests for `AuthGate`, HTTP/WebSocket refusal sharing, `State::auth`, and `State::reconnect()`.

use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::time::{Duration, Instant};

use mahcode_app::connection::{self, StartOptions, Updater};
use mahcode_app::model::api::Client;
use mahcode_app::model::auth::{
    self, AuthGate, AuthState, DEFAULT_RETRY_AFTER_S, TOKEN_REJECTED_MESSAGE,
};
use mahcode_app::model::composer_attachments::{
    AttachmentKind, ChatAttachments, ComposerAttachment, UploadPhase,
};
use mahcode_app::model::servers::{Server, ServerList, Token};
use mahcode_app::model::source::Source;
use mahcode_app::ui::State;

const PATIENCE: Duration = Duration::from_secs(5);

type UpdateFn = Box<dyn FnOnce(&mut State, Option<&mut rune::Tx>) + Send>;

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

fn read_request(stream: &mut TcpStream) -> (String, Vec<(String, String)>) {
    let mut reader = BufReader::new(stream.try_clone().unwrap());
    let mut req_line = String::new();
    let _ = reader.read_line(&mut req_line);
    let mut headers = Vec::new();
    loop {
        let mut line = String::new();
        let n = reader.read_line(&mut line).unwrap_or(0);
        if n == 0 || line == "\r\n" || line == "\n" {
            break;
        }
        if let Some((k, v)) = line.split_once(':') {
            headers.push((k.trim().to_ascii_lowercase(), v.trim().to_owned()));
        }
    }
    (req_line.trim().to_owned(), headers)
}

struct GateTestServer {
    base_url: String,
    hits: Arc<AtomicUsize>,
    stop: Arc<AtomicBool>,
}

impl GateTestServer {
    fn start(
        handler: impl Fn(&str, &[(String, String)], usize) -> (u16, Option<&'static str>, String)
        + Send
        + Sync
        + 'static,
    ) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        listener.set_nonblocking(true).unwrap();
        let hits = Arc::new(AtomicUsize::new(0));
        let stop = Arc::new(AtomicBool::new(false));
        let hits_c = Arc::clone(&hits);
        let stop_c = Arc::clone(&stop);
        let handler = Arc::new(handler);

        std::thread::spawn(move || {
            while !stop_c.load(Ordering::Relaxed) {
                match listener.accept() {
                    Ok((mut stream, _)) => {
                        let _ = stream.set_nonblocking(false);
                        let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
                        let hits_c = Arc::clone(&hits_c);
                        let handler = Arc::clone(&handler);
                        std::thread::spawn(move || {
                            let (req_line, headers) = read_request(&mut stream);
                            if req_line.is_empty() {
                                return;
                            }
                            let path = req_line.split_whitespace().nth(1).unwrap_or("/");
                            let is_ws = headers.iter().any(|(k, v)| {
                                k == "upgrade" && v.eq_ignore_ascii_case("websocket")
                            });
                            let n = hits_c.fetch_add(1, Ordering::Relaxed) + 1;
                            let (status, retry_after, body) = handler(path, &headers, n);
                            if is_ws && status == 101 {
                                let key = headers
                                    .iter()
                                    .find(|(k, _)| k == "sec-websocket-key")
                                    .map(|(_, v)| v.as_str())
                                    .unwrap_or_default();
                                let accept =
                                    tungstenite::handshake::derive_accept_key(key.as_bytes());
                                let resp = format!(
                                    "HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: {accept}\r\n\r\n"
                                );
                                let _ = stream.write_all(resp.as_bytes());
                                std::thread::sleep(Duration::from_millis(500));
                                return;
                            }
                            let reason = match status {
                                200 => "OK",
                                401 => "Unauthorized",
                                429 => "Too Many Requests",
                                _ => "Error",
                            };
                            let extra = match retry_after {
                                Some(v) => format!("Retry-After: {v}\r\n"),
                                None => String::new(),
                            };
                            let resp = format!(
                                "HTTP/1.1 {status} {reason}\r\n{extra}Content-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                                body.len()
                            );
                            let _ = stream.write_all(resp.as_bytes());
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
            hits,
            stop,
        }
    }
}

impl Drop for GateTestServer {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

fn server_entry(id: &str, name: &str, url: &str) -> Server {
    Server {
        id: id.into(),
        name: name.into(),
        base_url: url.into(),
        has_token: true,
        remember_token: true,
        extra: Default::default(),
    }
}

#[test]
fn retry_after_and_messages_match_spec() {
    let now = 1_700_000_000_000i64;
    let fallback = now + DEFAULT_RETRY_AFTER_S * 1000;
    assert_eq!(auth::parse_retry_after(None, now), fallback);
    assert_eq!(auth::parse_retry_after(Some(""), now), fallback);
    assert_eq!(auth::parse_retry_after(Some("0"), now), fallback);
    assert_eq!(auth::parse_retry_after(Some("-5"), now), fallback);
    assert_eq!(auth::parse_retry_after(Some("bogus"), now), fallback);
    assert_eq!(auth::parse_retry_after(Some("12"), now), now + 12_000);
    // HTTP-date in the future vs past.
    let future = chrono::DateTime::from_timestamp_millis(now + 90_000)
        .unwrap()
        .to_rfc2822();
    assert_eq!(auth::parse_retry_after(Some(&future), now), now + 90_000);
    let past = chrono::DateTime::from_timestamp_millis(now - 5_000)
        .unwrap()
        .to_rfc2822();
    assert_eq!(auth::parse_retry_after(Some(&past), now), fallback);

    assert_eq!(auth::format_retry_in(now + 15_000, now), "retry in 15 s");
    assert_eq!(auth::format_retry_in(now + 120_000, now), "retry in 2 min");
    assert_eq!(
        auth::throttled_message(now + 15_000, now),
        "Too many failed attempts — retry in 15 s"
    );
    assert_eq!(TOKEN_REJECTED_MESSAGE, "Token rejected — update the token");
}

#[test]
fn full_connection_against_401_server_hits_at_most_twice() {
    let srv = GateTestServer::start(|_, _, _| (401, None, r#"{"error":"unauthorized"}"#.into()));
    let (unused_tx, _unused_rx) = mpsc::channel();
    let (upd_tx, upd_rx) = mpsc::channel();
    let updater = Updater::from_fn(move |f| {
        let _ = upd_tx.send(f);
    });

    let mut state = State::new("Refusing".into(), unused_tx);
    let server = server_entry("ref", "Refusing", &srv.base_url);
    state.servers = ServerList {
        selected: Some("ref".into()),
        servers: vec![server.clone()],
        extra: Default::default(),
    };
    state.active_server_id = Some("ref".into());
    state.updater = Some(updater.clone());

    let conn = connection::start_with_updater(
        updater,
        &mut state,
        Source::Daemon(Client::with_token(&srv.base_url, Some(Token::new("bad")))),
        Some(&server),
        0,
        StartOptions {
            headless: true,
            ..Default::default()
        },
    );
    state.connection = Some(conn);

    drain_until(&upd_rx, &mut state, |s| s.auth == AuthState::TokenRejected);

    // Keep the full Connection alive for 2 seconds and drain any queued updates.
    let end = Instant::now() + Duration::from_secs(2);
    while Instant::now() < end {
        if let Ok(f) = upd_rx.recv_timeout(Duration::from_millis(50)) {
            f(&mut state, None);
        }
    }

    let total = srv.hits.load(Ordering::Relaxed);
    assert!(
        total <= 2,
        "expected at most 2 requests to 401 server, got {total}"
    );
    assert_eq!(state.auth, AuthState::TokenRejected);
    state.connection.take();
}

#[test]
fn http_429_with_retry_after_waits_then_allows_retry() {
    let seen = Arc::new(Mutex::new(Vec::<Instant>::new()));
    let seen_c = Arc::clone(&seen);
    let srv = GateTestServer::start(move |_, _, n| {
        seen_c.lock().unwrap().push(Instant::now());
        if n == 1 {
            (429, Some("1"), r#"{"error":"rate limited"}"#.into())
        } else {
            (200, None, "[]".into())
        }
    });

    let gate = Arc::new(AuthGate::new());
    let changes = Arc::new(Mutex::new(Vec::<AuthState>::new()));
    let changes_c = Arc::clone(&changes);
    gate.set_on_change(move |st| {
        changes_c.lock().unwrap().push(st);
    });
    let client = Client::with_token_and_gate(&srv.base_url, Some(Token::new("tok")), gate);

    // First call hits the server and receives 429; gate records the throttle.
    assert!(client.bots().is_err());
    // Immediate retry must be blocked locally without hitting the server.
    let err = client.bots().unwrap_err();
    assert!(
        err.starts_with("Too many failed attempts"),
        "unexpected error: {err}"
    );
    assert_eq!(srv.hits.load(Ordering::Relaxed), 1);

    // After Retry-After expires, the request succeeds.
    std::thread::sleep(Duration::from_millis(1100));
    assert_eq!(client.bots().unwrap(), vec![]);
    assert_eq!(srv.hits.load(Ordering::Relaxed), 2);
    let recorded = changes.lock().unwrap();
    assert!(matches!(
        recorded.first(),
        Some(AuthState::Throttled { .. })
    ));
    assert_eq!(recorded.last(), Some(&AuthState::Ok));
}

#[test]
fn ordinary_http_401_sets_state_auth_and_ignores_old_generation() {
    let srv = GateTestServer::start(|path, _, _| {
        if path.starts_with("/api/ws") {
            (101, None, String::new())
        } else {
            (401, None, r#"{"error":"bad token"}"#.into())
        }
    });

    let (unused_tx, _unused_rx) = mpsc::channel();
    let (upd_tx, upd_rx) = mpsc::channel();
    let updater = Updater::from_fn(move |f| {
        let _ = upd_tx.send(f);
    });

    let mut state = State::new("HttpOnly".into(), unused_tx);
    let gate = Arc::new(AuthGate::new());
    let client =
        Client::with_token_and_gate(&srv.base_url, Some(Token::new("bad")), Arc::clone(&gate));
    let generation = 5u64;
    state.generation = generation;
    let auth_updater = updater.clone();
    gate.set_on_change(move |st| {
        auth_updater.update(move |s, _| {
            if s.generation == generation {
                s.auth = st;
            }
        });
    });

    assert!(client.bots().is_err());
    drain_until(&upd_rx, &mut state, |s| s.auth == AuthState::TokenRejected);

    // Simulate a late Ok from an older generation: must not clear TokenRejected.
    let stale_gen = 4u64;
    updater.update(move |s, _| {
        if s.generation == stale_gen {
            s.auth = AuthState::Ok;
        }
    });
    if let Ok(f) = upd_rx.recv_timeout(PATIENCE) {
        f(&mut state, None);
    }
    assert_eq!(state.auth, AuthState::TokenRejected);
}

#[test]
fn reconnect_with_new_token_brings_bots_and_keeps_draft_and_attachments() {
    let srv = GateTestServer::start(|path, headers, _| {
        let auth = headers
            .iter()
            .find(|(k, _)| k == "authorization")
            .map(|(_, v)| v.as_str());
        if auth != Some("Bearer good-tok") {
            return (401, None, r#"{"error":"unauthorized"}"#.into());
        }
        if path.starts_with("/api/ws") {
            return (101, None, String::new());
        }
        let body = match path {
            "/api/bots" => {
                r#"[{"id":"bot-1","session_id":"sess-1","name":"Helper","status":"idle"}]"#
            }
            "/api/ui-state" => r#"{"revision":1,"bot_order":[]}"#,
            "/api/health" => r#"{"version":"1.0","os":"linux"}"#,
            _ => "[]",
        };
        (200, None, body.into())
    });

    let (unused_tx, _unused_rx) = mpsc::channel();
    let (upd_tx, upd_rx) = mpsc::channel();
    let updater = Updater::from_fn(move |f| {
        let _ = upd_tx.send(f);
    });

    let mut state = State::new("TokenServer".into(), unused_tx);
    let server = server_entry("tok", "TokenServer", &srv.base_url);
    state.servers = ServerList {
        selected: Some("tok".into()),
        servers: vec![server.clone()],
        extra: Default::default(),
    };
    state.active_server_id = Some("tok".into());
    state.updater = Some(updater.clone());
    state
        .token_vault
        .write("tok", &Token::new("bad-tok"))
        .unwrap();

    let conn = connection::start_with_updater(
        updater,
        &mut state,
        Source::Daemon(Client::with_token(
            &srv.base_url,
            Some(Token::new("bad-tok")),
        )),
        Some(&server),
        0,
        StartOptions {
            headless: true,
            ..Default::default()
        },
    );
    state.connection = Some(conn);

    drain_until(&upd_rx, &mut state, |s| s.auth == AuthState::TokenRejected);

    // User has a draft, an attachment, and an outbox item.
    state.apply(mahcode_app::ui::Reply::Bots(Ok(
        mahcode_app::model::api::parse_bots(
            r#"[{"id":"bot-1","session_id":"sess-1","name":"Helper","status":"idle"}]"#,
        )
        .unwrap(),
    )));
    state.select("bot-1");
    state.draft.text = "keep this draft".into();
    let mut chat_att = ChatAttachments::default();
    chat_att.items.push(ComposerAttachment {
        id: "att-1".into(),
        name: "note.txt".into(),
        size: 12,
        kind: AttachmentKind::Preparing,
        phase: UploadPhase::Uploading,
        progress: 0.25,
        stored: None,
        upload_id: None,
    });
    state.attachments.insert("sess-1".into(), chat_att);

    // Update the token and reconnect.
    state
        .token_vault
        .write("tok", &Token::new("good-tok"))
        .unwrap();
    assert!(state.reconnect());
    assert_eq!(state.auth, AuthState::Ok);

    drain_until(&upd_rx, &mut state, |s| {
        s.bots.iter().any(|b| b.id == "bot-1")
    });
    assert_eq!(state.selected.as_deref(), Some("bot-1"));
    assert_eq!(state.draft.text, "keep this draft");
    // The upload went down with the old connection; it starts over with the next send.
    assert_eq!(
        state.attachments["sess-1"].items[0].phase,
        UploadPhase::Ready
    );
    assert_eq!(state.pending_attachments_count(), 1);
    assert_eq!(state.auth, AuthState::Ok);

    state.connection.take();
}

/// A vault that answers late, like a keychain that asks to be unlocked first.
struct LateVault(Option<&'static str>);

impl mahcode_app::model::servers::TokenVault for LateVault {
    fn read(&self, _: &str) -> Result<Option<Token>, String> {
        std::thread::sleep(Duration::from_millis(300));
        Ok(self.0.map(Token::new))
    }
    fn write(&self, _: &str, _: &Token) -> Result<(), String> {
        Ok(())
    }
    fn delete(&self, _: &str) -> Result<(), String> {
        Ok(())
    }
}

/// Connects to a server whose token is only in the vault. Returns the state once `done` says so,
/// and how many requests came without the right token.
fn open_with_late_vault(token: Option<&'static str>, done: fn(&State) -> bool) -> (State, usize) {
    let bad = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let bad_c = Arc::clone(&bad);
    let srv = GateTestServer::start(move |path, headers, _| {
        if !headers
            .iter()
            .any(|(k, v)| k == "authorization" && v == "Bearer good-tok")
        {
            bad_c.fetch_add(1, Ordering::Relaxed);
            return (401, None, "{}".into());
        }
        match path {
            p if p.starts_with("/api/ws") => (101, None, String::new()),
            "/api/bots" => (
                200,
                None,
                r#"[{"id":"bot-1","session_id":"sess-1","name":"Helper","status":"idle"}]"#.into(),
            ),
            _ => (200, None, "[]".into()),
        }
    });
    let (unused_tx, _unused_rx) = mpsc::channel();
    let (upd_tx, upd_rx) = mpsc::channel();
    let mut state = State::new("Current".into(), unused_tx);
    state.updater = Some(Updater::from_fn(move |f| {
        let _ = upd_tx.send(f);
    }));
    state.set_token_vault(Arc::new(LateVault(token)));
    let mut server = server_entry("tok", "TokenServer", &srv.base_url);
    server.has_token = true;
    server.remember_token = true;
    state.servers.servers.push(server);
    let before = std::time::Instant::now();
    state.switch_server_anyway("tok");
    assert!(before.elapsed() < Duration::from_millis(150));
    drain_until(&upd_rx, &mut state, done);
    state.connection.take();
    (state, bad.load(Ordering::Relaxed))
}

#[test]
fn nothing_is_sent_before_the_token_is_there() {
    let (state, bad) = open_with_late_vault(Some("good-tok"), |s| !s.bots.is_empty());
    assert_eq!(bad, 0);
    assert_eq!(state.auth, AuthState::Ok);
    assert!(state.server_error.is_none());
}

#[test]
fn a_token_the_vault_lost_is_asked_for_without_a_request() {
    let (state, bad) = open_with_late_vault(None, |s| s.auth == AuthState::TokenRejected);
    assert_eq!(bad, 0);
    assert!(state.server_error.is_some());
}
