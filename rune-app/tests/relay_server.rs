//! Tests for talking to a daemon over a `RelayChannel` (HTTP middleware, virtual WebSocket,
//! full `Connection` lifecycle).

mod relay_support;

use std::io::{BufRead, BufReader};
use std::net::TcpListener;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::time::{Duration, Instant};

use mahcode_app::connection::{self, StartOptions, Updater};
use mahcode_app::model::api::{Client, PAGE_SIZE};
use mahcode_app::model::auth::{AuthGate, AuthState};
use mahcode_app::model::relay::RelayChannel;
use mahcode_app::model::relay::proto::ids::{b64std, b64std_decode};
use mahcode_app::model::relay::proto::inner::Inner;
use mahcode_app::model::relay::proto::noise::Purpose;
use mahcode_app::model::socket::{Incoming, Socket};
use mahcode_app::model::source::Source;
use mahcode_app::model::wire::Command;
use mahcode_app::ui::State;
use relay_support::{AcceptAction, FakeRelay, TEST_MACHINE_ID, default_accept};

type UpdateFn = Box<dyn FnOnce(&mut State, Option<&mut rune::Tx>) + Send>;

const PATIENCE: Duration = Duration::from_secs(5);

fn relay_base(relay: &FakeRelay) -> String {
    format!("{}/v1/connect/{}", relay.url, relay.machine_id)
}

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

fn make_message_json(n: usize) -> serde_json::Value {
    serde_json::json!({
        "id": format!("msg-{n}"),
        "role": "user",
        "content": format!("hello {n}"),
        "timestamp": "2026-01-01T00:00:00Z"
    })
}

#[test]
fn full_connection_loads_bots_and_delivers_live_message_via_relay() {
    let bots_body = r#"[{"id":"bot-r","session_id":"sess-r","name":"RelayBot","status":"idle"}]"#;
    let ws_peer = Arc::new(Mutex::new(None::<(u32, Arc<relay_support::PeerHandle>)>));
    let ws_peer_c = Arc::clone(&ws_peer);

    let relay = FakeRelay::start(
        Purpose::Connect,
        TEST_MACHINE_ID,
        default_accept(),
        None,
        Arc::new(move |msg, peer| match msg {
            Inner::HttpRequest { id, path, .. } => {
                let body = match path.as_str() {
                    "/api/bots" => bots_body,
                    "/api/health" => r#"{"version":"1.0","os":"linux"}"#,
                    "/api/ui-state" => r#"{"revision":1,"bot_order":[]}"#,
                    "/api/models" => "[]",
                    p if p.contains("/messages") => "[]",
                    _ => "{}",
                };
                let _ = peer.send(&Inner::HttpResponse {
                    id,
                    status: 200,
                    headers: vec![("content-type".into(), "application/json".into())],
                    body: Some(body.to_owned()),
                    body_b64: None,
                });
            }
            Inner::WsOpen { id, path, .. } => {
                if path == "/api/ws" {
                    *ws_peer_c.lock().unwrap() = Some((id, Arc::clone(&peer)));
                    let _ = peer.send(&Inner::WsOpened {
                        id,
                        protocol: None,
                    });
                }
            }
            _ => {}
        }),
    );

    let gate = Arc::new(AuthGate::for_relay());
    let channel = RelayChannel::start(relay.info(), relay.secrets(), Arc::clone(&gate), None);
    let client = Client::through_relay(&relay_base(&relay), Arc::clone(&channel), gate);
    assert!(client.token().is_none());

    let (unused_tx, _unused_rx) = mpsc::channel();
    let (upd_tx, upd_rx) = mpsc::channel();
    let updater = Updater::from_fn(move |f| {
        let _ = upd_tx.send(f);
    });
    let mut state = State::new("RelayTest".into(), unused_tx);
    state.updater = Some(updater.clone());

    let conn = connection::start_with_updater(
        updater,
        &mut state,
        Source::Daemon(client),
        None,
        0,
        StartOptions {
            headless: true,
            ..Default::default()
        },
    );
    state.connection = Some(conn);

    drain_until(&upd_rx, &mut state, |s| {
        s.bots.iter().any(|b| b.id == "bot-r") && s.online
    });
    state.select("bot-r");
    drain_until(&upd_rx, &mut state, |s| s.chat().is_some());

    // Push a live message event over the virtual WebSocket.
    let (ws_id, peer) = ws_peer.lock().unwrap().clone().expect("virtual ws open");
    let event = serde_json::json!({
        "kind": "event",
        "type": "token_delta",
        "session_id": "sess-r",
        "message_id": "live-1",
        "delta": "hi over relay"
    });
    let _ = peer.send(&Inner::WsMessage {
        id: ws_id,
        text: Some(event.to_string()),
        binary_b64: None,
    });

    drain_until(&upd_rx, &mut state, |s| {
        s.chats.get("sess-r").is_some_and(|c| {
            c.transcript
                .messages
                .iter()
                .any(|m| m.id == "live-1" && m.content.contains("hi over relay"))
        })
    });

    state.connection.take();
}

