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

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use std::path::PathBuf;
use std::time::Duration;

use serde_json::json;
use tokio::net::TcpListener;

use crate::daemon_mgr::check_daemon_health;
use mahcode_server::{DaemonConfig, ProjectRecord, SessionRecord, start_server};
use mahcode_tui::TuiModal;

use super::*;

fn test_config(port: u16) -> MahcodeConfig {
    MahcodeConfig {
        server_port: Some(port),
        server_host: Some("127.0.0.1".to_string()),
        ..Default::default()
    }
}

#[test]
fn run_message_command_forwards_the_configured_model_id() {
    let config = MahcodeConfig {
        default_model: Some("wirellm/selected-model".to_string()),
        ..Default::default()
    };
    let session_id = SessionId::new();

    let command = run_message_command(session_id, "prompt".to_string(), &config);

    assert!(matches!(
        command,
        WsCommand::SendMessage {
            model: Some(model),
            ..
        } if model == "wirellm/selected-model"
    ));
}

#[test]
fn session_model_hydration_validates_saved_and_default_ids() {
    let mut app = App::new();
    app.available_models = vec![mahcode_tui::modals::ModelSummary {
        id: "openai/gpt-4o".to_string(),
        provider: "openai".to_string(),
        name: "GPT-4o".to_string(),
    }];

    apply_session_model(&mut app, Some("openai/gpt-4o"), None);
    assert_eq!(app.active_model.as_deref(), Some("openai/gpt-4o"));
    assert_eq!(app.input.model_label, "OpenAI / GPT-4o");

    apply_session_model(&mut app, Some("stale/model"), Some("openai/gpt-4o"));
    assert_eq!(app.active_model.as_deref(), Some("openai/gpt-4o"));

    apply_session_model(&mut app, None, Some("not-configured"));
    assert_eq!(app.active_model, None);
    assert!(app.input.model_label.is_empty());
}

#[test]
fn transcript_hydration_sums_provider_usage_across_hidden_compaction_checkpoints() {
    let session_id = SessionId::new();
    let record = |role, content: &str, token_usage| {
        serde_json::from_value::<MessageRecord>(json!({
            "id": mahcode_core::MessageId::new(),
            "session_id": session_id,
            "role": role,
            "content": content,
            "thinking": null,
            "token_usage": token_usage,
            "created_at": "2025-01-01T00:00:00Z",
            "tool_calls": []
        }))
        .expect("message record deserializes")
    };
    let messages = vec![
        record(
            Role::Assistant,
            "before compaction",
            Some(TokenUsage {
                input_tokens: 100,
                output_tokens: 40,
                ..Default::default()
            }),
        ),
        record(
            Role::System,
            "<conversation-checkpoint>estimated 500 tokens</conversation-checkpoint>",
            Some(TokenUsage {
                input_tokens: 500,
                ..Default::default()
            }),
        ),
        record(
            Role::Assistant,
            "after compaction",
            Some(TokenUsage {
                input_tokens: 70,
                output_tokens: 25,
                ..Default::default()
            }),
        ),
    ];
    let mut app = App::new();

    populate_transcript_from_messages(&mut app, messages);

    assert_eq!(app.session_token_usage.input_tokens, 170);
    assert_eq!(app.session_token_usage.output_tokens, 65);
    assert_eq!(app.transcript.items().len(), 2);
    assert!(matches!(
        &app.transcript.items()[0],
        TranscriptItem::Assistant { content, .. } if content == "before compaction"
    ));
    assert!(matches!(
        &app.transcript.items()[1],
        TranscriptItem::Assistant { content, .. } if content == "after compaction"
    ));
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
        models: Default::default(),
        default_model: None,
        max_provider_retries: 10,
    };
    tokio::spawn(async move {
        let _ = start_server(config, Some(rx), None, None).await;
    });
    tx
}

