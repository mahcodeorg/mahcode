//! Local stand-ins for the push services, invented keys, and a real relay.

use std::sync::{Arc, Mutex, OnceLock};

use axum::Router;
use axum::body::Bytes;
use axum::http::{Request, StatusCode, Version};
use axum::response::IntoResponse;
use serde_json::{Value, json};
use tokio::net::TcpListener;

use crate::AppState;
use crate::relay::push::PushGateway;
use crate::relay::push_apns::{ApnsClient, ApnsConfig, http_builder};
use crate::relay::push_fcm::{FcmClient, FcmConfig};
use crate::relay::{RelayConfig, RelayState, serve_relay};
use crate::relay_client::state::RelayStateFile;
use crate::relay_proto::ids::sha256_hex;

pub(crate) const APNS_TOKEN: &str =
    "a1b2c3d4e5f60718293a4b5c6d7e8f90a1b2c3d4e5f60718293a4b5c6d7e8f90";
pub(crate) const FCM_TOKEN: &str = "fcm-token_AAAA:bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
pub(crate) const SECRET: &str = "test-machine-secret";

#[derive(Clone)]
pub(crate) struct Recorded {
    pub method: String,
    pub path: String,
    pub version: Version,
    pub headers: axum::http::HeaderMap,
    pub body: String,
}

impl Recorded {
    pub(crate) fn json(&self) -> Value {
        serde_json::from_str(&self.body).expect("JSON body")
    }

    pub(crate) fn header(&self, name: &str) -> &str {
        self.headers[name].to_str().unwrap()
    }
}

pub(crate) type Responder = Arc<dyn Fn(&Recorded) -> (u16, Value) + Send + Sync>;

pub(crate) struct Fake {
    pub url: String,
    pub seen: Arc<Mutex<Vec<Recorded>>>,
    /// PEM of the TLS certificate, when the server speaks TLS.
    pub certificate: Option<String>,
}

impl Fake {
    pub(crate) fn requests(&self) -> Vec<Recorded> {
        self.seen.lock().unwrap().clone()
    }
}

pub(crate) fn always(status: u16, body: Value) -> Responder {
    Arc::new(move |_| (status, body.clone()))
}

async fn record(
    seen: &Mutex<Vec<Recorded>>,
    responder: &Responder,
    parts: axum::http::request::Parts,
    body: Bytes,
) -> axum::response::Response {
    let recorded = Recorded {
        method: parts.method.to_string(),
        path: parts.uri.path().to_string(),
        version: parts.version,
        headers: parts.headers,
        body: String::from_utf8_lossy(&body).into_owned(),
    };
    let (status, reply) = responder(&recorded);
    seen.lock().unwrap().push(recorded);
    let status = StatusCode::from_u16(status).unwrap();
    (status, axum::Json(reply)).into_response()
}

fn app(seen: Arc<Mutex<Vec<Recorded>>>, responder: Responder) -> Router {
    Router::new().fallback(move |request: Request<axum::body::Body>| {
        let (seen, responder) = (seen.clone(), responder.clone());
        async move {
            let (parts, body) = request.into_parts();
            let body = axum::body::to_bytes(body, 1 << 20).await.unwrap();
            record(&seen, &responder, parts, body).await
        }
    })
}

/// A plain HTTP server recording every request.
pub(crate) async fn fake(responder: Responder) -> Fake {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let router = app(seen.clone(), responder);
    tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    Fake {
        url,
        seen,
        certificate: None,
    }
}

/// Like APNs: TLS, offering HTTP/2 only.
pub(crate) async fn fake_http2(responder: Responder) -> Fake {
    use tokio_rustls::rustls::pki_types::{PrivateKeyDer, PrivatePkcs8KeyDer};
    use tokio_rustls::rustls::{ServerConfig, crypto};

    let issued = rcgen::generate_simple_self_signed(vec!["localhost".to_string()]).unwrap();
    let key = PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(issued.key_pair.serialize_der()));
    let mut config =
        ServerConfig::builder_with_provider(Arc::new(crypto::ring::default_provider()))
            .with_safe_default_protocol_versions()
            .unwrap()
            .with_no_client_auth()
            .with_single_cert(vec![issued.cert.der().clone()], key)
            .unwrap();
    config.alpn_protocols = vec![b"h2".to_vec()];
    let acceptor = tokio_rustls::TlsAcceptor::from(Arc::new(config));

    let seen = Arc::new(Mutex::new(Vec::new()));
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!(
        "https://localhost:{}",
        listener.local_addr().unwrap().port()
    );
    let record_into = seen.clone();
    tokio::spawn(async move {
        while let Ok((socket, _)) = listener.accept().await {
            let (acceptor, seen, responder) =
                (acceptor.clone(), record_into.clone(), responder.clone());
            tokio::spawn(async move {
                let Ok(stream) = acceptor.accept(socket).await else {
                    return;
                };
                let service =
                    hyper::service::service_fn(move |request: Request<hyper::body::Incoming>| {
                        let (seen, responder) = (seen.clone(), responder.clone());
                        async move {
                            use http_body_util::BodyExt as _;
                            let (parts, body) = request.into_parts();
                            let body = body.collect().await?.to_bytes();
                            Ok::<_, hyper::Error>(record(&seen, &responder, parts, body).await)
                        }
                    });
                let _ =
                    hyper::server::conn::http2::Builder::new(hyper_util::rt::TokioExecutor::new())
                        .serve_connection(hyper_util::rt::TokioIo::new(stream), service)
                        .await;
            });
        }
    });
    Fake {
        url,
        seen,
        certificate: Some(issued.cert.pem()),
    }
}