#[test]
fn relay_socket_resends_watch_after_disconnect() {
    let watches = Arc::new(Mutex::new(Vec::<String>::new()));
    let watches_c = Arc::clone(&watches);
    let open_count = Arc::new(AtomicUsize::new(0));
    let open_count_c = Arc::clone(&open_count);
    let first_peer = Arc::new(Mutex::new(None::<Arc<relay_support::PeerHandle>>));
    let first_peer_c = Arc::clone(&first_peer);

    let relay = FakeRelay::start(
        Purpose::Connect,
        TEST_MACHINE_ID,
        default_accept(),
        None,
        Arc::new(move |msg, peer| match msg {
            Inner::WsOpen { id, .. } => {
                let n = open_count_c.fetch_add(1, Ordering::SeqCst) + 1;
                if n == 1 {
                    *first_peer_c.lock().unwrap() = Some(Arc::clone(&peer));
                }
                let _ = peer.send(&Inner::WsOpened {
                    id,
                    protocol: None,
                });
            }
            Inner::WsMessage {
                text: Some(text), ..
            } => {
                if let Ok(v) = serde_json::from_str::<serde_json::Value>(&text)
                    && v["command"] == "watch"
                    && let Some(sid) = v["session_ids"][0].as_str()
                {
                    watches_c.lock().unwrap().push(sid.to_owned());
                }
            }
            _ => {}
        }),
    );

    let gate = Arc::new(AuthGate::for_relay());
    let channel = RelayChannel::start(relay.info(), relay.secrets(), Arc::clone(&gate), None);
    let (ev_tx, ev_rx) = mpsc::channel();
    let sock = Socket::start_through_relay(Arc::clone(&channel), gate, move |ev| {
        let _ = ev_tx.send(ev);
    })
    .unwrap();

    sock.send(Command::Watch {
        session_ids: vec!["sess-watch".into()],
    });

    // Wait for first Up and Watch.
    let deadline = Instant::now() + PATIENCE;
    while Instant::now() < deadline {
        if let Ok(Incoming::Up) = ev_rx.recv_timeout(Duration::from_millis(50)) {
            break;
        }
    }
    let deadline = Instant::now() + PATIENCE;
    while watches.lock().unwrap().is_empty() && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(watches.lock().unwrap().as_slice(), &["sess-watch"]);

    // Break the connection from the relay side.
    if let Some(peer) = first_peer.lock().unwrap().take() {
        peer.drop_tcp();
    }

    // Wait for Watch to be sent again after reconnect.
    let deadline = Instant::now() + PATIENCE;
    while watches.lock().unwrap().len() < 2 && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(watches.lock().unwrap().len() >= 2);
    assert_eq!(watches.lock().unwrap()[1], "sess-watch");

    let drop_start = Instant::now();
    drop(sock);
    channel.close();
    assert!(drop_start.elapsed() < Duration::from_millis(200));
}

#[test]
fn relay_messages_requests_one_extra_for_has_more() {
    let seen_paths = Arc::new(Mutex::new(Vec::<String>::new()));
    let seen_c = Arc::clone(&seen_paths);

    let relay = FakeRelay::start(
        Purpose::Connect,
        TEST_MACHINE_ID,
        default_accept(),
        None,
        Arc::new(move |msg, peer| {
            if let Inner::HttpRequest { id, path, .. } = msg {
                seen_c.lock().unwrap().push(path.clone());
                let count = if path.contains("before=oldest") {
                    PAGE_SIZE
                } else {
                    PAGE_SIZE + 1
                };
                let msgs: Vec<_> = (0..count).map(make_message_json).collect();
                let _ = peer.send(&Inner::HttpResponse {
                    id,
                    status: 200,
                    headers: vec![("content-type".into(), "application/json".into())],
                    body: Some(serde_json::to_string(&msgs).unwrap()),
                    body_b64: None,
                });
            }
        }),
    );

    let gate = Arc::new(AuthGate::for_relay());
    let channel = RelayChannel::start(relay.info(), relay.secrets(), Arc::clone(&gate), None);
    let client = Client::through_relay(&relay_base(&relay), Arc::clone(&channel), gate);

    let page1 = client.messages("s1", None).unwrap();
    assert!(page1.has_more);
    assert_eq!(page1.messages.len(), PAGE_SIZE);
    // Oldest surplus (msg-0) was dropped; first message is msg-1.
    assert_eq!(page1.messages[0].id, "msg-1");

    let page2 = client.messages("s1", Some("oldest")).unwrap();
    assert!(!page2.has_more);
    assert_eq!(page2.messages.len(), PAGE_SIZE);

    let paths = seen_paths.lock().unwrap();
    assert!(paths[0].contains(&format!("limit={}", PAGE_SIZE + 1)));
    assert!(paths[1].contains(&format!("limit={}", PAGE_SIZE + 1)));
    channel.close();
}

