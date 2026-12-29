//! End-to-end tests for the relay pairing flow state machine (`State::pairing`).

use std::net::{TcpListener, TcpStream};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use mahcode_app::connection::Updater;
use mahcode_app::model::auth::now_ms;
use mahcode_app::model::relay::proto::ids::b64url;
use mahcode_app::model::relay::proto::inner::{Inner, Reassembler, chunks};
use mahcode_app::model::relay::proto::noise::{
    Handshake, Purpose, generate_private_key, prologue, public_key,
};
use mahcode_app::model::servers::{self, Token, TokenVault};
use mahcode_app::ui::{PairStep, State, TOKEN_KEYCHAIN_SAVE_ERROR};
use tungstenite::Message;
use tungstenite::handshake::server::{ErrorResponse, Request, Response};

type UpdateFn = Box<dyn FnOnce(&mut State, Option<&mut rune::Tx>) + Send>;

const PATIENCE: Duration = Duration::from_secs(5);
const TEST_MACHINE_ID: &str = "00112233445566778899aabbccddeeff";
const TEST_CODE: &str = "0123456789abcdef";

enum PairOutcome {
    Approve {
        device_id: String,
        token: String,
        name: String,
    },
    ApproveDelayed {
        delay: Duration,
        device_id: String,
        token: String,
        name: String,
    },
    Reject,
}