/// Poll the health endpoint until the daemon answers or the deadline passes.
async fn wait_for_health(port: u16) {
    let deadline = std::time::Instant::now() + Duration::from_secs(10);
    loop {
        if check_daemon_health("127.0.0.1", port)
            .await
            .unwrap_or(false)
        {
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
    assert!(handle_config(Some("max_provider_retries".to_string()), &config).is_ok());
    assert!(handle_config(None, &config).is_ok());
}

#[test]
fn daemon_config_receives_provider_retry_limit() {
    let config = MahcodeConfig {
        max_provider_retries: Some(6),
        ..Default::default()
    };
    assert_eq!(
        super::daemon_config("127.0.0.1", 4040, &config).max_provider_retries,
        6
    );
}

// ---------------------------------------------------------------------------
// `serve`
// ---------------------------------------------------------------------------

#[tokio::test]
async fn handle_serve_rejects_invalid_listen_address() {
    let config = MahcodeConfig::default();
    let err = handle_serve(Some(0), Some("not-an-address".to_string()), &config)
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
    let config = MahcodeConfig::default();

    // No daemon is running and there is no TTY: an invalid `continue_session`
    // must fail inside `handle_tui` during session-id validation — before
    // `ensure_daemon_running` is invoked and before the TUI event loop ever
    // starts. That proves `handle_run(None, ...)` delegates to `handle_tui`
    // (passing the session through) instead of running an inline agent turn.
    let err = handle_run(None, Some("invalid-session-uuid".into()), &config)
        .await
        .unwrap_err();
    assert!(matches!(err, CliError::Config(_)), "{err:?}");
    assert!(
        err.to_string()
            .contains("invalid session id 'invalid-session-uuid'"),
        "{err:?}"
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
        .json(&json!({ "path": std::env::current_dir().expect("cwd exists"), "name": "proj" }))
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

// ---------------------------------------------------------------------------
// `tui` — auto session resolution
// ---------------------------------------------------------------------------

/// With no sessions (and no projects) on the daemon, resolving a session for
/// `handle_tui(None, ...)` registers a project for the current directory and
/// creates a new "Interactive Session" bound to it.
#[tokio::test(flavor = "multi_thread")]
async fn resolve_or_create_session_creates_interactive_session_when_empty() {
    let port = free_port().await;
    let dir = test_tmp_dir("tui-resolve-empty");
    let _shutdown = spawn_daemon(port, &dir).await;
    wait_for_health(port).await;

    let base_url = format!("http://127.0.0.1:{port}");
    let session_id = resolve_or_create_session(&base_url)
        .await
        .expect("session resolves when daemon is empty");

    let client = reqwest::Client::new();
    let sessions: Vec<SessionRecord> = client
        .get(format!("{base_url}/api/sessions"))
        .send()
        .await
        .expect("session list request succeeds")
        .json()
        .await
        .expect("session list decodes");
    assert_eq!(sessions.len(), 1, "exactly one session must exist");
    assert_eq!(sessions[0].id, session_id);
    assert_eq!(sessions[0].agent, "Code");
    assert_eq!(sessions[0].title.as_deref(), Some("Interactive Session"));
    assert!(!sessions[0].project_id.is_empty());

    // The project was registered for the current working directory.
    let projects: Vec<ProjectRecord> = client
        .get(format!("{base_url}/api/projects"))
        .send()
        .await
        .expect("project list request succeeds")
        .json()
        .await
        .expect("project list decodes");
    assert_eq!(projects.len(), 1);
    assert_eq!(projects[0].id, sessions[0].project_id);
    assert_eq!(
        projects[0].path,
        std::env::current_dir().expect("current directory is readable")
    );
}

/// Startup resumes the newest session in the current working directory even
/// when another project's session is newer globally.
#[tokio::test(flavor = "multi_thread")]
async fn resolve_or_create_session_resumes_most_recent_session() {
    let port = free_port().await;
    let dir = test_tmp_dir("tui-resolve-resume");
    let _shutdown = spawn_daemon(port, &dir).await;
    wait_for_health(port).await;

    let base_url = format!("http://127.0.0.1:{port}");
    let client = reqwest::Client::new();

    let project: ProjectRecord = client
        .post(format!("{base_url}/api/projects"))
        .json(&json!({ "path": std::env::current_dir().expect("cwd exists"), "name": "proj" }))
        .send()
        .await
        .expect("project created")
        .json()
        .await
        .expect("project body");
    let project_id = project.id;

    let first: SessionRecord = client
        .post(format!("{base_url}/api/sessions"))
        .json(&json!({ "project_id": project_id, "agent": "coder", "title": "First" }))
        .send()
        .await
        .expect("first session created")
        .json()
        .await
        .expect("first session body");

    // `list_sessions` orders by whole-second `created_at`; create a newer
    // session for another project to guard against daemon-global selection.
    tokio::time::sleep(Duration::from_secs(2)).await;

    let other_project: ProjectRecord = client
        .post(format!("{base_url}/api/projects"))
        .json(&json!({ "path": test_tmp_dir("other-project"), "name": "other" }))
        .send()
        .await
        .expect("other project created")
        .json()
        .await
        .expect("other project body");

    let second: SessionRecord = client
        .post(format!("{base_url}/api/sessions"))
        .json(&json!({ "project_id": other_project.id, "agent": "coder", "title": "Newer other-project session" }))
        .send()
        .await
        .expect("second session created")
        .json()
        .await
        .expect("second session body");

    let resolved = resolve_or_create_session(&base_url)
        .await
        .expect("session resolves");
    assert_eq!(resolved, first.id, "current-project session is resumed");
    assert_ne!(
        resolved, second.id,
        "newer foreign-project session is ignored"
    );

    // No duplicate project or session was created.
    let sessions: Vec<SessionRecord> = client
        .get(format!("{base_url}/api/sessions"))
        .send()
        .await
        .expect("session list request succeeds")
        .json()
        .await
        .expect("session list decodes");
    assert_eq!(sessions.len(), 2);
}

/// With projects but no sessions, resolving reuses an existing project
/// instead of registering a duplicate.
#[tokio::test(flavor = "multi_thread")]
async fn resolve_or_create_session_reuses_existing_project() {
    let port = free_port().await;
    let dir = test_tmp_dir("tui-resolve-reuse-project");
    let _shutdown = spawn_daemon(port, &dir).await;
    wait_for_health(port).await;

    let base_url = format!("http://127.0.0.1:{port}");
    let client = reqwest::Client::new();

    let project: ProjectRecord = client
        .post(format!("{base_url}/api/projects"))
        .json(&json!({ "path": std::env::current_dir().expect("cwd exists"), "name": "proj" }))
        .send()
        .await
        .expect("project created")
        .json()
        .await
        .expect("project body");

    let session_id = resolve_or_create_session(&base_url)
        .await
        .expect("session resolves");

    let sessions: Vec<SessionRecord> = client
        .get(format!("{base_url}/api/sessions"))
        .send()
        .await
        .expect("session list request succeeds")
        .json()
        .await
        .expect("session list decodes");
    assert_eq!(sessions.len(), 1);
    assert_eq!(sessions[0].id, session_id);
    assert_eq!(sessions[0].project_id, project.id);

    let projects: Vec<ProjectRecord> = client
        .get(format!("{base_url}/api/projects"))
        .send()
        .await
        .expect("project list request succeeds")
        .json()
        .await
        .expect("project list decodes");
    assert_eq!(projects.len(), 1, "no duplicate project is registered");
    assert_eq!(projects[0].id, project.id);
}

// ---------------------------------------------------------------------------
// `tui` — Ctrl+C exit guard (plain `q` never quits)
// ---------------------------------------------------------------------------

fn ctrl_c() -> KeyEvent {
    KeyEvent::new(KeyCode::Char('c'), KeyModifiers::CONTROL)
}

fn quit_key() -> KeyEvent {
    KeyEvent::new(KeyCode::Char('q'), KeyModifiers::NONE)
}

#[test]
fn ctrl_c_always_quits() {
    // `Ctrl+C` quits on an empty buffer...
    let app = App::new();
    assert!(
        tui_should_quit(ctrl_c(), &app),
        "Ctrl+C on an empty buffer quits"
    );
    // ...even with a non-empty input buffer...
    let mut app = App::new();
    app.input.insert_char('x');
    assert!(
        tui_should_quit(ctrl_c(), &app),
        "Ctrl+C quits with a non-empty buffer"
    );
    // ...and even with a modal open.
    app.active_modal = Some(TuiModal::Help);
    assert!(
        tui_should_quit(ctrl_c(), &app),
        "Ctrl+C quits with a modal open"
    );
}

#[test]
fn ctrl_shift_c_is_left_for_tui_copy_shortcut() {
    let app = App::new();
    let key = KeyEvent::new(
        KeyCode::Char('c'),
        KeyModifiers::CONTROL | KeyModifiers::SHIFT,
    );
    assert!(!tui_should_quit(key, &app));
    assert!(tui_should_quit(ctrl_c(), &app), "plain Ctrl+C still quits");
}

#[test]
fn plain_q_never_quits() {
    // Plain `q` must never quit the TUI — it belongs in the input buffer so
    // users can type words like "quick", "query", "quit", "sequence".
    let app = App::new();
    assert!(!tui_should_quit(quit_key(), &app), "`q` must not quit");
    let mut app = App::new();
    app.input.insert_char('x');
    app.active_modal = Some(TuiModal::Help);
    assert!(
        !tui_should_quit(quit_key(), &app),
        "`q` must not quit, even with a non-empty buffer or an open modal"
    );
}

#[test]
fn non_quit_keys_never_exit() {
    let app = App::new();
    for key in [
        KeyEvent::new(KeyCode::Char('q'), KeyModifiers::NONE), // plain `q`: types into the buffer
        KeyEvent::new(KeyCode::Char('x'), KeyModifiers::NONE),
        KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE),
        KeyEvent::new(KeyCode::Char('c'), KeyModifiers::NONE), // plain `c`, no Ctrl
        KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE),
    ] {
        assert!(
            !tui_should_quit(key, &app),
            "{key:?} should not quit the TUI"
        );
    }
}

#[test]
fn tui_tick_rate_is_30_fps() {
    // 33 ms per tick ≈ 30 FPS: the gradient running animation stays fluid
    // instead of stuttering at the old 4 FPS (250 ms).
    assert_eq!(TUI_TICK_RATE, Duration::from_millis(33));
}
