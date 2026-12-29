//! Integration tests for `RelayChannel`, `RelaySecrets`, `Link`, and relay `AuthGate`.

#[path = "relay_support/mod.rs"]
mod relay_support;

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::time::{Duration, Instant};

use mahcode_app::model::auth::{AuthGate, AuthState, RELAY_REVOKED_MESSAGE};
use mahcode_app::model::relay::proto::ids::{b64std, b64std_decode, b64url};
use mahcode_app::model::relay::proto::inner::Inner;
use mahcode_app::model::relay::proto::noise::{Purpose, generate_private_key, public_key};
use mahcode_app::model::relay::{RelayChannel, RelayInfo, RelaySecrets, VirtualSocketEvent};
use mahcode_app::model::servers::{MemoryVault, TokenVault};
use relay_support::{AcceptAction, FakeRelay, TEST_MACHINE_ID, default_accept};

const PATIENCE: Duration = Duration::from_secs(5);

#[test]
fn secrets_debug_redacts_and_vault_roundtrips() {
    let secrets = RelaySecrets {
        client_token: "super-secret-token".to_owned(),
        device_private_key: "super-secret-privkey".to_owned(),
    };
    let dbg = format!("{secrets:?}");
    assert!(!dbg.contains("super-secret-token"));
    assert!(!dbg.contains("super-secret-privkey"));
    assert!(dbg.contains("<redacted>"));

    let vault = MemoryVault::new();
    let tok = secrets.to_token().unwrap();
    vault.write("srv-1", &tok).unwrap();
    let loaded = vault.read("srv-1").unwrap().unwrap();
    let back = RelaySecrets::from_token(&loaded).unwrap();
    assert_eq!(back, secrets);

    let json: serde_json::Value = serde_json::from_str(loaded.expose()).unwrap();
    assert_eq!(json["clientToken"], "super-secret-token");
    assert_eq!(json["devicePrivateKey"], "super-secret-privkey");

    let info = RelayInfo {
        relay_url: "https://relay.example.com".to_owned(),
        machine_id: TEST_MACHINE_ID.to_owned(),
        daemon_key: b64url(&[7u8; 32]),
        device_id: "0123456789abcdef".to_owned(),
    };
    let info_json = serde_json::to_value(&info).unwrap();
    assert_eq!(info_json["relayUrl"], "https://relay.example.com");
    assert_eq!(info_json["machineId"], TEST_MACHINE_ID);
    assert_eq!(info_json["daemonKey"], b64url(&[7u8; 32]));
    assert_eq!(info_json["deviceId"], "0123456789abcdef");
}

#[test]
fn request_and_answer_and_headers_filtered() {
    let seen_headers = Arc::new(Mutex::new(Vec::<(String, String)>::new()));
    let seen_c = Arc::clone(&seen_headers);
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
                ..
            } = msg
            {
                assert_eq!(method, "POST");
                assert_eq!(path, "/api/echo");
                assert_eq!(body.as_deref(), Some("hello"));
                *seen_c.lock().unwrap() = headers;
                let _ = peer.send(&Inner::HttpResponse {
                    id,
                    status: 200,
                    headers: vec![("content-type".into(), "text/plain".into())],
                    body: Some("world".into()),
                    body_b64: None,
                });
            }
        }),
    );

    let gate = Arc::new(AuthGate::for_relay());
    let channel = RelayChannel::start(relay.info(), relay.secrets(), gate, None);
    let resp = channel
        .request(
            "POST",
            "/api/echo",
            &[
                ("Authorization".into(), "Bearer must-not-leak".into()),
                ("Content-Type".into(), "text/plain".into()),
                ("X-Custom".into(), "nope".into()),
            ],
            Some(b"hello".to_vec()),
        )
        .unwrap();

    assert_eq!(resp.status, 200);
    assert_eq!(resp.body, b"world");
    let hdrs = seen_headers.lock().unwrap().clone();
    assert_eq!(hdrs, vec![("content-type".into(), "text/plain".into())]);
}

