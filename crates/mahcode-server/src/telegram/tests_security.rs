//! The token stays in its 0600 file: not in responses, errors, state or logs.

use std::io::Write;
use std::net::SocketAddr;
use std::sync::{Arc, Mutex};

use axum::body::{Body, to_bytes};
use axum::extract::ConnectInfo;
use axum::http::{Method, Request, StatusCode, header};
use axum::{Extension, Router};
use serde_json::json;
use tower::ServiceExt;
use tracing_subscriber::fmt::MakeWriter;

use super::super::api::{ApiError, TelegramApi};
use super::super::fake::{TOKEN, error, eventually};
use super::{connected, fixture, handle_at, status, timing, wait_state};
use crate::relay_client::RelayCaller;
use crate::routes::build_router_with_api_security;

pub(crate) const BEARER: &str = "api-token-for-tests";
const SECRET_PART: &str = "SECRET-fake_token";

#[derive(Clone, Default)]
struct Logs(Arc<Mutex<Vec<u8>>>);

impl Write for Logs {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(bytes);
        Ok(bytes.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

impl<'a> MakeWriter<'a> for Logs {
    type Writer = Logs;
    fn make_writer(&'a self) -> Logs {
        self.clone()
    }
}

impl Logs {
    fn text(&self) -> String {
        String::from_utf8_lossy(&self.0.lock().unwrap()).into_owned()
    }
}

/// Set in the child process that runs the log capture alone.
const CAPTURE_CHILD: &str = "MAHCODE_TEST_LOG_CAPTURE_CHILD";

/// Runs one test of this module again in a process of its own.
fn run_alone(test: &str) {
    let (_, module) = module_path!().split_once("::").unwrap();
    let output = std::process::Command::new(std::env::current_exe().unwrap())
        .args([&format!("{module}::{test}"), "--exact", "--nocapture"])
        .env(CAPTURE_CHILD, "1")
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    // "1 passed": a name that matches no test would also exit successfully.
    assert!(
        output.status.success() && stdout.contains("1 passed"),
        "{stdout}\n{stderr}"
    );
}

#[tokio::test]
async fn unreachable_telegram_never_leaks_the_url() {
    // The capture needs a global subscriber (all threads), installed before
    // any code under test runs. Beside parallel tests, a log statement first
    // reached while it is being installed stays disabled for the whole process.
    if std::env::var_os(CAPTURE_CHILD).is_none() {
        return run_alone("unreachable_telegram_never_leaks_the_url");
    }
    let logs = Logs::default();
    // `init` also forwards `log` records (reqwest's), as the daemon does.
    tracing_subscriber::fmt()
        .with_max_level(tracing::Level::TRACE)
        .with_writer(logs.clone())
        .init();

    // Nothing listens on port 1.
    let url = "http://127.0.0.1:1";
    let api = TelegramApi::new(url, TOKEN.into()).unwrap();
    let failure = api.get_me().await.unwrap_err();
    assert!(matches!(failure, ApiError::Unreachable));
    assert!(!format!("{failure} {failure:?} {api:?}").contains(SECRET_PART));
    let failure = api.download("file", 10).await.unwrap_err();
    assert!(!format!("{failure} {failure:?}").contains(SECRET_PART));

    let dir = tempfile::TempDir::new().unwrap();
    let handle = handle_at(dir.path(), url, timing());
    let message = handle.connect(TOKEN).await.unwrap_err().to_string();
    assert!(!message.contains(SECRET_PART), "{message}");

    // A polling loop on a stored token logs its failures too.
    let f = connected().await;
    f.handle.stop().await;
    let offline = handle_at(f.dir.path(), url, timing());
    offline.start_if_enabled();
    wait_state(&offline, "error").await;
    assert!(!status(&offline).to_string().contains(SECRET_PART));
    offline.stop().await;

    // An error text from the far end that repeats the token is scrubbed.
    let f = connected().await;
    f.fake
        .always("getUpdates", error(500, &format!("boom {TOKEN}")));
    wait_state(&f.handle, "error").await;
    assert!(!status(&f.handle).to_string().contains(SECRET_PART));

    let text = logs.text();
    assert!(text.contains("polling failed"), "{text}");
    assert!(text.contains("starting new connection"), "{text}");
    assert!(!text.contains(SECRET_PART), "{text}");
}

#[cfg(unix)]
#[tokio::test]
async fn the_token_file_is_private_and_the_only_copy() {
    use std::os::unix::fs::PermissionsExt;

    let f = connected().await;
    let dir = f.dir.path().join("telegram");
    let mode = |name: &str| {
        std::fs::metadata(dir.join(name))
            .unwrap()
            .permissions()
            .mode()
            & 0o777
    };
    assert_eq!(mode(""), 0o700);
    assert_eq!(mode("token"), 0o600);
    assert_eq!(mode("state.json"), 0o600);
    let state = std::fs::read_to_string(dir.join("state.json")).unwrap();
    assert!(!state.contains(SECRET_PART));
}

pub(crate) async fn call(
    router: &Router,
    method: Method,
    uri: &str,
    body: Option<serde_json::Value>,
    bearer: bool,
) -> (StatusCode, String) {
    let mut request = Request::builder()
        .method(method)
        .uri(uri)
        .header(header::HOST, "127.0.0.1:4040");
    if bearer {
        request = request.header(header::AUTHORIZATION, format!("Bearer {BEARER}"));
    }
    let body = match body {
        Some(body) => {
            request = request.header(header::CONTENT_TYPE, "application/json");
            Body::from(body.to_string())
        }
        None => Body::empty(),
    };
    let response = router
        .clone()
        .oneshot(request.body(body).unwrap())
        .await
        .unwrap();
    let status = response.status();
    let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    (status, String::from_utf8_lossy(&bytes).into_owned())
}

#[tokio::test]
async fn routes_require_the_api_token_and_never_return_the_bot_token() {
    let f = fixture().await;
    let harness = crate::automation_test_support::harness();
    let router = build_router_with_api_security(harness.state, Some(BEARER.into()), false)
        .layer(Extension(f.handle.clone()));

    let connect = "/api/v1/telegram/connect";
    let body = json!({ "token": TOKEN });
    let (code, _) = call(&router, Method::POST, connect, Some(body.clone()), false).await;
    assert_eq!(code, StatusCode::UNAUTHORIZED);
    assert_eq!(f.fake.count("getMe"), 0);

    // Wrong types and unknown tokens answer without echoing the input.
    for bad in [
        json!({ "token": 5 }),
        json!({ "token": "1:SECRET-fake_token" }),
    ] {
        let (code, text) = call(&router, Method::POST, connect, Some(bad), true).await;
        assert_eq!(code, StatusCode::BAD_REQUEST);
        assert!(!text.contains(SECRET_PART), "{text}");
    }

    for (method, uri, body) in [
        (Method::POST, connect, Some(body)),
        (Method::GET, "/api/v1/telegram/status", None),
        (Method::POST, "/api/v1/telegram/link-code", None),
        (Method::POST, "/api/v1/telegram/test", None),
        (Method::DELETE, "/api/v1/telegram/links/7", None),
        (
            Method::PUT,
            "/api/v1/telegram/enabled",
            Some(json!({ "enabled": false })),
        ),
        (Method::POST, "/api/v1/telegram/disconnect", None),
    ] {
        let (_, text) = call(&router, method, uri, body, true).await;
        assert!(!text.contains(SECRET_PART), "{uri}: {text}");
    }
    assert_eq!(status(&f.handle)["state"], "not_connected");
}

#[tokio::test]
async fn relay_clients_may_view_and_revoke_but_not_grant() {
    let f = connected().await;
    let harness = crate::automation_test_support::harness();
    let router = build_router_with_api_security(harness.state, Some(BEARER.into()), false)
        .layer(Extension(f.handle.clone()))
        .layer(Extension(RelayCaller {
            device_id: "phone".into(),
        }));
    let (code, text) = call(&router, Method::GET, "/api/v1/telegram/status", None, true).await;
    assert_eq!(code, StatusCode::OK);
    assert!(text.contains("\"can_manage\":false"));
    assert!(!text.contains("?start="), "{text}");

    for (method, uri, body) in [
        (Method::POST, "connect", Some(json!({ "token": TOKEN }))),
        (Method::POST, "disconnect", None),
        (Method::POST, "link-code", None),
        (Method::PUT, "enabled", Some(json!({ "enabled": true }))),
    ] {
        let uri = format!("/api/v1/telegram/{uri}");
        let (code, text) = call(&router, method, &uri, body, true).await;
        assert_eq!(code, StatusCode::FORBIDDEN, "{uri}");
        assert!(text.contains("relay_forbidden"));
    }
    let off = Some(json!({ "enabled": false }));
    let (code, _) = call(&router, Method::PUT, "/api/v1/telegram/enabled", off, true).await;
    assert_eq!(code, StatusCode::OK);
    eventually("switched off", || status(&f.handle)["enabled"] == false).await;
}

/// Like the relay routes: a daemon without an API token serves these to
/// loopback only.
#[tokio::test]
async fn a_tokenless_daemon_serves_the_routes_to_loopback_only() {
    let f = fixture().await;
    let harness = crate::automation_test_support::harness();
    let router = build_router_with_api_security(harness.state, None, false)
        .layer(Extension(f.handle.clone()));
    for (peer, host, origin, expected) in [
        ("127.0.0.1:5000", "127.0.0.1:4040", None, StatusCode::OK),
        (
            "10.0.0.9:5000",
            "127.0.0.1:4040",
            None,
            StatusCode::SERVICE_UNAVAILABLE,
        ),
        (
            "127.0.0.1:5000",
            "evil.example",
            None,
            StatusCode::SERVICE_UNAVAILABLE,
        ),
        (
            "127.0.0.1:5000",
            "127.0.0.1:4040",
            Some("https://evil.example"),
            StatusCode::FORBIDDEN,
        ),
    ] {
        let mut request = Request::builder()
            .method(Method::POST)
            .uri("/api/v1/telegram/disconnect")
            .header(header::HOST, host);
        if let Some(origin) = origin {
            request = request.header(header::ORIGIN, origin);
        }
        let mut request = request.body(Body::empty()).unwrap();
        request
            .extensions_mut()
            .insert(ConnectInfo(peer.parse::<SocketAddr>().unwrap()));
        let response = router.clone().oneshot(request).await.unwrap();
        assert_eq!(response.status(), expected, "{peer} {host} {origin:?}");
    }
}
