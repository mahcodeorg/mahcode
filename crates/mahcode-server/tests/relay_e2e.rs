//! End-to-end relay test: a real relay server and a real daemon in-process,
//! a Rust Noise initiator pairing a device (typed SAS approval through the
//! local API, exactly like `mc relay pair`), then HTTP and `/api/ws` through
//! the encrypted channel, filtering, `relay_forbidden`, and revocation.

mod relay_support;

use std::time::Duration;

use mahcode_server::client_ip::TrustedProxies;
use mahcode_server::relay::{RelayConfig, RelayState, serve_relay};
use mahcode_server::relay_proto::ids::decode_key;
use mahcode_server::relay_proto::inner::Inner;
use mahcode_server::relay_proto::noise::{Purpose, sas};
use mahcode_server::relay_proto::pairing::{PairLink, gate_hash};
use mahcode_server::{DaemonConfig, start_server};
use relay_support::{Client, close_code, open_ws};
use serde_json::{Value, json};

const ENROLL: &str = "enroll-token-for-tests-0123456789abcdef";

async fn start_relay(dir: &std::path::Path) -> String {
    let config = RelayConfig {
        data_dir: dir.join("relay-server"),
        enroll_token: ENROLL.into(),
        trusted_proxies: TrustedProxies::none(),
        max_machines: 4,
    };
    let state = RelayState::open(config).unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    tokio::spawn(serve_relay(listener, state, std::future::pending()));
    format!("http://{address}")
}