#[test]
fn twenty_concurrent_requests_answered_in_reverse_order() {
    let held = Arc::new(Mutex::new(
        Vec::<(u32, Arc<relay_support::PeerHandle>)>::new(),
    ));
    let held_c = Arc::clone(&held);
    let relay = FakeRelay::start(
        Purpose::Connect,
        TEST_MACHINE_ID,
        default_accept(),
        None,
        Arc::new(move |msg, peer| {
            if let Inner::HttpRequest { id, .. } = msg {
                let mut g = held_c.lock().unwrap();
                g.push((id, Arc::clone(&peer)));
                if g.len() == 20 {
                    let batch: Vec<_> = g.drain(..).collect();
                    drop(g);
                    for (rid, p) in batch.into_iter().rev() {
                        let _ = p.send(&Inner::HttpResponse {
                            id: rid,
                            status: 200,
                            headers: vec![],
                            body: Some(format!("reply-{rid}")),
                            body_b64: None,
                        });
                    }
                }
            }
        }),
    );

    let channel = RelayChannel::start(
        relay.info(),
        relay.secrets(),
        Arc::new(AuthGate::for_relay()),
        None,
    );
    let handles: Vec<_> = (0..20)
        .map(|i| {
            let ch = Arc::clone(&channel);
            std::thread::spawn(move || {
                let r = ch
                    .request("GET", &format!("/api/item/{i}"), &[], None)
                    .unwrap();
                assert_eq!(r.status, 200);
                String::from_utf8(r.body).unwrap()
            })
        })
        .collect();

    let mut bodies: Vec<String> = handles.into_iter().map(|h| h.join().unwrap()).collect();
    bodies.sort();
    bodies.dedup();
    assert_eq!(bodies.len(), 20);
}

#[test]
fn three_mb_binary_request_and_response_plus_virtual_socket() {
    let payload: Vec<u8> = (0..(3 * 1024 * 1024usize))
        .map(|i| (i.wrapping_mul(31).wrapping_add(17) & 0xFF) as u8)
        .collect();
    let expected_resp: Vec<u8> = payload.iter().map(|b| !b).collect();
    let payload_c = payload.clone();
    let resp_c = expected_resp.clone();

    let relay = FakeRelay::start(
        Purpose::Connect,
        TEST_MACHINE_ID,
        default_accept(),
        None,
        Arc::new(move |msg, peer| match msg {
            Inner::HttpRequest { id, body_b64, .. } => {
                let got = b64std_decode(&body_b64.expect("binary body_b64")).unwrap();
                assert_eq!(got.len(), payload_c.len());
                assert_eq!(got, payload_c);
                let resp_b64 = b64std(&resp_c);
                let p = Arc::clone(&peer);
                std::thread::spawn(move || {
                    let _ = p.send(&Inner::HttpResponse {
                        id,
                        status: 200,
                        headers: vec![],
                        body: None,
                        body_b64: Some(resp_b64),
                    });
                });
            }
            Inner::WsOpen { id, path, .. } => {
                assert_eq!(path, "/api/ws");
                let _ = peer.send(&Inner::WsOpened { id, protocol: None });
            }
            Inner::WsMessage { id, text, .. } => {
                let t = text.unwrap_or_default();
                let _ = peer.send(&Inner::WsMessage {
                    id,
                    text: Some(format!("echo:{t}")),
                    binary_b64: None,
                });
            }
            _ => {}
        }),
    );

    let channel = RelayChannel::start(
        relay.info(),
        relay.secrets(),
        Arc::new(AuthGate::for_relay()),
        None,
    );

    let (ws_tx, ws_rx) = mpsc::channel();
    let ws = channel.open_socket("/api/ws", vec![], move |ev| {
        let _ = ws_tx.send(ev);
    });
    assert_eq!(
        ws_rx.recv_timeout(PATIENCE).unwrap(),
        VirtualSocketEvent::Opened
    );

    let ch_c = Arc::clone(&channel);
    let payload_send = payload.clone();
    let req_thread = std::thread::spawn(move || {
        ch_c.request("POST", "/api/blob", &[], Some(payload_send))
            .unwrap()
    });

    ws.send_text("ping-1".into()).unwrap();
    assert_eq!(
        ws_rx.recv_timeout(PATIENCE).unwrap(),
        VirtualSocketEvent::Message("echo:ping-1".into())
    );

    let resp = req_thread.join().unwrap();
    assert_eq!(resp.status, 200);
    assert_eq!(resp.body, expected_resp);

    ws.close(1000, "bye");
}

