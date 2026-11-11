//! Tests for herdr pane reporting.

use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixListener;
use std::sync::mpsc;
use std::thread;

use mahcode_core::{PermissionCapability, SessionId};
use mahcode_tui::{App, PermissionPromptState, TuiModal};
use serde_json::Value;

use super::*;

/// Fake herdr socket: answers `ok` to every request and forwards each
/// parsed request to the returned channel.
fn fake_herdr(suffix: &str) -> (PathBuf, mpsc::Receiver<Value>) {
    let path = std::env::temp_dir().join(format!(
        "mahcode-herdr-test-{}-{suffix}.sock",
        std::process::id()
    ));
    let _ = std::fs::remove_file(&path);
    let listener = UnixListener::bind(&path).expect("bind fake herdr socket");
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { break };
            let mut line = String::new();
            if BufReader::new(&stream).read_line(&mut line).is_err() {
                continue;
            }
            let _ = stream.write_all(b"{\"id\":\"x\",\"result\":{\"type\":\"ok\"}}\n");
            if tx
                .send(serde_json::from_str(&line).expect("request is json"))
                .is_err()
            {
                break;
            }
        }
    });
    (path, rx)
}

fn drain(rx: &mpsc::Receiver<Value>) -> Vec<Value> {
    rx.recv_timeout(Duration::from_millis(500))
        .into_iter()
        .chain(std::iter::from_fn(|| {
            rx.recv_timeout(Duration::from_millis(100)).ok()
        }))
        .collect()
}

fn methods(requests: &[Value]) -> Vec<&str> {
    requests
        .iter()
        .map(|r| r["method"].as_str().unwrap())
        .collect()
}

#[test]
fn pane_report_maps_app_state() {
    let mut app = App::new();
    assert_eq!(pane_report(&app).state, "idle");

    app.is_running = true;
    assert_eq!(pane_report(&app).state, "working");

    let id = SessionId::new();
    app.active_modal = Some(TuiModal::Permission(PermissionPromptState::new(
        id,
        id,
        "req-1",
        "read",
        "/outside/file",
        "/outside",
        PermissionCapability::Read,
    )));
    assert_eq!(
        pane_report(&app).state,
        "blocked",
        "pending decision blocks the pane"
    );
}

#[test]
fn sync_claims_pane_and_registers_resume_command() {
    let (path, rx) = fake_herdr("claim");
    let mut reporter = HerdrReporter::new(path, "w1:p1".into(), None);
    let mut app = App::new();
    let id = SessionId::new();
    app.active_session_id = Some(id);
    app.session_title = "fix the bug".into();

    reporter.sync(&app);
    let requests = drain(&rx);
    assert_eq!(
        methods(&requests),
        [
            "pane.report_agent",
            "pane.report_agent_session",
            "pane.report_metadata"
        ]
    );

    let state = &requests[0]["params"];
    assert_eq!(state["pane_id"], "w1:p1");
    assert_eq!(state["source"], "custom:mahcode");
    assert_eq!(state["agent"], "mahcode");
    assert_eq!(state["state"], "idle");
    assert_eq!(state["agent_session_id"], id.to_string());

    let session = &requests[1]["params"];
    let argv: Vec<&str> = session["resume_argv"]
        .as_array()
        .unwrap()
        .iter()
        .map(|a| a.as_str().unwrap())
        .collect();
    assert_eq!(argv, ["mahcode", "tui", "--session", &id.to_string()]);
    assert_eq!(requests[2]["params"]["title"], "fix the bug");

    let seqs: Vec<u64> = requests
        .iter()
        .map(|r| r["params"]["seq"].as_u64().unwrap())
        .collect();
    assert!(
        seqs.windows(2).all(|w| w[0] < w[1]),
        "seq strictly increases: {seqs:?}"
    );
}

#[test]
fn sync_only_sends_what_changed() {
    let (path, rx) = fake_herdr("delta");
    let mut reporter = HerdrReporter::new(path, "w1:p1".into(), None);
    let mut app = App::new();
    app.active_session_id = Some(SessionId::new());
    app.session_title = "t".into();
    reporter.sync(&app);
    drain(&rx);

    reporter.sync(&app);
    assert!(drain(&rx).is_empty(), "unchanged state sends nothing");

    app.is_running = true;
    reporter.sync(&app);
    let requests = drain(&rx);
    assert_eq!(methods(&requests), ["pane.report_agent"]);
    assert_eq!(requests[0]["params"]["state"], "working");
}

#[test]
fn resume_command_keeps_remote_address_but_not_token() {
    let (path, rx) = fake_herdr("remote");
    let mut reporter = HerdrReporter::new(path, "w1:p1".into(), Some("http://10.0.0.5:4040"));
    let mut app = App::new();
    let id = SessionId::new();
    app.active_session_id = Some(id);
    reporter.sync(&app);
    let requests = drain(&rx);
    assert_eq!(
        requests[1]["params"]["resume_argv"],
        serde_json::json!([
            "mahcode",
            "tui",
            "--address",
            "http://10.0.0.5:4040",
            "--session",
            id.to_string()
        ])
    );
}

#[test]
fn release_only_after_a_claim() {
    let (path, rx) = fake_herdr("release");
    let mut reporter = HerdrReporter::new(path, "w1:p1".into(), None);
    reporter.release();
    assert!(drain(&rx).is_empty(), "never-claimed pane is not released");

    reporter.sync(&App::new());
    drain(&rx);
    reporter.release();
    assert_eq!(methods(&drain(&rx)), ["pane.release_agent"]);
}

#[test]
fn missing_socket_is_ignored() {
    let mut reporter = HerdrReporter::new(
        PathBuf::from("/nonexistent/mahcode-herdr.sock"),
        "w1:p1".into(),
        None,
    );
    reporter.sync(&App::new());
    reporter.release();
}
