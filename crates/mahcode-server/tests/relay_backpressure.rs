//! A real relay server over loopback sockets, a stand-in daemon speaking the
//! tunnel protocol, and clients that do or do not read.

use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use mahcode_server::client_ip::TrustedProxies;
use mahcode_server::relay::hub::Hub;
use mahcode_server::relay::limits::QueueLimits;
use mahcode_server::relay::{RelayConfig, RelayState, serve_relay};
use mahcode_server::relay_proto::frame::{Frame, FrameType};
use mahcode_server::relay_proto::ids::{new_secret, new_short_id, sha256_hex};
use serde_json::{Value, json};
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::http::HeaderValue;

const ENROLL: &str = "enroll-token-for-tests-0123456789abcdef";
const DEADLINE: Duration = Duration::from_secs(60);
const CHUNK: usize = 65_535;
const MIB: usize = 1024 * 1024;

type Socket =
    tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>>;

async fn open(url: String, header: (&'static str, String), protocols: &str) -> Socket {
    let mut request = url.into_client_request().unwrap();
    let headers = request.headers_mut();
    headers.insert(header.0, HeaderValue::from_str(&header.1).unwrap());
    headers.insert(
        "sec-websocket-protocol",
        HeaderValue::from_str(protocols).unwrap(),
    );
    tokio_tungstenite::connect_async(request).await.unwrap().0
}

async fn next(socket: &mut Socket) -> Message {
    loop {
        let message = tokio::time::timeout(DEADLINE, socket.next())
            .await
            .expect("socket went quiet")
            .expect("socket ended")
            .expect("socket failed");
        if !matches!(message, Message::Ping(_) | Message::Pong(_)) {
            return message;
        }
    }
}

struct Fixture {
    state: RelayState,
    daemon: Socket,
    machine_id: String,
    token: String,
    base: String,
    _dir: tempfile::TempDir,
}

impl Fixture {
    async fn start(limits: QueueLimits) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let config = RelayConfig {
            data_dir: dir.path().into(),
            enroll_token: ENROLL.into(),
            trusted_proxies: TrustedProxies::none(),
            max_machines: 4,
        };
        let mut state = RelayState::open(config).unwrap();
        state.hub = std::sync::Arc::new(Hub::with_limits(limits));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        tokio::spawn(serve_relay(listener, state.clone(), std::future::pending()));
        let client = reqwest::Client::builder().no_proxy().build().unwrap();
        let machine: Value = client
            .post(format!("http://{address}/v1/machines"))
            .bearer_auth(ENROLL)
            .json(&json!({ "name": "test" }))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        let machine_id = machine["machine_id"].as_str().unwrap().to_string();
        let secret = machine["machine_secret"].as_str().unwrap();
        let base = format!("ws://{address}");
        let daemon = open(
            format!("{base}/v1/tunnel"),
            ("authorization", format!("Bearer {machine_id}.{secret}")),
            "mahcode-relay-tunnel.v1",
        )
        .await;
        let mut fixture = Self {
            state,
            daemon,
            machine_id,
            token: new_secret(),
            base,
            _dir: dir,
        };
        assert_eq!(fixture.frame().await.kind, FrameType::Control, "hello");
        let add = json!({ "t": "add_client_token", "req": 1, "token_id": new_short_id(),
            "token_hash": sha256_hex(&fixture.token), "label": "phone" });
        fixture.send(Frame::control(&add)).await;
        assert_eq!(fixture.frame().await.kind, FrameType::Control, "ack");
        fixture
    }

    async fn frame(&mut self) -> Frame {
        match next(&mut self.daemon).await {
            Message::Binary(bytes) => Frame::decode(&bytes).unwrap(),
            other => panic!("unexpected tunnel message {other:?}"),
        }
    }

    async fn send(&mut self, frame: Frame) {
        let message = Message::Binary(frame.encode().into());
        tokio::time::timeout(DEADLINE, self.daemon.send(message))
            .await
            .expect("the tunnel stopped taking frames")
            .unwrap();
    }

    /// A client socket and the stream id the daemon sees for it.
    async fn client(&mut self) -> (Socket, u32) {
        let socket = open(
            format!("{}/v1/connect/{}", self.base, self.machine_id),
            ("user-agent", "test".into()),
            &format!("mahcode-relay.v1, mahcode-relay.token.{}", self.token),
        )
        .await;
        let frame = self.frame().await;
        assert_eq!(frame.kind, FrameType::Open);
        (socket, frame.stream_id)
    }
}

