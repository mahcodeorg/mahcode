//! Unit tests for `handlers` — subcommand dispatch and the `serve`, `web`,
//! `tui`, `run`, and `config` handlers.
//!
//! Lives in a sibling file per the project's mandatory test-separation rule:
//! never at the bottom of `handlers.rs`.
//!
//! Tests that need a live daemon spin one up in-process with
//! [`mahcode_server::daemon::start_server`] on an ephemeral port and a
//! throwaway temp directory, then shut it down cleanly when the test ends.
//! No browser is ever opened and no detached child process is spawned.

use std::path::PathBuf;
use std::time::Duration;

use serde_json::json;
use tokio::net::TcpListener;

use mahcode_server::{DaemonConfig, start_server};

use super::*;

fn test_config(port: u16) -> MahcodeConfig {
    MahcodeConfig {
        server_port: Some(port),
        server_host: Some("127.0.0.1".to_string()),
        ..Default::default()
    }
}

fn test_tmp_dir(suffix: &str) -> PathBuf {
    std::env::temp_dir().join(format!(
        "mahcode-cli-handlers-test-{}-{}",
        std::process::id(),
        suffix
    ))
}

/// Bind an ephemeral listener and drop it, returning a port nothing is
/// listening on (small race window, acceptable in tests).
async fn free_port() -> u16 {
    let listener = TcpListener::bind("127.0.0.1:0")
        .await
        .expect("failed to bind ephemeral mock port");
    let port = listener.local_addr().expect("mock local addr").port();
    drop(listener);
    port
}

/// Start a real `mahcode-server` daemon in-process on `port`, returning a
/// shutdown sender. Dropping the sender without triggering it shuts the
/// daemon down gracefully when the test task ends.
async fn spawn_daemon(port: u16, dir: &std::path::Path) -> tokio::sync::oneshot::Sender<()> {
    std::fs::create_dir_all(dir).expect("test directory created");
    let (tx, rx) = tokio::sync::oneshot::channel();
    let config = DaemonConfig {
        host: "127.0.0.1".to_string(),
        port,
        pid_file: dir.join("daemon.pid"),
        db_path: dir.join("daemon.db"),
        transcripts_dir: dir.join("transcripts"),
    };
    tokio::spawn(async move {
        let _ = start_server(config, Some(rx)).await;
    });
    tx
}

/// Poll the health endpoint until the daemon answers or the deadline passes.
async fn wait_for_health(port: u16) {
    let deadline = std::time::Instant::now() + Duration::from_secs(10);
    loop {
        if check_daemon_health("127.0.0.1", port).await.unwrap_or(false) {
            return;
        }
        if std::time::Instant::now() >= deadline {
            panic!("daemon at port {port} did not become healthy");
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}

// ---------------------------------------------------------------------------
// `config`
// ---------------------------------------------------------------------------

#[test]
fn handle_config_rejects_unknown_key() {
    let config = MahcodeConfig::default();
    let err = handle_config(Some("bogus.key".to_string()), &config)
        .unwrap_err()
        .to_string();
    assert!(err.contains("unknown configuration key: bogus.key"));
}

#[test]
fn handle_config_known_key_and_full_dump_succeed() {
    let config = MahcodeConfig::default();
    assert!(handle_config(Some("server_port".to_string()), &config).is_ok());
    assert!(handle_config(None, &config).is_ok());
}

// ---------------------------------------------------------------------------
// `serve`
// ---------------------------------------------------------------------------

#[tokio::test]
async fn handle_serve_rejects_invalid_listen_address() {
    let config = MahcodeConfig::default();
    let err = handle_serve(
        Some(0),
        Some("not-an-address".to_string()),
        &config,
    )
    .await
    .unwrap_err();
    assert!(matches!(err, CliError::Server(_)));
}

// ---------------------------------------------------------------------------
// `web`
// ---------------------------------------------------------------------------

#[tokio::test(flavor = "multi_thread")]
async fn handle_web_happy_path_does_not_open_browser() {
    let port = free_port().await;
    let dir = test_tmp_dir("web-happy");
    let _shutdown = spawn_daemon(port, &dir).await;
    wait_for_health(port).await;

    let config = test_config(port);
    let result = handle_web(Some(port), true, &config).await;
    assert!(result.is_ok(), "{result:?}");
    // The daemon must still be reachable after the handler returns.
    assert!(
        check_daemon_health("127.0.0.1", port).await.unwrap(),
        "daemon should survive handle_web"
    );
}

// ---------------------------------------------------------------------------
// `run`
// ---------------------------------------------------------------------------

#[tokio::test(flavor = "multi_thread")]
async fn handle_run_rejects_invalid_continue_session() {
    let config = MahcodeConfig::default();
    let err = handle_run(
        Some("hi".to_string()),
        Some("not-a-uuid".to_string()),
        &config,
    )
    .await
    .unwrap_err();
    assert!(matches!(err, CliError::Config(_)));
}

#[tokio::test(flavor = "multi_thread")]
async fn handle_run_without_prompt_delegates_to_tui() {
    let port = free_port().await;
    let dir = test_tmp_dir("run-tui");
    let shutdown = spawn_daemon(port, &dir).await;
    wait_for_health(port).await;

    let config = test_config(port);

    // On a TTY (e.g. a macOS interactive shell) `TerminalGuard::new()` succeeds,
    // so `handle_tui` enters the event loop and nothing here types `q`. Drop the
    // daemon shutdown sender after 100ms: the WebSocket stream ends,
    // `client.next()` yields `None`, and the loop exits instead of hanging for
    // the full 10s timeout. On a non-TTY `TerminalGuard::new()` fails first,
    // so either outcome is valid.
    let _ = tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(100)).await;
        drop(shutdown);
    });

    let outcome = tokio::time::timeout(Duration::from_secs(10), handle_run(None, None, &config))
        .await
        .expect("tui delegation must not hang");
    assert!(
        matches!(outcome, Ok(()) | Err(CliError::Tui(_))),
        "{outcome:?}"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn handle_run_submits_message_via_websocket() {
    let port = free_port().await;
    let dir = test_tmp_dir("run-happy");
    let _shutdown = spawn_daemon(port, &dir).await;
    wait_for_health(port).await;

    let config = test_config(port);
    let client = reqwest::Client::new();
    let base = format!("http://127.0.0.1:{port}");

    // `send_message` requires a persisted session: create a project, then a
    // session, via the REST API.
    let project: serde_json::Value = client
        .post(format!("{base}/api/projects"))
        .json(&json!({ "path": "/tmp/proj", "name": "proj" }))
        .send()
        .await
        .expect("project created")
        .json()
        .await
        .expect("project body");
    let project_id = project["id"].as_str().expect("project id").to_string();

    let session: serde_json::Value = client
        .post(format!("{base}/api/sessions"))
        .json(&json!({ "project_id": project_id, "agent": "cli-test" }))
        .send()
        .await
        .expect("session created")
        .json()
        .await
        .expect("session body");
    let session_id = session["id"].as_str().expect("session id").to_string();

    let result = handle_run(
        Some("fix the bug".to_string()),
        Some(session_id.clone()),
        &config,
    )
    .await;
    assert!(result.is_ok(), "{result:?}");

    // The daemon must still be reachable after the handler returns.
    assert!(
        check_daemon_health("127.0.0.1", port).await.unwrap(),
        "daemon should survive handle_run"
    );
}
