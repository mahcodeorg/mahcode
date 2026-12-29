//! Tests for background server probes (`model::probes`) and the pure row model (`model::server_rows`).

use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::time::{Duration, Instant};

use mahcode_app::model::auth::AuthState;
use mahcode_app::model::probes::{self, Probe, ProbeTarget, ProbeWorker};
use mahcode_app::model::server_rows::{RowStatus, row_label, row_status, server_rows, status_text};
use mahcode_app::model::servers::{Server, ServerList, Token};
use mahcode_app::ui::State;

fn direct(id: &str, name: &str, url: &str) -> Server {
    Server {
        id: id.into(),
        name: name.into(),
        base_url: url.into(),
        has_token: false,
        remember_token: false,
        extra: Default::default(),
    }
}

fn relay(id: &str, name: &str) -> Server {
    let mut extra = std::collections::BTreeMap::new();
    extra.insert("kind".into(), serde_json::json!("relay"));
    Server {
        id: id.into(),
        name: name.into(),
        base_url: format!("wss://relay.example/v1/connect/{id}"),
        has_token: true,
        remember_token: true,
        extra,
    }
}

fn target(id: &str, has_token: bool, token: Option<&str>, relay: bool) -> ProbeTarget {
    ProbeTarget {
        id: id.into(),
        base_url: format!("http://{id}.example:4040"),
        token: token.map(Token::new),
        has_token,
        relay,
    }
}

#[test]
fn row_status_precedence_matches_web_spec() {
    // Active server maps online/connecting.
    assert_eq!(
        row_status(true, AuthState::Ok, true, None, false),
        RowStatus::Connected
    );
    assert_eq!(
        row_status(true, AuthState::Ok, false, None, false),
        RowStatus::Connecting
    );
    // Auth problems always win (Error).
    assert_eq!(
        row_status(true, AuthState::TokenRejected, true, None, false),
        RowStatus::Error
    );
    assert_eq!(
        row_status(
            false,
            AuthState::Throttled { until_ms: 999 },
            false,
            Some(Probe::Ok),
            false
        ),
        RowStatus::Error
    );
    // Background probes and defaults.
    assert_eq!(
        row_status(false, AuthState::Ok, false, Some(Probe::Ok), false),
        RowStatus::Connected
    );
    assert_eq!(
        row_status(false, AuthState::Ok, false, Some(Probe::Unreachable), false),
        RowStatus::Error
    );
    assert_eq!(
        row_status(false, AuthState::Ok, false, Some(Probe::Rejected), false),
        RowStatus::Error
    );
    assert_eq!(
        row_status(false, AuthState::Ok, false, None, false),
        RowStatus::Idle
    );
    assert_eq!(
        row_status(false, AuthState::Ok, false, Some(Probe::Ok), true),
        RowStatus::Idle
    );
}

#[test]
fn row_label_strips_via_relay_suffix() {
    assert_eq!(row_label("Home (via relay)"), "Home");
    assert_eq!(row_label("Office (VIA RELAY)  "), "Office");
    assert_eq!(row_label("Local"), "Local");
    assert_eq!(row_label("(via relay)"), "(via relay)");
}

#[test]
fn server_rows_orders_shortcuts_labels_and_auth_text() {
    let (tx, _rx) = mpsc::channel();
    let mut state = State::new("Main".into(), tx);
    state.servers = ServerList {
        selected: Some("b".into()),
        servers: vec![
            direct("a", "Main", "http://a.example:4040"),
            direct("b", "Oracle", "http://b.example:4040"),
            relay("c", "c (via relay)"),
        ],
        extra: Default::default(),
    };
    state.active_server_id = Some("b".into());
    state.online = true;
    state.probes.insert("a".into(), Probe::Unreachable);

    let rows = server_rows(&state);
    assert_eq!(rows.len(), 3);
    assert_eq!(rows[0].id, "a");
    assert_eq!(rows[0].status, RowStatus::Error);
    assert_eq!(rows[0].status_text, "unreachable");
    assert_eq!(rows[0].shortcut, Some(1));
    assert!(!rows[0].active);

    assert_eq!(rows[1].id, "b");
    assert_eq!(rows[1].status, RowStatus::Connected);
    assert_eq!(rows[1].status_text, "connected");
    assert_eq!(rows[1].shortcut, Some(2));
    assert!(rows[1].active);

    assert_eq!(rows[2].id, "c");
    assert_eq!(rows[2].name, "c");
    assert!(rows[2].relay);
    assert_eq!(rows[2].status, RowStatus::Idle);
    assert_eq!(rows[2].status_text, "status unknown");
    assert_eq!(rows[2].shortcut, Some(3));

    // Auth status texts.
    assert_eq!(
        status_text(RowStatus::Error, AuthState::TokenRejected),
        "token rejected"
    );
    assert_eq!(
        status_text(RowStatus::Error, AuthState::Throttled { until_ms: 1 }),
        "locked out"
    );
}