fn payload(index: usize) -> Vec<u8> {
    let mut bytes = vec![0; CHUNK];
    bytes[..8].copy_from_slice(&(index as u64).to_be_bytes());
    bytes
}

async fn expect_data(socket: &mut Socket, index: usize) {
    match next(socket).await {
        Message::Binary(bytes) => assert_eq!(bytes.as_ref(), payload(index).as_slice()),
        other => panic!("message {index}: unexpected {other:?}"),
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_stalled_client_is_closed_while_another_keeps_receiving() {
    let limits = QueueLimits {
        stream_bytes: 2 * MIB,
        ..QueueLimits::default()
    };
    let mut relay = Fixture::start(limits).await;
    let (mut stalled, stalled_id) = relay.client().await;
    let (mut healthy, healthy_id) = relay.client().await;

    // One message at a time to the reading client; the other never reads. The
    // bound is far above what the kernel's socket buffers absorb.
    let mut closed = false;
    for index in 0..2048 {
        relay.send(Frame::data(stalled_id, payload(index))).await;
        relay.send(Frame::data(healthy_id, payload(index))).await;
        expect_data(&mut healthy, index).await;
        assert!(relay.state.hub.queued_bytes() <= 2 * MIB + 2 * CHUNK);
        if relay.state.hub.stream_count(&relay.machine_id) == 1 {
            closed = true;
            break;
        }
    }
    assert!(closed, "the stalled stream was never closed");
    let frame = relay.frame().await;
    assert_eq!(
        (frame.kind, frame.stream_id, frame.close_parts().0),
        (FrameType::Close, stalled_id, 1001)
    );
    relay.send(Frame::data(healthy_id, payload(9_999))).await;
    expect_data(&mut healthy, 9_999).await;

    // What was already in the kernel drains, then the socket ends.
    tokio::time::timeout(DEADLINE, async {
        while let Some(Ok(_)) = stalled.next().await {}
    })
    .await
    .expect("the stalled socket stayed open");
    for _ in 0..100 {
        if relay.state.hub.queued_bytes() == 0 {
            return;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    panic!("queued bytes were not released");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_large_transfer_to_a_slow_reader_arrives_complete() {
    let mut relay = Fixture::start(QueueLimits::default()).await;
    let (mut client, stream_id) = relay.client().await;
    // 32 MiB, the largest message a client accepts, sent at full speed.
    let count = 32 * MIB / CHUNK;
    for index in 0..count {
        relay.send(Frame::data(stream_id, payload(index))).await;
    }
    relay.send(Frame::close(stream_id, 1000, "done")).await;
    for index in 0..count {
        if index % 64 == 0 {
            tokio::time::sleep(Duration::from_millis(30)).await;
        }
        expect_data(&mut client, index).await;
    }
    match next(&mut client).await {
        Message::Close(Some(frame)) => assert_eq!(u16::from(frame.code), 1000),
        other => panic!("unexpected {other:?}"),
    }
    assert_eq!(relay.state.hub.queued_bytes(), 0);
    assert_eq!(relay.state.hub.stream_count(&relay.machine_id), 0);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_write_that_stalls_closes_the_client_and_revocation_interrupts_it() {
    let limits = QueueLimits {
        write_stall: Duration::from_secs(1),
        ..QueueLimits::default()
    };
    let mut relay = Fixture::start(limits).await;
    let (_stalled, stream_id) = relay.client().await;
    for index in 0..256 {
        relay.send(Frame::data(stream_id, payload(index))).await;
    }
    // Under the byte limit, so only the stalled write can end this stream.
    let frame = relay.frame().await;
    assert_eq!(
        (frame.kind, frame.stream_id, frame.close_parts().0),
        (FrameType::Close, stream_id, 1001)
    );
    assert_eq!(relay.state.hub.stream_count(&relay.machine_id), 0);

    let (_revoked, stream_id) = relay.client().await;
    for index in 0..256 {
        relay.send(Frame::data(stream_id, payload(index))).await;
    }
    relay.send(Frame::close(stream_id, 4403, "revoked")).await;
    for _ in 0..100 {
        if relay.state.hub.queued_bytes() == 0 {
            return;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    panic!("a revoked stream kept its queue");
}