#[test]
fn relay_post_body_and_binary_picture_arrive_intact() {
    let seen_post = Arc::new(Mutex::new(None::<(String, Vec<String>, Vec<u8>)>));
    let seen_post_c = Arc::clone(&seen_post);
    let png_bytes: Vec<u8> = vec![0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0xff, 0x00, 0x7f];
    let png_c = png_bytes.clone();

    let relay = FakeRelay::start(
        Purpose::Connect,
        TEST_MACHINE_ID,
        default_accept(),
        None,
        Arc::new(move |msg, peer| {
            if let Inner::HttpRequest {
                id,
                method,
                path,
                headers,
                body,
                body_b64,
            } = msg
            {
                if method == "PUT" && path == "/api/models/favorites" {
                    let raw = match (body, body_b64) {
                        (Some(t), _) => t.into_bytes(),
                        (None, Some(b)) => b64std_decode(&b).unwrap_or_default(),
                        (None, None) => Vec::new(),
                    };
                    let header_names: Vec<String> = headers.into_iter().map(|(k, _)| k).collect();
                    *seen_post_c.lock().unwrap() = Some((path, header_names, raw));
                    let _ = peer.send(&Inner::HttpResponse {
                        id,
                        status: 200,
                        headers: vec![("content-type".into(), "application/json".into())],
                        body: Some("{}".into()),
                        body_b64: None,
                    });
                } else if method == "GET" && path.contains("/attachments/pic.png") {
                    let _ = peer.send(&Inner::HttpResponse {
                        id,
                        status: 200,
                        headers: vec![("content-type".into(), "image/png".into())],
                        body: None,
                        body_b64: Some(b64std(&png_c)),
                    });
                }
            }
        }),
    );

    let gate = Arc::new(AuthGate::for_relay());
    let channel = RelayChannel::start(relay.info(), relay.secrets(), Arc::clone(&gate), None);
    let client = Client::through_relay(&relay_base(&relay), Arc::clone(&channel), gate);

    client.set_favorites(&["m1".into(), "m2".into()]).unwrap();
    let (path, header_names, raw) = seen_post.lock().unwrap().take().expect("PUT received");
    assert_eq!(path, "/api/models/favorites");
    assert!(!header_names.iter().any(|h| h == "authorization"));
    let parsed: serde_json::Value = serde_json::from_slice(&raw).unwrap();
    assert_eq!(parsed, serde_json::json!({ "models": ["m1", "m2"] }));

    let got = client.attachment("s1", "pic.png", 1024).unwrap();
    assert_eq!(got, png_bytes);
    channel.close();
}