#[test]
fn server_rows_caps_shortcuts_at_nine_and_prepends_ephemeral_url() {
    let (tx, _rx) = mpsc::channel();
    let mut state = State::new("host.example:4040".into(), tx);
    state.active_server_id = None;
    state.online = false;
    state.servers.servers = (0..10)
        .map(|i| direct(&format!("s{i}"), &format!("S{i}"), "http://host.example"))
        .collect();

    let rows = server_rows(&state);
    assert_eq!(rows.len(), 11);
    assert_eq!(rows[0].id, "");
    assert_eq!(rows[0].name, "host.example:4040");
    assert!(rows[0].active);
    assert_eq!(rows[0].status, RowStatus::Connecting);
    assert_eq!(rows[0].shortcut, Some(1));
    assert_eq!(rows[8].shortcut, Some(9));
    assert_eq!(rows[9].shortcut, None);
    assert_eq!(rows[10].shortcut, None);
}

#[test]
fn probe_helpers_skip_relay_and_missing_tokens() {
    assert!(probes::is_probeable(
        &direct("a", "A", "http://a.example"),
        false
    ));
    assert!(!probes::is_probeable(&relay("r", "R (via relay)"), true));
    let mut with_tok = direct("t", "T", "https://t.example");
    with_tok.has_token = true;
    assert!(!probes::is_probeable(&with_tok, false));
    assert!(probes::is_probeable(&with_tok, true));
}

#[test]
fn probe_worker_skips_unfocused_rejected_relay_missing_token_and_unchanged() {
    let calls = Arc::new(Mutex::new(Vec::<String>::new()));
    let calls_c = Arc::clone(&calls);
    let results = Arc::new(Mutex::new(Vec::<(String, Probe)>::new()));
    let results_c = Arc::clone(&results);
    let (ev_tx, ev_rx) = mpsc::channel();

    let probe_fn: probes::ProbeFn = Arc::new(move |t| {
        calls_c.lock().unwrap().push(t.id.clone());
        if t.id == "bad" {
            Probe::Rejected
        } else {
            Probe::Ok
        }
    });

    let worker = ProbeWorker::start_with(
        Duration::from_millis(80),
        false,
        probe_fn,
        move |id, res| {
            results_c.lock().unwrap().push((id.clone(), res));
            let _ = ev_tx.send((id, res));
        },
    );

    worker.set_targets(vec![
        target("ok", false, None, false),
        target("bad", false, None, false),
        target("rel", true, Some("tok"), true),
        target("notok", true, None, false),
    ]);
    std::thread::sleep(Duration::from_millis(120));
    // Unfocused: nothing should have run.
    assert!(calls.lock().unwrap().is_empty());

    // Focus: runs "ok" and "bad" right away, skips "rel" and "notok".
    worker.set_focused(true);
    let mut seen = Vec::new();
    while seen.len() < 2 {
        seen.push(ev_rx.recv_timeout(Duration::from_secs(2)).unwrap());
    }
    assert!(seen.contains(&("ok".into(), Probe::Ok)));
    assert!(seen.contains(&("bad".into(), Probe::Rejected)));

    // Wait a couple intervals: "bad" must not be probed again; "ok" unchanged must not re-emit.
    std::thread::sleep(Duration::from_millis(260));
    let called = calls.lock().unwrap().clone();
    assert_eq!(called.iter().filter(|id| *id == "bad").count(), 1);
    assert!(called.iter().filter(|id| *id == "ok").count() >= 2);
    assert!(!called.contains(&"rel".to_owned()));
    assert!(!called.contains(&"notok".to_owned()));
    // Unchanged result was suppressed before calling on_result.
    let emitted = results.lock().unwrap().clone();
    assert_eq!(emitted.iter().filter(|(id, _)| id == "ok").count(), 1);
}