struct DualRelay {
    url: String,
    daemon_public: [u8; 32],
    platforms_seen: Arc<Mutex<Vec<String>>>,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl DualRelay {
    fn start(pair_outcome: Arc<Mutex<PairOutcome>>, bots_json: &'static str) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let addr = listener.local_addr().unwrap();
        let url = format!("http://{addr}");

        let daemon_private = generate_private_key();
        let daemon_public = public_key(&daemon_private);
        let platforms_seen = Arc::new(Mutex::new(Vec::new()));
        let stop = Arc::new(AtomicBool::new(false));
        let stop_c = Arc::clone(&stop);
        let plat_c = Arc::clone(&platforms_seen);

        let thread = std::thread::spawn(move || {
            while !stop_c.load(Ordering::Acquire) {
                match listener.accept() {
                    Ok((stream, _)) => {
                        let _ = stream.set_nonblocking(false);
                        let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
                        let _ = stream.set_write_timeout(Some(Duration::from_secs(5)));
                        let outcome = Arc::clone(&pair_outcome);
                        let plat = Arc::clone(&plat_c);
                        let stop_conn = Arc::clone(&stop_c);
                        std::thread::spawn(move || {
                            serve_dual_conn(
                                stream,
                                &daemon_private,
                                outcome,
                                plat,
                                bots_json,
                                stop_conn,
                            );
                        });
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                        std::thread::sleep(Duration::from_millis(5));
                    }
                    Err(_) => break,
                }
            }
        });

        Self {
            url,
            daemon_public,
            platforms_seen,
            stop,
            thread: Some(thread),
        }
    }

    fn pairing_link(&self, expires_in_secs: i64) -> String {
        let exp = (now_ms() / 1000) + expires_in_secs;
        let key = b64url(&self.daemon_public);
        let relay = url::form_urlencoded::byte_serialize(self.url.as_bytes()).collect::<String>();
        format!(
            "mahcode://pair?v=1&relay={relay}&machine={TEST_MACHINE_ID}&name=Lab+Mac&key={key}&code={TEST_CODE}&exp={exp}"
        )
    }
}

impl Drop for DualRelay {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

fn serve_dual_conn(
    stream: TcpStream,
    daemon_private: &[u8; 32],
    pair_outcome: Arc<Mutex<PairOutcome>>,
    platforms_seen: Arc<Mutex<Vec<String>>>,
    bots_json: &'static str,
    stop: Arc<AtomicBool>,
) {
    let mut path = String::new();
    let Ok(mut ws) = tungstenite::accept_hdr(stream, |req: &Request, mut resp: Response| {
        path = req.uri().path().to_owned();
        resp.headers_mut().insert(
            "sec-websocket-protocol",
            "mahcode-relay.v1".parse().unwrap(),
        );
        Ok::<Response, ErrorResponse>(resp)
    }) else {
        return;
    };
    let purpose = if path.starts_with("/v1/pair/") {
        Purpose::Pair
    } else if path.starts_with("/v1/connect/") {
        Purpose::Connect
    } else {
        return;
    };
    let Ok(Message::Binary(msg1)) = ws.read() else {
        return;
    };
    let mut hs = Handshake::responder(daemon_private, &prologue(TEST_MACHINE_ID, purpose)).unwrap();
    if hs.read(&msg1).is_err() {
        return;
    }
    let Ok(msg2) = hs.write() else {
        return;
    };
    if ws.send(Message::Binary(msg2.into())).is_err() || ws.flush().is_err() {
        return;
    }
    let Ok((mut tr, _)) = hs.finish() else {
        return;
    };
    let send = |ws: &mut tungstenite::WebSocket<TcpStream>,
                tr: &mut mahcode_app::model::relay::proto::noise::Transport,
                msg: &Inner| {
        for chunk in chunks(&msg.to_bytes()) {
            let ct = tr.encrypt(&chunk).unwrap();
            let _ = ws.send(Message::Binary(ct.into()));
        }
        let _ = ws.flush();
    };

    if matches!(purpose, Purpose::Connect) {
        send(
            &mut ws,
            &mut tr,
            &Inner::Hello {
                v: 1,
                device_id: "dev-1".into(),
                machine_name: "Lab Mac".into(),
                daemon_version: "0.1.0".into(),
            },
        );
    }

    let _ = ws
        .get_ref()
        .set_read_timeout(Some(Duration::from_millis(25)));
    let mut reassembler = Reassembler::default();
    while !stop.load(Ordering::Acquire) {
        match ws.read() {
            Ok(Message::Binary(bytes)) => {
                let Ok(pt) = tr.decrypt(&bytes) else {
                    return;
                };
                if let Ok(Some(raw)) = reassembler.push(&pt)
                    && let Ok(inner) = serde_json::from_slice::<Inner>(&raw)
                {
                    match (purpose, inner) {
                        (Purpose::Pair, Inner::PairRequest { platform, .. }) => {
                            platforms_seen.lock().unwrap().push(platform);
                            send(
                                &mut ws,
                                &mut tr,
                                &Inner::PairStatus {
                                    status: "waiting_approval".into(),
                                },
                            );
                            let action = match &*pair_outcome.lock().unwrap() {
                                PairOutcome::Approve {
                                    device_id,
                                    token,
                                    name,
                                } => PairOutcome::Approve {
                                    device_id: device_id.clone(),
                                    token: token.clone(),
                                    name: name.clone(),
                                },
                                PairOutcome::ApproveDelayed {
                                    delay,
                                    device_id,
                                    token,
                                    name,
                                } => PairOutcome::ApproveDelayed {
                                    delay: *delay,
                                    device_id: device_id.clone(),
                                    token: token.clone(),
                                    name: name.clone(),
                                },
                                PairOutcome::Reject => PairOutcome::Reject,
                            };
                            match action {
                                PairOutcome::Approve {
                                    device_id,
                                    token,
                                    name,
                                } => {
                                    send(
                                        &mut ws,
                                        &mut tr,
                                        &Inner::PairResult {
                                            status: "approved".into(),
                                            device_id: Some(device_id),
                                            client_token: Some(token),
                                            machine_id: Some(TEST_MACHINE_ID.into()),
                                            machine_name: Some(name),
                                        },
                                    );
                                }
                                PairOutcome::ApproveDelayed {
                                    delay,
                                    device_id,
                                    token,
                                    name,
                                } => {
                                    std::thread::sleep(delay);
                                    send(
                                        &mut ws,
                                        &mut tr,
                                        &Inner::PairResult {
                                            status: "approved".into(),
                                            device_id: Some(device_id),
                                            client_token: Some(token),
                                            machine_id: Some(TEST_MACHINE_ID.into()),
                                            machine_name: Some(name),
                                        },
                                    );
                                }
                                PairOutcome::Reject => {
                                    send(
                                        &mut ws,
                                        &mut tr,
                                        &Inner::PairResult {
                                            status: "rejected".into(),
                                            device_id: None,
                                            client_token: None,
                                            machine_id: None,
                                            machine_name: None,
                                        },
                                    );
                                }
                            }
                        }
                        (Purpose::Connect, Inner::HttpRequest { id, path, .. }) => {
                            let body = match path.as_str() {
                                "/api/bots" => bots_json,
                                "/api/health" => r#"{"version":"1.0","os":"linux"}"#,
                                "/api/ui-state" => r#"{"revision":1,"bot_order":[]}"#,
                                "/api/models" => "[]",
                                _ => "[]",
                            };
                            send(
                                &mut ws,
                                &mut tr,
                                &Inner::HttpResponse {
                                    id,
                                    status: 200,
                                    headers: vec![(
                                        "content-type".into(),
                                        "application/json".into(),
                                    )],
                                    body: Some(body.into()),
                                    body_b64: None,
                                },
                            );
                        }
                        (Purpose::Connect, Inner::WsOpen { id, .. }) => {
                            send(&mut ws, &mut tr, &Inner::WsOpened { id, protocol: None });
                        }
                        _ => {}
                    }
                }
            }
            Ok(Message::Close(_)) => return,
            Ok(_) => {}
            Err(tungstenite::Error::Io(e))
                if matches!(
                    e.kind(),
                    std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
                ) => {}
            Err(_) => return,
        }
    }
}

struct FailingWriteVault;

impl TokenVault for FailingWriteVault {
    fn read(&self, _: &str) -> Result<Option<Token>, String> {
        Ok(None)
    }
    fn write(&self, _: &str, _: &Token) -> Result<(), String> {
        Err("keychain locked".into())
    }
    fn delete(&self, _: &str) -> Result<(), String> {
        Ok(())
    }
}

fn make_state() -> (State, mpsc::Receiver<UpdateFn>) {
    let (unused_tx, _unused_rx) = mpsc::channel();
    let (upd_tx, upd_rx) = mpsc::channel();
    let updater = Updater::from_fn(move |f| {
        let _ = upd_tx.send(f);
    });
    let mut state = State::new("Local".into(), unused_tx);
    state.updater = Some(updater);
    (state, upd_rx)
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

fn tmp_servers_path(label: &str) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join("relay-flow")
        .join(format!("{label}-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&dir).unwrap();
    dir.join("servers.json")
}

#[test]
fn pairing_from_pasted_link_connects_and_loads_bots_and_repairs_in_place() {
    let outcome = Arc::new(Mutex::new(PairOutcome::Approve {
        device_id: "dev-1".into(),
        token: "tok-pair-1".into(),
        name: "Lab Mac".into(),
    }));
    let relay = DualRelay::start(
        Arc::clone(&outcome),
        r#"[{"id":"bot-p","session_id":"sess-p","name":"PairedBot","status":"idle"}]"#,
    );
    let path = tmp_servers_path("full");
    let (mut state, upd_rx) = make_state();
    state.servers_path = Some(path.clone());

    let link = relay.pairing_link(300);
    state.open_pairing(Some(link.clone()));
    // External link only pre-fills Confirm; never auto-connects.
    assert!(matches!(
        state.pairing.as_ref().map(|p| &p.step),
        Some(PairStep::Confirm(_))
    ));
    let debug = format!("{:?}", state.pairing.as_ref().unwrap());
    assert!(!debug.contains(TEST_CODE));
    assert!(!debug.contains(&link));
    assert!(state.pairing_seconds_left(now_ms()).is_some());

    state.begin_pairing();
    drain_until(&upd_rx, &mut state, |s| {
        matches!(
            s.pairing.as_ref().map(|p| &p.step),
            Some(PairStep::Success { .. })
        ) && s.bots.iter().any(|b| b.id == "bot-p")
    });
    assert_eq!(state.servers.servers.len(), 2);
    let first_id = state.servers.servers[1].id.clone();
    assert_eq!(state.servers.servers[1].name, "Lab Mac (via relay)");
    assert_eq!(state.active_server_id.as_deref(), Some(first_id.as_str()));
    assert!(
        relay
            .platforms_seen
            .lock()
            .unwrap()
            .iter()
            .all(|p| { ["android", "ios", "web", "macos", "tui", "cli"].contains(&p.as_str()) })
    );
    let saved_raw = std::fs::read_to_string(&path).unwrap();
    assert!(!saved_raw.contains("tok-pair-1"));

    // Pairing again with the same machine + relay replaces in place (same id and position).
    *outcome.lock().unwrap() = PairOutcome::Approve {
        device_id: "dev-2".into(),
        token: "tok-pair-2".into(),
        name: "Lab Mac 2".into(),
    };
    state.open_pairing(Some(relay.pairing_link(300)));
    state.begin_pairing();
    drain_until(&upd_rx, &mut state, |s| {
        s.servers
            .servers
            .get(1)
            .and_then(|srv| srv.relay_info())
            .is_some_and(|r| r.device_id == "dev-2")
    });
    assert_eq!(state.servers.servers.len(), 2);
    assert_eq!(state.servers.servers[1].id, first_id);
    assert_eq!(state.servers.servers[1].name, "Lab Mac 2 (via relay)");
    assert_eq!(servers::load(&path).servers.len(), 2);

    state.connection.take();
}

#[test]
fn pairing_rejects_bad_link_and_expired_link_and_remote_rejection() {
    let outcome = Arc::new(Mutex::new(PairOutcome::Reject));
    let relay = DualRelay::start(outcome, "[]");
    let (mut state, upd_rx) = make_state();

    // Wrong link text.
    state.open_pairing(Some("not-a-link".into()));
    assert!(matches!(
        state.pairing.as_ref().map(|p| &p.step),
        Some(PairStep::Enter)
    ));
    assert!(state.pairing.as_ref().unwrap().error.is_some());

    // Expired link.
    state.open_pairing(Some(relay.pairing_link(-60)));
    assert!(matches!(
        state.pairing.as_ref().map(|p| &p.step),
        Some(PairStep::Enter)
    ));
    assert!(
        state
            .pairing
            .as_ref()
            .unwrap()
            .error
            .as_deref()
            .is_some_and(|m| m.to_lowercase().contains("expired"))
    );

    // Valid link rejected by the computer.
    state.open_pairing(Some(relay.pairing_link(300)));
    state.begin_pairing();
    drain_until(&upd_rx, &mut state, |s| {
        matches!(
            s.pairing.as_ref().map(|p| &p.step),
            Some(PairStep::Failed { .. })
        )
    });
    let PairStep::Failed { message } = &state.pairing.as_ref().unwrap().step else {
        panic!("expected Failed");
    };
    assert!(message.to_lowercase().contains("rejected"));
}

#[test]
fn close_while_waiting_ignores_late_approval() {
    let outcome = Arc::new(Mutex::new(PairOutcome::ApproveDelayed {
        delay: Duration::from_millis(250),
        device_id: "dev-late".into(),
        token: "tok-late".into(),
        name: "Late Mac".into(),
    }));
    let relay = DualRelay::start(outcome, "[]");
    let (mut state, upd_rx) = make_state();

    state.open_pairing(Some(relay.pairing_link(300)));
    state.begin_pairing();
    drain_until(&upd_rx, &mut state, |s| {
        matches!(
            s.pairing.as_ref().map(|p| &p.step),
            Some(PairStep::Approve { .. })
        )
    });

    state.close_pairing();
    assert!(state.pairing.is_none());
    let server_count = state.servers.servers.len();

    std::thread::sleep(Duration::from_millis(350));
    while let Ok(f) = upd_rx.try_recv() {
        f(&mut state, None);
    }
    assert!(state.pairing.is_none());
    assert_eq!(state.servers.servers.len(), server_count);
}

#[test]
fn pairing_reports_keychain_save_failure_and_reverts_on_servers_file_error() {
    let outcome = Arc::new(Mutex::new(PairOutcome::Approve {
        device_id: "dev-k".into(),
        token: "tok-k".into(),
        name: "Keychain Mac".into(),
    }));
    let relay = DualRelay::start(outcome, "[]");

    // Keychain write failure keeps session working and surfaces TOKEN_KEYCHAIN_SAVE_ERROR.
    let (mut state, upd_rx) = make_state();
    state.set_token_vault(Arc::new(FailingWriteVault));
    state.open_pairing(Some(relay.pairing_link(300)));
    state.begin_pairing();
    drain_until(&upd_rx, &mut state, |s| {
        s.server_error
            .as_ref()
            .is_some_and(|(_, m)| m == TOKEN_KEYCHAIN_SAVE_ERROR)
    });
    assert!(matches!(
        state.pairing.as_ref().map(|p| &p.step),
        Some(PairStep::Success { .. })
    ));
    state.connection.take();

    // Unwritable servers.json reverts the list and lands on Failed.
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join("relay-flow-bad-path")
        .join(uuid::Uuid::new_v4().to_string());
    std::fs::create_dir_all(&dir).unwrap();
    let (mut state2, upd_rx2) = make_state();
    state2.servers_path = Some(dir);
    state2.open_pairing(Some(relay.pairing_link(300)));
    state2.begin_pairing();
    drain_until(&upd_rx2, &mut state2, |s| {
        matches!(
            s.pairing.as_ref().map(|p| &p.step),
            Some(PairStep::Failed { .. })
        )
    });
    assert_eq!(state2.servers.servers.len(), 1);
}

struct BlockingReadVault {
    started: mpsc::Sender<()>,
    release: Mutex<mpsc::Receiver<()>>,
}

impl TokenVault for BlockingReadVault {
    fn read(&self, _: &str) -> Result<Option<Token>, String> {
        let _ = self.started.send(());
        let _ = self.release.lock().unwrap().recv_timeout(PATIENCE);
        Ok(Some(Token::new("tok-other")))
    }
    fn write(&self, _: &str, _: &Token) -> Result<(), String> {
        Ok(())
    }
    fn delete(&self, _: &str) -> Result<(), String> {
        Ok(())
    }
}

#[test]
fn pairing_cancels_inflight_server_switch() {
    let outcome = Arc::new(Mutex::new(PairOutcome::Approve {
        device_id: "dev-win".into(),
        token: "tok-win".into(),
        name: "Winner Mac".into(),
    }));
    let relay = DualRelay::start(outcome, "[]");
    let (started_tx, started_rx) = mpsc::channel();
    let (release_tx, release_rx) = mpsc::channel();

    let (mut state, upd_rx) = make_state();
    state.set_token_vault(Arc::new(BlockingReadVault {
        started: started_tx,
        release: Mutex::new(release_rx),
    }));
    let other_id = "other-server".to_owned();
    state.servers.servers.push(servers::Server {
        id: other_id.clone(),
        name: "Other".into(),
        base_url: "https://other.example".into(),
        has_token: true,
        remember_token: true,
        extra: Default::default(),
    });

    // Start switching to `other-server`; its keychain read blocks.
    state.connect_to(&other_id);
    assert_eq!(state.connecting_to.as_deref(), Some(other_id.as_str()));
    started_rx.recv_timeout(PATIENCE).unwrap();

    // Complete pairing while that keychain read is still in flight.
    state.open_pairing(Some(relay.pairing_link(300)));
    state.begin_pairing();
    drain_until(&upd_rx, &mut state, |s| {
        matches!(
            s.pairing.as_ref().map(|p| &p.step),
            Some(PairStep::Success { .. })
        )
    });
    let paired_id = state
        .servers
        .servers
        .iter()
        .find(|s| s.is_relay())
        .unwrap()
        .id
        .clone();
    assert_eq!(state.active_server_id.as_deref(), Some(paired_id.as_str()));
    assert!(state.connecting_to.is_none());

    // Now let the stale keychain read finish and drain its queued callback.
    release_tx.send(()).unwrap();
    std::thread::sleep(Duration::from_millis(100));
    while let Ok(f) = upd_rx.try_recv() {
        f(&mut state, None);
    }
    assert_eq!(state.active_server_id.as_deref(), Some(paired_id.as_str()));
    assert!(state.connecting_to.is_none());

    state.connection.take();
}