async fn start_daemon(dir: &std::path::Path) -> (String, tokio::sync::oneshot::Sender<()>) {
    let port = std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    let config = DaemonConfig {
        host: "127.0.0.1".into(),
        port,
        pid_file: dir.join("daemon.pid"),
        db_path: dir.join("daemon.db"),
        transcripts_dir: dir.join("transcripts"),
        models: Default::default(),
        default_model: None,
        default_model_is_builtin: false,
        max_provider_retries: 0,
        api_token: None,
        allowed_origins: Default::default(),
        browser: Default::default(),
    };
    let (tx, rx) = tokio::sync::oneshot::channel();
    tokio::spawn(start_server(config, Some(rx), None, None));
    let base = format!("http://127.0.0.1:{port}");
    for _ in 0..100 {
        if reqwest::get(format!("{base}/api/health"))
            .await
            .is_ok_and(|r| r.status().is_success())
        {
            return (base, tx);
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("daemon did not start");
}

async fn api(method: reqwest::Method, url: String, body: Option<Value>) -> (u16, Value) {
    let client = reqwest::Client::builder().no_proxy().build().unwrap();
    let mut request = client.request(method, url);
    if let Some(body) = body {
        request = request.json(&body);
    }
    let response = request.send().await.unwrap();
    let status = response.status().as_u16();
    (status, response.json().await.unwrap_or(Value::Null))
}

async fn wait_online(daemon: &str) {
    for _ in 0..100 {
        let (_, status) = api(
            reqwest::Method::GET,
            format!("{daemon}/api/v1/relay/status"),
            None,
        )
        .await;
        if status["state"] == "online" {
            return;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("relay tunnel did not come online");
}

fn ws_base(relay: &str) -> String {
    relay.replacen("http://", "ws://", 1)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn pair_then_http_ws_and_revoke_through_relay() {
    let dir = tempfile::tempdir().unwrap();
    let relay = start_relay(dir.path()).await;
    let (daemon, _shutdown) = start_daemon(dir.path()).await;
    let get = reqwest::Method::GET;
    let post = reqwest::Method::POST;

    // Connect the daemon to the relay.
    let body = json!({ "relay_url": relay, "enroll_token": ENROLL, "name": "Test Mac" });
    let (status, _) = api(
        post.clone(),
        format!("{daemon}/api/v1/relay/connect"),
        Some(body),
    )
    .await;
    assert_eq!(status, 200);
    wait_online(&daemon).await;

    // Open a pairing window.
    let (status, pairing) = api(
        post.clone(),
        format!("{daemon}/api/v1/relay/pairings"),
        Some(json!({})),
    )
    .await;
    assert_eq!(status, 201, "{pairing}");
    let link = PairLink::parse(pairing["link"].as_str().unwrap()).unwrap();
    let pairing_id = pairing["pairing_id"].as_str().unwrap().to_string();
    let approve_key = pairing["approve_key"].as_str().unwrap().to_string();
    let daemon_pub = decode_key(&link.key).unwrap();
    let mid = link.machine.clone();
    let relay_ws = ws_base(&relay);

    // A wrong gate hash is refused with 4408.
    let wrong_gate = gate_hash(&mid, "0000000000000000");
    let protocols = vec![
        "mahcode-relay.v1".to_string(),
        format!("mahcode-relay.pair.{wrong_gate}"),
    ];
    let mut refused = open_ws(&format!("{relay_ws}/v1/pair/{mid}"), &protocols).await;
    assert_eq!(close_code(&mut refused).await, 4408);

    // Pair with the right gate.
    let device_key = [7_u8; 32];
    let gate = gate_hash(&mid, &link.code);
    let protocols = vec![
        "mahcode-relay.v1".to_string(),
        format!("mahcode-relay.pair.{gate}"),
    ];
    let socket = open_ws(&format!("{relay_ws}/v1/pair/{mid}"), &protocols).await;
    let mut pair = Client::handshake(socket, &mid, Purpose::Pair, &device_key, &daemon_pub)
        .await
        .unwrap();
    pair.send(&Inner::PairRequest {
        v: 1,
        code: link.code.clone(),
        device_name: "Test \u{1b}[31mPhone".into(),
        platform: "android".into(),
    })
    .await;
    assert_eq!(
        pair.recv().await.unwrap(),
        Inner::PairStatus {
            status: "waiting_approval".into()
        }
    );
    let expected_sas = sas(&pair.hash);

    let state_url = format!("{daemon}/api/v1/relay/pairings/{pairing_id}?wait=5");
    let (_, view) = api(get.clone(), state_url, None).await;
    assert_eq!(view["state"], "pending_approval");
    assert_eq!(view["device_name"], "Test Phone");

    let decision_url = format!("{daemon}/api/v1/relay/pairings/{pairing_id}/decision");
    let wrong = json!({ "approve_key": approve_key, "approve": true, "sas": "000000" });
    let wrong = if expected_sas == "000000" {
        json!({ "approve_key": approve_key, "approve": true, "sas": "111111" })
    } else {
        wrong
    };
    let (status, body) = api(post.clone(), decision_url.clone(), Some(wrong)).await;
    assert_eq!(
        (status, body["error"].as_str()),
        (422, Some("sas_mismatch"))
    );
    let bad_key = json!({ "approve_key": "nope", "approve": true, "sas": expected_sas });
    assert_eq!(
        api(post.clone(), decision_url.clone(), Some(bad_key))
            .await
            .0,
        403
    );
    let approve = json!({ "approve_key": approve_key, "approve": true, "sas": expected_sas });
    let (status, body) = api(post.clone(), decision_url, Some(approve)).await;
    assert_eq!(
        (status, body["state"].as_str()),
        (200, Some("approved")),
        "{body}"
    );

    let Inner::PairResult {
        status,
        device_id,
        client_token,
        machine_id,
        ..
    } = pair.recv().await.unwrap()
    else {
        panic!("expected pair_result");
    };
    assert_eq!(status, "approved");
    assert_eq!(machine_id.as_deref(), Some(mid.as_str()));
    let (device_id, client_token) = (device_id.unwrap(), client_token.unwrap());

    // Data session.
    let connect_url = format!("{relay_ws}/v1/connect/{mid}");
    let protocols = vec![
        "mahcode-relay.v1".to_string(),
        format!("mahcode-relay.token.{client_token}"),
    ];
    let socket = open_ws(&connect_url, &protocols).await;
    let mut client = Client::handshake(socket, &mid, Purpose::Connect, &device_key, &daemon_pub)
        .await
        .unwrap();
    let Inner::Hello {
        v: 1,
        device_id: hello_device,
        machine_name,
        ..
    } = client.recv().await.unwrap()
    else {
        panic!("expected hello");
    };
    assert_eq!(
        (hello_device.as_str(), machine_name.as_str()),
        (device_id.as_str(), "Test Mac")
    );

    let evil = vec![
        ("authorization".to_string(), "Bearer forged".to_string()),
        ("accept".into(), "application/json".into()),
    ];
    let (status, body) = client
        .http(1, "GET", "/api/v1/relay/status", evil, None)
        .await;
    assert_eq!((status, body["state"].as_str()), (200, Some("online")));
    let (status, devices) = client
        .http(2, "GET", "/api/v1/relay/devices", vec![], None)
        .await;
    assert_eq!(status, 200);
    assert_eq!(devices[0]["current"], true);
    let (status, body) = client
        .http(
            3,
            "POST",
            "/api/v1/relay/pairings",
            vec![],
            Some("{}".into()),
        )
        .await;
    assert_eq!(
        (status, body["error"].as_str()),
        (403, Some("relay_forbidden"))
    );
    let (status, body) = client
        .http(4, "GET", "/api/%2e%2e/health", vec![], None)
        .await;
    assert_eq!((status, body["error"].as_str()), (400, Some("bad_path")));
    let (status, _) = client.http(5, "GET", "/api/health", vec![], None).await;
    assert_eq!(status, 200);

    // Virtual WebSocket round trip.
    client
        .send(&Inner::WsOpen {
            id: 6,
            path: "/api/ws".into(),
            protocols: vec!["mahcode.v1".into()],
        })
        .await;
    let opened = client
        .recv_where(|m| {
            matches!(
                m,
                Inner::WsOpened { id: 6, .. } | Inner::WsClose { id: 6, .. }
            )
        })
        .await;
    assert_eq!(
        opened,
        Inner::WsOpened {
            id: 6,
            protocol: Some("mahcode.v1".into())
        }
    );
    client
        .send(&Inner::WsMessage {
            id: 6,
            text: Some(r#"{"command":"ping"}"#.into()),
            binary_b64: None,
        })
        .await;
    let pong = client
        .recv_where(
            |m| matches!(m, Inner::WsMessage { id: 6, text: Some(t), .. } if t.contains("pong")),
        )
        .await;
    assert!(matches!(pong, Inner::WsMessage { .. }));
    client
        .send(&Inner::Ping {
            nonce: "abc".into(),
        })
        .await;
    assert_eq!(
        client.recv_where(|m| matches!(m, Inner::Pong { .. })).await,
        Inner::Pong {
            nonce: "abc".into()
        }
    );

    // Revocation closes the live stream (4403) and the token is rejected afterwards (4401).
    let delete = reqwest::Method::DELETE;
    let (status, _) = api(
        delete,
        format!("{daemon}/api/v1/relay/devices/{device_id}"),
        None,
    )
    .await;
    assert_eq!(status, 204);
    let code = loop {
        if let Err(code) = client.recv().await {
            break code;
        }
    };
    assert_eq!(code, 4403);
    let mut socket = None;
    for _ in 0..50 {
        let mut retry = open_ws(&connect_url, &protocols).await;
        use futures_util::SinkExt;
        let _ = retry
            .send(tokio_tungstenite::tungstenite::Message::Binary(
                vec![0_u8; 96].into(),
            ))
            .await;
        let code = close_code(&mut retry).await;
        if code == 4401 {
            socket = Some(code);
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert_eq!(socket, Some(4401));
}