#[test]
fn hanging_server_does_not_block_healthy_server() {
    // Hanging server accepts connection and sleeps without replying.
    let hang_listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let hang_url = format!("http://{}", hang_listener.local_addr().unwrap());
    let hang_stop = Arc::new(AtomicBool::new(false));
    let hang_stop_c = Arc::clone(&hang_stop);
    std::thread::spawn(move || {
        if let Ok((mut stream, _)) = hang_listener.accept() {
            let mut buf = [0u8; 256];
            let _ = stream.read(&mut buf);
            let deadline = Instant::now() + Duration::from_secs(3);
            while Instant::now() < deadline && !hang_stop_c.load(Ordering::Relaxed) {
                std::thread::sleep(Duration::from_millis(20));
            }
        }
    });

    // Healthy server answers 200 immediately.
    let ok_listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let ok_url = format!("http://{}", ok_listener.local_addr().unwrap());
    std::thread::spawn(move || {
        if let Ok((mut stream, _)) = ok_listener.accept() {
            let mut buf = [0u8; 256];
            let _ = stream.read(&mut buf);
            let _ = stream
                .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{}");
        }
    });

    let ok_hits = Arc::new(AtomicUsize::new(0));
    let ok_hits_c = Arc::clone(&ok_hits);
    let (tx, rx) = mpsc::channel();
    let worker = ProbeWorker::start_with(
        Duration::from_secs(30),
        true,
        Arc::new(move |t| {
            let res = probes::probe_http(&t.base_url, t.token.as_ref(), Duration::from_secs(2));
            if t.id == "ok" {
                ok_hits_c.fetch_add(1, Ordering::Relaxed);
            }
            res
        }),
        move |id, res| {
            let _ = tx.send((id, res));
        },
    );

    let start = Instant::now();
    worker.set_targets(vec![
        ProbeTarget {
            id: "hang".into(),
            base_url: hang_url,
            token: None,
            has_token: false,
            relay: false,
        },
        ProbeTarget {
            id: "ok".into(),
            base_url: ok_url,
            token: None,
            has_token: false,
            relay: false,
        },
    ]);

    let (id, res) = rx.recv_timeout(Duration::from_secs(1)).unwrap();
    assert_eq!(id, "ok");
    assert_eq!(res, Probe::Ok);
    assert!(start.elapsed() < Duration::from_millis(800));
    assert_eq!(ok_hits.load(Ordering::Relaxed), 1);

    hang_stop.store(true, Ordering::Relaxed);
}

#[test]
fn apply_probe_returns_false_when_unchanged() {
    let (tx, _rx) = mpsc::channel();
    let mut state = State::new("Local".into(), tx);
    assert!(state.apply_probe("a".into(), Probe::Ok));
    assert!(!state.apply_probe("a".into(), Probe::Ok));
    assert!(state.apply_probe("a".into(), Probe::Unreachable));
}

#[test]
fn a_new_token_is_tried_at_once_after_a_refusal() {
    let (tx, rx) = std::sync::mpsc::channel();
    let probe: mahcode_app::model::probes::ProbeFn = Arc::new(|t| match &t.token {
        Some(token) if token.expose() == "good" => Probe::Ok,
        _ => Probe::Rejected,
    });
    let worker = ProbeWorker::start_with(Duration::from_secs(60), true, probe, move |id, r| {
        let _ = tx.send((id, r));
    });
    let wait = Duration::from_secs(5);
    worker.set_targets(vec![target("a", true, Some("bad"), false)]);
    assert_eq!(rx.recv_timeout(wait), Ok(("a".into(), Probe::Rejected)));
    worker.set_targets(vec![target("a", true, Some("good"), false)]);
    assert_eq!(rx.recv_timeout(wait), Ok(("a".into(), Probe::Ok)));
}
