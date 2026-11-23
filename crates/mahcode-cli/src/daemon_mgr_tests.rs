//! Unit tests for `daemon_mgr`.
//!
//! Mock HTTP servers answer `GET /api/health` on ephemeral localhost ports so
//! every branch of [`check_daemon_health`] and [`ensure_daemon_running`] can
//! be exercised without a real daemon.

use std::time::{Duration, Instant};

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

use super::{
    LaunchPath, SPAWNED_MODEL_CONFIG_ENV, choose_launch_path, check_daemon_health, configure_spawned_daemon, ensure_daemon_running,
    open_browser,
};
use crate::config::{ConfiguredModel, MahcodeConfig};
use crate::error::CliError;

const HEALTH_OK: &str = r#"{"status":"ok","version":"0.1.0"}"#;

#[test]
fn spawned_daemon_receives_resolved_model_catalog_in_environment() {
    let config = MahcodeConfig {
        default_model: Some("wirellm/selected".to_string()),
        models: [(
            "wirellm/selected".to_string(),
            ConfiguredModel {
                name: Some("Selected".to_string()),
                context_window_tokens: Some(180_000),
                vision: None,
            },
        )]
        .into(),
        wirellm_key: Some("private-key".to_string()),
        max_provider_retries: Some(4),
        ..Default::default()
    };
    let mut command = std::process::Command::new("mahcode");

    configure_spawned_daemon(&mut command, &config).expect("daemon config is attached");

    let model_config = command
        .get_envs()
        .find_map(|(key, value)| {
            (key == std::ffi::OsStr::new(SPAWNED_MODEL_CONFIG_ENV))
                .then(|| value.expect("model config value is set"))
        })
        .expect("spawned daemon gets model config environment");
    let model_config: serde_json::Value = serde_json::from_str(
        model_config
            .to_str()
            .expect("model config environment is valid UTF-8"),
    )
    .expect("model config is JSON");
    assert_eq!(model_config["default_model"], "wirellm/selected");
    assert_eq!(model_config["max_provider_retries"], 4);
    assert_eq!(
        model_config["models"]["wirellm/selected"]["name"],
        "Selected"
    );
    assert_eq!(
        model_config["models"]["wirellm/selected"]["context_window_tokens"],
        180_000
    );
    assert!(
        command
            .get_args()
            .all(|argument| argument != std::ffi::OsStr::new("private-key"))
    );
}