#[test]
fn broken_connection_fails_in_flight_once_and_next_request_reconnects() {
    let seen = Arc::new(AtomicUsize::new(0));
    let seen_c = Arc::clone(&seen);
    let relay = FakeRelay::start(
        Purpose::Connect,
        TEST_MACHINE_ID,
        default_accept(),
        None,
        Arc::new(move |msg, peer| {
            if let Inner::HttpRequest { id, .. } = msg {
                let n = seen_c.fetch_add(1, Ordering::SeqCst);
                if n == 0 {
                    peer.drop_tcp();
                } else {
                    let _ = peer.send(&Inner::HttpResponse {
                        id,
                        status: 200,
                        headers: vec![],
                        body: Some("recovered".into()),
                        body_b64: None,
                    });
                }
            }
        }),
    );

    let channel = RelayChannel::start(
        relay.info(),
        relay.secrets(),
        Arc::new(AuthGate::for_relay()),
        None,
    );
    let err = channel.request("GET", "/api/once", &[], None).unwrap_err();
    assert_eq!(err, "Connection lost");
    assert_eq!(seen.load(Ordering::SeqCst), 1);

    // Wait briefly past the 250-500 ms jittered first backoff.
    let deadline = Instant::now() + Duration::from_secs(2);
    loop {
        match channel.request("GET", "/api/again", &[], None) {
            Ok(resp) => {
                assert_eq!(resp.body, b"recovered");
                break;
            }
            Err(_) if Instant::now() < deadline => {
                std::thread::sleep(Duration::from_millis(50));
            }
            Err(e) => panic!("expected reconnect success, got: {e}"),
        }
    }
    assert_eq!(seen.load(Ordering::SeqCst), 2);
}

#[test]
fn close_4401_rejects_gate_and_stops_reconnecting() {
    let relay = FakeRelay::start(
        Purpose::Connect,
        TEST_MACHINE_ID,
        Arc::new(|_, _| AcceptAction::Close(4401, "unauthorized".into())),
        None,
        Arc::new(|_, _| {}),
    );
    let gate = Arc::new(AuthGate::for_relay());
    let channel = RelayChannel::start(relay.info(), relay.secrets(), Arc::clone(&gate), None);
    let err = channel.request("GET", "/api/test", &[], None).unwrap_err();
    assert_eq!(err, RELAY_REVOKED_MESSAGE);
    assert_eq!(gate.state(), AuthState::TokenRejected);
    let count = relay.connection_count();

    for _ in 0..5 {
        let e = channel.request("GET", "/api/test", &[], None).unwrap_err();
        assert_eq!(e, RELAY_REVOKED_MESSAGE);
        std::thread::sleep(Duration::from_millis(200));
    }
    assert_eq!(relay.connection_count(), count);
}

#[test]
fn close_4429_throttles_then_recovers() {
    let attempt = Arc::new(AtomicUsize::new(0));
    let attempt_c = Arc::clone(&attempt);
    let relay = FakeRelay::start(
        Purpose::Connect,
        TEST_MACHINE_ID,
        Arc::new(move |_, _| {
            if attempt_c.fetch_add(1, Ordering::SeqCst) == 0 {
                AcceptAction::Close(4429, "retry_after=1".into())
            } else {
                AcceptAction::Proceed
            }
        }),
        None,
        Arc::new(|msg, peer| {
            if let Inner::HttpRequest { id, .. } = msg {
                let _ = peer.send(&Inner::HttpResponse {
                    id,
                    status: 200,
                    headers: vec![],
                    body: Some("ok".into()),
                    body_b64: None,
                });
            }
        }),
    );

    let gate = Arc::new(AuthGate::for_relay());
    let channel = RelayChannel::start(relay.info(), relay.secrets(), Arc::clone(&gate), None);
    let err = channel.request("GET", "/api/test", &[], None).unwrap_err();
    assert!(err.contains("Too many failed attempts"), "got: {err}");
    assert!(matches!(gate.state(), AuthState::Throttled { .. }));

    // Quiet while throttled.
    let err2 = channel.request("GET", "/api/test", &[], None).unwrap_err();
    assert!(err2.contains("Too many failed attempts"));
    assert_eq!(relay.connection_count(), 1);

    let deadline = Instant::now() + Duration::from_secs(3);
    loop {
        match channel.request("GET", "/api/test", &[], None) {
            Ok(resp) => {
                assert_eq!(resp.body, b"ok");
                break;
            }
            Err(_) if Instant::now() < deadline => {
                std::thread::sleep(Duration::from_millis(50));
            }
            Err(e) => panic!("expected recovery after throttle, got: {e}"),
        }
    }
}

#[test]
fn close_4503_reports_machine_offline() {
    let relay = FakeRelay::start(
        Purpose::Connect,
        TEST_MACHINE_ID,
        Arc::new(|_, _| AcceptAction::Close(4503, "machine_offline".into())),
        None,
        Arc::new(|_, _| {}),
    );
    let channel = RelayChannel::start(
        relay.info(),
        relay.secrets(),
        Arc::new(AuthGate::for_relay()),
        None,
    );
    let err = channel.request("GET", "/api/test", &[], None).unwrap_err();
    assert_eq!(err, "Machine is offline (relay has no tunnel to it)");
}