#[test]
fn daemon_401_inside_channel_sets_state_auth() {
    let relay = FakeRelay::start(
        Purpose::Connect,
        TEST_MACHINE_ID,
        default_accept(),
        None,
        Arc::new(move |msg, peer| {
            if let Inner::HttpRequest { id, .. } = msg {
                let _ = peer.send(&Inner::HttpResponse {
                    id,
                    status: 401,
                    headers: vec![("content-type".into(), "application/json".into())],
                    body: Some(r#"{"error":"unauthorized"}"#.into()),
                    body_b64: None,
                });
            }
        }),
    );

    let gate = Arc::new(AuthGate::for_relay());
    let (unused_tx, _unused_rx) = mpsc::channel();
    let (upd_tx, upd_rx) = mpsc::channel();
    let updater = Updater::from_fn(move |f| {
        let _ = upd_tx.send(f);
    });
    let mut state = State::new("Relay401".into(), unused_tx);
    let auth_updater = updater.clone();
    gate.set_on_change(move |st| {
        auth_updater.update(move |s, _| {
            s.auth = st;
        });
    });

    let channel = RelayChannel::start(relay.info(), relay.secrets(), Arc::clone(&gate), None);
    let client = Client::through_relay(&relay_base(&relay), Arc::clone(&channel), gate);

    assert!(client.bots().is_err());
    drain_until(&upd_rx, &mut state, |s| s.auth == AuthState::TokenRejected);
    channel.close();
}

#[test]
fn relay_4401_rejects_and_stops_reconnecting() {
    let relay = FakeRelay::start(
        Purpose::Connect,
        TEST_MACHINE_ID,
        Arc::new(|_, _| AcceptAction::Close(4401, "revoked".into())),
        None,
        Arc::new(|_, _| {}),
    );

    let gate = Arc::new(AuthGate::for_relay());
    let channel = RelayChannel::start(relay.info(), relay.secrets(), Arc::clone(&gate), None);
    let client = Client::through_relay(&relay_base(&relay), Arc::clone(&channel), gate);

    let (unused_tx, _unused_rx) = mpsc::channel();
    let (upd_tx, upd_rx) = mpsc::channel();
    let updater = Updater::from_fn(move |f| {
        let _ = upd_tx.send(f);
    });
    let mut state = State::new("Revoked".into(), unused_tx);
    state.updater = Some(updater.clone());
    let conn = connection::start_with_updater(
        updater,
        &mut state,
        Source::Daemon(client),
        None,
        0,
        StartOptions {
            headless: true,
            ..Default::default()
        },
    );
    state.connection = Some(conn);

    drain_until(&upd_rx, &mut state, |s| s.auth == AuthState::TokenRejected);
    let count_at_reject = relay.connection_count();
    let end = Instant::now() + Duration::from_millis(1500);
    while Instant::now() < end {
        if let Ok(f) = upd_rx.recv_timeout(Duration::from_millis(50)) {
            f(&mut state, None);
        }
    }
    assert!(
        relay.connection_count() <= count_at_reject + 1,
        "too many reconnect attempts after 4401: {} -> {}",
        count_at_reject,
        relay.connection_count()
    );
    state.connection.take();
}

#[test]
fn dropping_connection_with_pending_requests_returns_quickly() {
    let relay = FakeRelay::start(
        Purpose::Connect,
        TEST_MACHINE_ID,
        default_accept(),
        None,
        Arc::new(|_, _| {
            // Intentionally never reply to HTTP requests or WsOpen.
        }),
    );

    let gate = Arc::new(AuthGate::for_relay());
    let channel = RelayChannel::start(relay.info(), relay.secrets(), Arc::clone(&gate), None);
    let client = Client::through_relay(&relay_base(&relay), Arc::clone(&channel), gate);

    let (unused_tx, _unused_rx) = mpsc::channel();
    let (upd_tx, _upd_rx) = mpsc::channel();
    let updater = Updater::from_fn(move |f| {
        let _ = upd_tx.send(f);
    });
    let mut state = State::new("Hung".into(), unused_tx);
    let conn = connection::start_with_updater(
        updater,
        &mut state,
        Source::Daemon(client.clone()),
        None,
        0,
        StartOptions {
            headless: true,
            ..Default::default()
        },
    );
    state.connection = Some(conn);

    let req_handle = std::thread::spawn(move || client.bots());
    std::thread::sleep(Duration::from_millis(100));

    let start = Instant::now();
    state.connection.take();
    assert!(
        start.elapsed() < Duration::from_millis(500),
        "drop took {:?}",
        start.elapsed()
    );
    let err = req_handle.join().unwrap().unwrap_err();
    assert_eq!(err, "Disconnected");
}

#[test]
fn relay_client_never_hits_base_url_as_direct_http() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let http_hits = Arc::new(AtomicUsize::new(0));
    let hits_c = Arc::clone(&http_hits);
    let stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let stop_c = Arc::clone(&stop);
    listener.set_nonblocking(true).unwrap();
    let handle = std::thread::spawn(move || {
        while !stop_c.load(Ordering::Acquire) {
            match listener.accept() {
                Ok((stream, _)) => {
                    let mut line = String::new();
                    let _ = BufReader::new(stream).read_line(&mut line);
                    hits_c.fetch_add(1, Ordering::Relaxed);
                }
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                    std::thread::sleep(Duration::from_millis(10));
                }
                Err(_) => break,
            }
        }
    });

    // Point the relay info at a dead port so the channel cannot connect, while base URL points at
    // our plain HTTP listener. The relay middleware must never fall through to `next.handle`.
    let info = mahcode_app::model::relay::RelayInfo {
        relay_url: format!("http://127.0.0.1:1"),
        machine_id: TEST_MACHINE_ID.to_owned(),
        daemon_key: "AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA".to_owned(),
        device_id: "dev".to_owned(),
    };
    let secrets = mahcode_app::model::relay::RelaySecrets {
        client_token: "tok".to_owned(),
        device_private_key: "AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA".to_owned(),
    };
    let gate = Arc::new(AuthGate::for_relay());
    let channel = RelayChannel::start(info, secrets, Arc::clone(&gate), None);
    let base = format!("http://{addr}/v1/connect/{TEST_MACHINE_ID}");
    let client = Client::through_relay(&base, Arc::clone(&channel), gate);

    let _ = client.bots();
    let _ = client.health();
    channel.close();
    stop.store(true, Ordering::Release);
    let _ = handle.join();
    assert_eq!(http_hits.load(Ordering::Relaxed), 0);
}
