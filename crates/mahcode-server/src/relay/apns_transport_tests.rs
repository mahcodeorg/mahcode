//! Which requests offer HTTP/2 in their TLS handshake.

use std::sync::{Arc, Mutex};

use tokio::net::TcpListener;
use tokio_rustls::LazyConfigAcceptor;

use crate::push::test_support::ec_key_pem;
use crate::push_types::{PushEnvironment, PushKind, PushPlatform, RelayPushDevice};
use crate::relay::push::Notice;
use crate::relay::push_apns::{ApnsClient, ApnsConfig};

type Offers = Arc<Mutex<Vec<Vec<Vec<u8>>>>>;

/// Reads the ALPN offer of every handshake and then hangs up.
async fn alpn_recorder() -> (String, Offers) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let offers = Offers::default();
    let record = offers.clone();
    tokio::spawn(async move {
        while let Ok((socket, _)) = listener.accept().await {
            let acceptor = LazyConfigAcceptor::new(Default::default(), socket);
            let Ok(start) = acceptor.await else { continue };
            let offer = start
                .client_hello()
                .alpn()
                .map(|names| names.map(<[u8]>::to_vec).collect())
                .unwrap_or_default();
            record.lock().unwrap().push(offer);
        }
    });
    (format!("https://localhost:{port}"), offers)
}

#[tokio::test]
async fn only_the_apns_client_offers_http2() {
    let (url, offers) = alpn_recorder().await;
    let _ = reqwest::Client::new().get(&url).send().await;
    let ordinary = std::mem::take(&mut *offers.lock().unwrap());
    assert!(!ordinary.is_empty());
    assert!(!ordinary.iter().flatten().any(|name| name == b"h2"));

    let mut config = ApnsConfig::new(ec_key_pem().into_bytes(), "KEYID".into(), "TEAMID".into());
    config.production_url = url;
    let device = RelayPushDevice {
        id: "d1".into(),
        platform: PushPlatform::Apns,
        token: "a".repeat(64),
        app_id: "dev.mahcode.app".into(),
        environment: PushEnvironment::Production,
        title: "mahcode".into(),
    };
    let notice = Notice {
        kind: PushKind::TurnFinished,
        session_id: "s",
        machine_id: "m",
    };
    ApnsClient::new(config)
        .unwrap()
        .send(&device, &notice)
        .await;
    let apns = offers.lock().unwrap().clone();
    assert_eq!(apns.first(), Some(&vec![b"h2".to_vec()]));
}