/// Builds an HTTP response with the given status line and JSON body.
fn http_response(status_line: &str, body: &[u8]) -> Vec<u8> {
    let mut response = format!(
        "HTTP/1.1 {status_line}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    )
    .into_bytes();
    response.extend_from_slice(body);
    response
}

/// Reads a request from `stream` until the end of headers (`\r\n\r\n`) or EOF.
async fn read_request(stream: &mut TcpStream) {
    let mut buf = [0u8; 8192];
    let mut total = 0usize;
    while total < buf.len() {
        match stream.read(&mut buf[total..]).await {
            Ok(0) | Err(_) => return,
            Ok(n) => {
                total += n;
                if total >= 4 && buf[total - 4..total] == *b"\r\n\r\n" {
                    return;
                }
            }
        }
    }
}

/// Spawns a mock health server that answers every request with `status_line`/`body`.
/// Returns the ephemeral port it listens on.
async fn mock_health_server(status_line: &str, body: &[u8]) -> u16 {
    let listener = TcpListener::bind("127.0.0.1:0")
        .await
        .expect("failed to bind ephemeral mock port");
    let port = listener.local_addr().expect("mock local addr").port();

    let response = http_response(status_line, body);
    tokio::spawn(async move {
        loop {
            let Ok((mut stream, _)) = listener.accept().await else {
                continue;
            };
            let response = response.clone();
            tokio::spawn(async move {
                let _ = read_request(&mut stream).await;
                let _ = stream.write_all(&response).await;
                let _ = stream.shutdown().await;
            });
        }
    });

    port
}

/// Binds an ephemeral listener and drops it, returning a port nothing is listening on.
async fn free_port() -> u16 {
    let listener = TcpListener::bind("127.0.0.1:0")
        .await
        .expect("failed to bind ephemeral port");
    let port = listener.local_addr().expect("local addr").port();
    drop(listener);
    port
}

/// Spawns a mock that accepts connections but never responds.
async fn hanging_health_server() -> u16 {
    let listener = TcpListener::bind("127.0.0.1:0")
        .await
        .expect("failed to bind ephemeral hang port");
    let port = listener.local_addr().expect("local addr").port();

    tokio::spawn(async move {
        loop {
            let Ok((stream, _)) = listener.accept().await else {
                continue;
            };
            tokio::spawn(async move {
                // Hold the connection open without responding so reqwest's
                // 500ms read timeout trips instead of an immediate EOF.
                let _ = (stream, tokio::time::sleep(Duration::from_secs(10)).await);
            });
        }
    });

    port
}

fn test_config(port: u16) -> MahcodeConfig {
    MahcodeConfig {
        server_port: Some(port),
        server_host: Some("127.0.0.1".to_string()),
        ..Default::default()
    }
}

// ---------------------------------------------------------------------------
// check_daemon_health
// ---------------------------------------------------------------------------

#[tokio::test]
async fn check_daemon_health_returns_true_for_ok() {
    let port = mock_health_server("200 OK", HEALTH_OK.as_bytes()).await;
    assert!(check_daemon_health("127.0.0.1", port).await.unwrap());
}

#[tokio::test]
async fn check_daemon_health_returns_false_for_server_error() {
    let port = mock_health_server("500 Internal Server Error", b"{\"status\":\"error\"}").await;
    assert!(!check_daemon_health("127.0.0.1", port).await.unwrap());
}

#[tokio::test]
async fn check_daemon_health_returns_false_for_invalid_json() {
    let port = mock_health_server("200 OK", b"{not valid json").await;
    assert!(!check_daemon_health("127.0.0.1", port).await.unwrap());
}

#[tokio::test]
async fn check_daemon_health_returns_false_on_connection_refused() {
    let port = free_port().await;
    assert!(!check_daemon_health("127.0.0.1", port).await.unwrap());
}

#[tokio::test]
async fn check_daemon_health_returns_false_on_timeout() {
    let port = hanging_health_server().await;
    let start = Instant::now();
    let healthy = check_daemon_health("127.0.0.1", port).await.unwrap();
    assert!(!healthy);
    assert!(
        start.elapsed() >= Duration::from_millis(450),
        "health check should honor the 500ms timeout, took {:?}",
        start.elapsed()
    );
}

// ---------------------------------------------------------------------------
// open_browser
// ---------------------------------------------------------------------------

#[test]
fn open_browser_uses_platform_opener() {
    // Under `cfg!(test)` the opener is never invoked: this returns Ok
    // without calling `/usr/bin open http://127.0.0.1:1/api/health`.
    assert!(open_browser("http://127.0.0.1:1/api/health").is_ok());
}

#[test]
fn open_browser_respects_mahcode_no_browser() {
    unsafe {
        std::env::set_var("MAHCODE_NO_BROWSER", "1");
    }
    let result = open_browser("http://127.0.0.1:1/api/health");
    unsafe {
        std::env::remove_var("MAHCODE_NO_BROWSER");
    }
    assert!(
        result.is_ok(),
        "MAHCODE_NO_BROWSER must suppress the browser opener"
    );
}

// ---------------------------------------------------------------------------
// ensure_daemon_running
// ---------------------------------------------------------------------------

#[tokio::test(flavor = "multi_thread")]
async fn ensure_daemon_running_is_no_op_when_already_healthy() {
    let port = mock_health_server("200 OK", HEALTH_OK.as_bytes()).await;
    let config = test_config(port);

    let start = Instant::now();
    let result = ensure_daemon_running(&config, Duration::from_secs(5));
    let elapsed = start.elapsed();

    assert!(result.is_ok(), "{result:?}");
    assert!(
        elapsed < Duration::from_secs(1),
        "healthy daemon must not trigger polling or a spawn, took {elapsed:?}"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn ensure_daemon_running_errors_after_timeout() {
    let port = free_port().await;
    let config = test_config(port);

    let start = Instant::now();
    let result = ensure_daemon_running(&config, Duration::from_millis(300));
    let elapsed = start.elapsed();

    assert!(
        matches!(result, Err(CliError::Daemon(_))),
        "expected Daemon error, got {result:?}"
    );
    // The spawn takes a moment, then the full timeout should elapse.
    assert!(
        elapsed >= Duration::from_millis(200) && elapsed < Duration::from_secs(2),
        "should poll for roughly the full timeout, took {elapsed:?}"
    );
}

#[test]
fn installed_service_on_same_port_is_started_instead_of_spawning() {
    assert_eq!(choose_launch_path(Some(4040), 4040), LaunchPath::Service);
    assert_eq!(choose_launch_path(Some(4040), 4041), LaunchPath::Spawn);
    assert_eq!(choose_launch_path(None, 4040), LaunchPath::Spawn);
}