#[test]
fn wrong_daemon_key_fails_without_sending_request() {
    let inner_seen = Arc::new(AtomicUsize::new(0));
    let inner_c = Arc::clone(&inner_seen);
    let relay = FakeRelay::start(
        Purpose::Connect,
        TEST_MACHINE_ID,
        default_accept(),
        None,
        Arc::new(move |_, _| {
            inner_c.fetch_add(1, Ordering::SeqCst);
        }),
    );

    let wrong_pub = public_key(&generate_private_key());
    let mut info = relay.info();
    info.daemon_key = b64url(&wrong_pub);
    let channel = RelayChannel::start(info, relay.secrets(), Arc::new(AuthGate::for_relay()), None);
    let err = channel
        .request("GET", "/api/secret", &[], None)
        .unwrap_err();
    assert!(!err.is_empty());
    assert_eq!(inner_seen.load(Ordering::SeqCst), 0);
}

#[test]
fn close_with_five_waiting_requests_returns_promptly() {
    let relay = FakeRelay::start(
        Purpose::Connect,
        TEST_MACHINE_ID,
        default_accept(),
        None,
        Arc::new(|_, _| {
            // Never answer; keep requests waiting.
        }),
    );
    let channel = RelayChannel::start(
        relay.info(),
        relay.secrets(),
        Arc::new(AuthGate::for_relay()),
        None,
    );

    let handles: Vec<_> = (0..5)
        .map(|i| {
            let ch = Arc::clone(&channel);
            std::thread::spawn(move || {
                let start = Instant::now();
                let res = ch.request("GET", &format!("/api/wait/{i}"), &[], None);
                (res, start.elapsed())
            })
        })
        .collect();

    std::thread::sleep(Duration::from_millis(80));
    let close_start = Instant::now();
    channel.close();

    for h in handles {
        let (res, _) = h.join().unwrap();
        assert_eq!(res.unwrap_err(), "Disconnected");
    }
    assert!(
        close_start.elapsed() < Duration::from_millis(500),
        "close took {:?}",
        close_start.elapsed()
    );
}

#[test]
fn tampered_bytes_close_connection() {
    let (closed_tx, closed_rx) = mpsc::channel();
    let relay = FakeRelay::start(
        Purpose::Connect,
        TEST_MACHINE_ID,
        default_accept(),
        None,
        Arc::new(move |msg, peer| {
            if let Inner::HttpRequest { .. } = msg {
                let _ = peer.send_raw(vec![0xDE, 0xAD, 0xBE, 0xEF, 0x01, 0x02, 0x03]);
                let _ = closed_tx.send(());
            }
        }),
    );
    let channel = RelayChannel::start(
        relay.info(),
        relay.secrets(),
        Arc::new(AuthGate::for_relay()),
        None,
    );
    let err = channel
        .request("GET", "/api/tamper", &[], None)
        .unwrap_err();
    assert_eq!(err, "Connection lost");
    closed_rx.recv_timeout(PATIENCE).unwrap();
}

#[test]
fn timeout_for_matches_daemon_limits_plus_slack() {
    use mahcode_app::model::relay::transport::timeout_for;

    assert_eq!(timeout_for("/api/bots"), Duration::from_secs(130));
    assert_eq!(
        timeout_for("/api/sessions/abc/context?limit=10"),
        Duration::from_secs(130)
    );
    assert_eq!(
        timeout_for("/api/sessions/abc/wait"),
        Duration::from_secs(610)
    );
    assert_eq!(
        timeout_for("/api/sessions/abc/wait_idle?timeout=30"),
        Duration::from_secs(610)
    );
    assert_eq!(
        timeout_for("/api/sessions/abc/compact"),
        Duration::from_secs(1210)
    );
    assert_eq!(
        timeout_for("/api/git/commit-message"),
        Duration::from_secs(1210)
    );
    assert_eq!(timeout_for("/api/git/pr"), Duration::from_secs(1210));
    assert_eq!(
        timeout_for("/api/sessions/abc/handoff"),
        Duration::from_secs(1210)
    );
    assert_eq!(
        timeout_for("/api/sessions/abc/handoff/stream?x=1"),
        Duration::from_secs(1210)
    );
}