pub(crate) fn ec_key_pem() -> String {
    rcgen::KeyPair::generate().unwrap().serialize_pem()
}

pub(crate) fn rsa_key_pem() -> String {
    use rsa::pkcs8::{EncodePrivateKey as _, LineEnding};
    static KEY: OnceLock<String> = OnceLock::new();
    KEY.get_or_init(|| {
        rsa::RsaPrivateKey::new(&mut rsa::rand_core::OsRng, 2048)
            .unwrap()
            .to_pkcs8_pem(LineEnding::LF)
            .unwrap()
            .to_string()
    })
    .clone()
}

/// An APNs client whose two environments are the given servers.
pub(crate) fn apns_client(production: &Fake, sandbox: &Fake) -> Arc<ApnsClient> {
    let mut config = ApnsConfig::new(ec_key_pem().into_bytes(), "KEYID".into(), "TEAMID".into());
    config.production_url = production.url.clone();
    config.sandbox_url = sandbox.url.clone();
    let mut http = http_builder();
    for server in [production, sandbox] {
        if let Some(pem) = &server.certificate {
            http =
                http.add_root_certificate(reqwest::Certificate::from_pem(pem.as_bytes()).unwrap());
        }
    }
    Arc::new(ApnsClient::with_http(config, http.build().unwrap()).unwrap())
}

/// An FCM client; `server` answers both the OAuth and the send request.
pub(crate) fn fcm_client(server: &Fake) -> Arc<FcmClient> {
    Arc::new(
        FcmClient::new(FcmConfig {
            project_id: "test-project".into(),
            client_email: "push@test-project.invalid".into(),
            private_key: rsa_key_pem(),
            token_uri: format!("{}/token", server.url),
            base_url: server.url.clone(),
        })
        .unwrap(),
    )
}

/// An FCM stand-in answering sends with `status` and `body`.
pub(crate) async fn fake_fcm(status: u16, body: Value) -> Fake {
    fake(Arc::new(move |request| {
        if request.path == "/token" {
            (200, json!({ "access_token": "access", "expires_in": 3600 }))
        } else {
            (status, body.clone())
        }
    }))
    .await
}

pub(crate) struct TestRelay {
    pub url: String,
    pub machine_id: String,
    pub state: RelayState,
    _dir: tempfile::TempDir,
}

impl TestRelay {
    pub(crate) fn credential(&self) -> String {
        format!("{}.{SECRET}", self.machine_id)
    }

    /// Point the daemon's relay configuration at this relay.
    pub(crate) fn connect(&self, state: &AppState, dir: &std::path::Path) {
        connect_daemon(state, dir, &self.url, &self.machine_id);
    }
}

pub(crate) fn connect_daemon(state: &AppState, dir: &std::path::Path, url: &str, machine_id: &str) {
    state.relay.configure(
        state.db.clone(),
        dir.join("relay"),
        "127.0.0.1:0".to_string(),
    );
    let files = state.relay.runtime().unwrap().files;
    files.save_machine_secret(SECRET).unwrap();
    files
        .save_state(&RelayStateFile {
            relay_url: url.to_string(),
            machine_id: machine_id.to_string(),
            machine_name: "test".into(),
            enabled: true,
        })
        .unwrap();
}

/// The real relay with the given push services and one registered machine.
pub(crate) async fn relay(gateway: PushGateway) -> TestRelay {
    let dir = tempfile::tempdir().unwrap();
    let mut state = RelayState::open(RelayConfig {
        data_dir: dir.path().to_path_buf(),
        enroll_token: "e".repeat(32),
        trusted_proxies: Default::default(),
        max_machines: 4,
    })
    .unwrap();
    state.push = gateway;
    let machine_id = "0123456789abcdef0123456789abcdef".to_string();
    state
        .db
        .insert_machine(&machine_id, "test", &sha256_hex(SECRET))
        .unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(serve_relay(listener, state.clone(), std::future::pending()));
    TestRelay {
        url,
        machine_id,
        state,
        _dir: dir,
    }
}
