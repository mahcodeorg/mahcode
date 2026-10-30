//! Subcommand handlers for the `mahcode` CLI.
//!
//! Each handler maps one [`crate::cli::Commands`] variant to an action:
//! starting the Axum daemon (`serve`), launching the embedded Web UI (`web`),
//! entering the terminal TUI (`tui`), running an agent turn (`run`), or
//! inspecting configuration (`config`). [`dispatch`] routes a resolved
//! [`Commands`] value to the corresponding handler.
//!
//! All handlers are async: the daemon, the WebSocket client, and the TUI
//! event loop are all driven by [`tokio`]. Handlers never spawn the daemon
//! themselves — [`ensure_daemon_running`](crate::daemon_mgr::ensure_daemon_running)
//! guarantees one is reachable first, auto-spawning a detached
//! `mahcode serve` process when needed.

use std::env;
use std::process::Command;
use std::str::FromStr;
use std::time::Duration;

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use crossterm::terminal::size as terminal_size;
use mahcode_core::{Role, SessionId, TokenUsage};
use mahcode_server::{DaemonConfig, MessageRecord, SessionRecord, default_data_dir, start_server};
use mahcode_tui::{
    App, EventHandler, SidePanelMode, SkillSuggestion, TerminalGuard, ThinkingState, ToolCardState,
    TranscriptItem, TuiEvent, TuiWsClient, WsClientConfig, WsCommand, WsServerMessage,
    modals::{ModelSummary, SessionSummary},
};
use serde::Deserialize;
use serde_json::json;
use tokio::time;

use crate::cli::{AuthAction, Commands};
use crate::config::MahcodeConfig;
use crate::daemon_mgr::{ensure_daemon_running, open_browser};
use crate::error::CliError;

/// How long to wait for an auto-spawned daemon to become healthy.
const DAEMON_STARTUP_TIMEOUT: Duration = Duration::from_secs(15);
/// How long to wait for a daemon reply after submitting a user message.
const WS_REPLY_TIMEOUT: Duration = Duration::from_secs(5);
/// Tick rate of the TUI event loop: 33 ms ≈ 30 FPS, which keeps the
/// gradient running animation fluid instead of stuttering at 4 FPS.
const TUI_TICK_RATE: Duration = Duration::from_millis(33);

#[path = "project_session.rs"]
mod project_session;
use project_session::{create_session_for_current_project, resolve_or_create_session};
#[path = "model_discovery.rs"]
mod model_discovery;
use model_discovery::{apply_session_model, refresh_model_catalog, validate_model_override};

#[derive(Deserialize)]
struct ModelApiInfo {
    id: String,
    provider: String,
    name: String,
}

/// Daemon paths shared by every handler; only host/port are overridden per
/// invocation. Stored under `~/.local/share/mahcode/` (or `MAHCODE_DATA_DIR`)
/// so sessions and transcripts survive OS reboots.
fn daemon_paths() -> (std::path::PathBuf, std::path::PathBuf, std::path::PathBuf) {
    let dir = default_data_dir();
    (
        dir.join("mahcode-daemon.pid"),
        dir.join("mahcode.db"),
        dir.join("transcripts"),
    )
}

/// Build the [`DaemonConfig`] for `serve` on `host:port`, reusing the
/// standard daemon data directories from `config`'s defaults.
fn daemon_config(host: &str, port: u16, config: &MahcodeConfig) -> DaemonConfig {
    let (pid_file, db_path, transcripts_dir) = daemon_paths();
    DaemonConfig {
        host: host.to_string(),
        port,
        pid_file,
        db_path,
        transcripts_dir,
        models: config
            .models
            .iter()
            .map(|(id, model)| {
                (
                    id.clone(),
                    mahcode_server::routes::ConfiguredModel {
                        name: model.name.clone(),
                    },
                )
            })
            .collect(),
        default_model: config.default_model.clone(),
        max_provider_retries: config.max_provider_retries(),
    }
}

// ---------------------------------------------------------------------------
// `serve` — run the Axum daemon in the foreground
// ---------------------------------------------------------------------------

/// Start the Axum daemon on `host:port` (overrides from CLI flags win over
/// `config`) and run it in the foreground until a shutdown signal
/// (SIGINT/SIGTERM) requests graceful shutdown.
///
/// Server failures are surfaced as [`CliError::Server`].
pub async fn handle_serve(
    port: Option<u16>,
    host: Option<String>,
    config: &MahcodeConfig,
) -> Result<(), CliError> {
    let port = port.unwrap_or_else(|| config.server_port());
    let host = host.unwrap_or_else(|| config.server_host());

    tracing::info!(%host, %port, "starting mahcode daemon in foreground");
    start_server(
        daemon_config(&host, port, config),
        None,
        config.wirellm_url.clone(),
        config.wirellm_key.clone(),
    )
    .await
    .map_err(|e| CliError::Server(e.to_string()))
}

// ---------------------------------------------------------------------------
// `web` — launch the embedded Web UI
// ---------------------------------------------------------------------------

/// Ensure a daemon is reachable on `host:port`, print the active Web UI URL,
/// and open it in the default browser unless `no_open` is set.
///
/// When the daemon is down it is auto-spawned detached (see
/// [`ensure_daemon_running`]); CLI `port`/`host` overrides are honored by the
/// spawned daemon.
pub async fn handle_web(
    port: Option<u16>,
    no_open: bool,
    config: &MahcodeConfig,
) -> Result<(), CliError> {
    let port = port.unwrap_or_else(|| config.server_port());
    let host = config.server_host();
    let url = format!("http://{host}:{port}/");

    let mut runtime_config = config.clone();
    runtime_config.server_port = Some(port);

    ensure_daemon_running(&runtime_config, DAEMON_STARTUP_TIMEOUT)?;
    refresh_model_catalog(&format!("http://{host}:{port}")).await;

    if !no_open {
        open_browser(&url)
            .map_err(|e| CliError::Daemon(format!("failed to open browser at {url}: {e}")))?;
    }

    println!("mahcode Web UI: {url}");
    Ok(())
}

// ---------------------------------------------------------------------------
// `tui` — terminal user interface
// ---------------------------------------------------------------------------

/// Returns `true` when a key press should quit the TUI event loop: `Ctrl+C`
/// always quits (terminal is restored via [`TerminalGuard`] RAII). Plain `q`
/// never quits — it is an ordinary typing character that gets inserted into
/// the input buffer so users can type words like "quick", "query", "quit",
/// "sequence".
fn tui_should_quit(key: KeyEvent, _app: &App) -> bool {
    key.modifiers.contains(KeyModifiers::CONTROL)
        && !key.modifiers.contains(KeyModifiers::SHIFT)
        && matches!(key.code, KeyCode::Char('c' | 'C'))
}

/// Ensure a daemon is running, then enter terminal raw mode, connect the
/// WebSocket client to the daemon, and run the [`App`] event loop until the
/// user quits (`Ctrl+C`) or the connection drops.
///
/// The terminal is restored on exit (including on error) via
/// [`TerminalGuard`] RAII.
pub async fn handle_tui(session: Option<String>, config: &MahcodeConfig) -> Result<(), CliError> {
    // Fail fast on a malformed session id before involving the daemon or the TTY.
    let session_id = match session.as_deref() {
        Some(s) => Some(
            SessionId::from_str(s)
                .map_err(|e| CliError::Config(format!("invalid session id '{s}': {e}")))?,
        ),
        None => None,
    };

    let host = config.server_host();
    let port = config.server_port();
    ensure_daemon_running(config, DAEMON_STARTUP_TIMEOUT)?;

    let base_url = format!("http://{host}:{port}");
    refresh_model_catalog(&base_url).await;
    validate_model_override(&base_url, config.model_override.as_deref()).await?;
    let ws_url = format!("ws://{host}:{port}/api/ws");

    // When no session was requested on the command line, resume the most
    // recent session for this working directory (or create one). A daemon
    // can serve several projects, so selecting its globally newest session
    // would silently run relative file operations in another project.
    let session_id = match session_id {
        Some(id) => id,
        None => resolve_or_create_session(&base_url).await?,
    };

    let ws_config = WsClientConfig {
        url: ws_url.clone(),
        session_id: Some(session_id),
        ..Default::default()
    };

    let mut client = TuiWsClient::connect(ws_config)
        .await
        .map_err(|e| CliError::Tui(format!("failed to connect to daemon at {ws_url}: {e}")))?;
    let sender = client.sender();

    let mut guard = TerminalGuard::new().map_err(|e| CliError::Tui(e.to_string()))?;
    let backend = ratatui::backend::CrosstermBackend::new(std::io::stdout());
    let mut terminal = ratatui::Terminal::new(backend).map_err(|e| CliError::Tui(e.to_string()))?;
    let mut events = EventHandler::new(TUI_TICK_RATE).map_err(|e| CliError::Tui(e.to_string()))?;
    let http_client = reqwest::Client::new();
    let mut app = App::new();
    app.active_session_id = Some(session_id);
    app.active_model = None;
    if let Ok(skills) = get_json::<Vec<SkillSuggestion>>(
        &http_client,
        &format!("{base_url}/api/sessions/{session_id}/skills"),
    )
    .await
    {
        app.set_available_skills(skills);
    }

    // Telemetry is visible by default on wide terminals (≥120 columns).
    if let Ok((cols, _rows)) = terminal_size() {
        app.side_panel = if cols >= 120 {
            SidePanelMode::Telemetry
        } else {
            SidePanelMode::None
        };
    }

    // Bottom status line: current working directory and git branch.
    if let Ok(cwd) = env::current_dir() {
        if let Some(cwd) = cwd.to_str() {
            app.cwd = cwd.to_string();
        }
    }
    if let Ok(output) = Command::new("git")
        .arg("branch")
        .arg("--show-current")
        .output()
    {
        if let Ok(branch) = String::from_utf8(output.stdout) {
            let branch = branch.trim();
            if !branch.is_empty() {
                app.git_branch = branch.to_string();
            }
        }
    }

    // Populate the sessions modal from the daemon's session store so the
    // user can switch between existing sessions.
    if let Ok(sessions) =
        get_json::<Vec<SessionRecord>>(&http_client, &format!("{base_url}/api/sessions")).await
    {
        app.available_sessions = sessions
            .into_iter()
            .rev()
            .map(|session| SessionSummary {
                id: session.id,
                title: session.title.unwrap_or_default(),
                project: String::new(),
                status: format!("{:?}", session.status).to_lowercase(),
            })
            .collect();
        if let Some(active) = app.available_sessions.iter().find(|s| s.id == session_id) {
            if !active.title.trim().is_empty() {
                app.session_title = active.title.clone();
            }
        }
    }

    if let Ok(models) =
        get_json::<Vec<ModelApiInfo>>(&http_client, &format!("{base_url}/api/models")).await
    {
        app.available_models = models
            .into_iter()
            .map(|model| ModelSummary {
                id: model.id,
                provider: model.provider,
                name: model.name,
            })
            .collect();
        let configured_default = config
            .selected_model()
            .filter(|id| app.available_models.iter().any(|model| model.id == *id));
        let saved_model = get_json::<SessionRecord>(
            &http_client,
            &format!("{base_url}/api/sessions/{session_id}"),
        )
        .await
        .ok()
        .and_then(|record| record.selected_model);
        apply_session_model(
            &mut app,
            config.model_override.as_deref().or(saved_model.as_deref()),
            configured_default,
        );
    }

    // Load the initial session's persisted message history (including thinking
    // traces and tool cards) so resuming a session shows its conversation.
    if let Ok(messages) = get_json::<Vec<MessageRecord>>(
        &http_client,
        &format!("{base_url}/api/sessions/{session_id}/messages"),
    )
    .await
    {
        populate_transcript_from_messages(&mut app, messages);
    }

    // The session the WebSocket is currently subscribed to; diverges from
    // `app.active_session_id` when the user switches sessions in a modal.
    let mut subscribed_session = app.active_session_id;
    // Session-switch history results are delivered here from spawned fetch
    // tasks so the event loop stays synchronous.
    let (switch_tx, mut switch_rx) =
        tokio::sync::mpsc::unbounded_channel::<(SessionId, Result<Vec<MessageRecord>, CliError>)>();
    let (skill_tx, mut skill_rx) = tokio::sync::mpsc::unbounded_channel::<(
        SessionId,
        Result<Vec<SkillSuggestion>, CliError>,
    )>();
    let (model_tx, mut model_rx) =
        tokio::sync::mpsc::unbounded_channel::<(SessionId, Result<SessionRecord, CliError>)>();
    let (model_update_tx, mut model_update_rx) =
        tokio::sync::mpsc::unbounded_channel::<(SessionId, String)>();
    let (model_update_result_tx, mut model_update_result_rx) =
        tokio::sync::mpsc::unbounded_channel::<Result<(), String>>();
    let mut pending_model_selections = std::collections::HashMap::<SessionId, String>::new();
    let update_client = http_client.clone();
    let update_base_url = base_url.clone();
    let model_update_task = tokio::spawn(async move {
        while let Some((session_id, model_id)) = model_update_rx.recv().await {
            let mut result = Err("model selection could not be saved".to_string());
            for attempt in 0..10 {
                match update_client
                    .patch(format!("{update_base_url}/api/sessions/{session_id}"))
                    .json(&json!({ "selected_model": model_id }))
                    .timeout(Duration::from_millis(250))
                    .send()
                    .await
                {
                    Ok(response) if response.status().is_success() => {
                        result = Ok(());
                        break;
                    }
                    Ok(response) if response.status() != reqwest::StatusCode::NOT_FOUND => {
                        result = Err(format!(
                            "model selection save failed ({})",
                            response.status()
                        ));
                        break;
                    }
                    Ok(_) | Err(_) if attempt < 9 => {
                        tokio::time::sleep(Duration::from_millis(100)).await;
                    }
                    Ok(response) => {
                        result = Err(format!(
                            "model selection save failed ({})",
                            response.status()
                        ));
                    }
                    Err(_) => {}
                }
            }
            let _ = model_update_result_tx.send(result);
        }
    });

    loop {
        terminal
            .draw(|frame| app.render(frame))
            .map_err(|e| CliError::Tui(e.to_string()))?;

        tokio::select! {
            msg = client.next() => match msg {
                Some(msg) => app.handle_server_message(msg, &sender),
                None => break, // client shut down: the daemon is gone
            },
            event = events.next() => match event {
                Ok(TuiEvent::Key(key)) => {
                    if tui_should_quit(key, &app) {
                        break; // Clean exit: `guard` is dropped on scope exit,
                               // and `TerminalGuard` restores the terminal
                               // (raw mode, alternate screen) via RAII.
                    }
                    app.handle_key_event(key, &sender);

                    if app.pending_session_create {
                        app.pending_session_create = false;
                        match create_session_for_current_project(&base_url, "Interactive Session").await {
                            Ok(session_id) => {
                                app.active_session_id = Some(session_id);
                                app.session_title = "Interactive Session".to_string();
                                app.pending_session_switch = Some(session_id);
                                if let Some(model_id) = app.pending_new_session_model.take() {
                                    app.pending_model_update = Some((session_id, model_id));
                                }
                            }
                            Err(error) => {
                                app.pending_session_create = true;
                                app.status_hint = Some(format!("Could not create project session: {error}"));
                                app.status_hint_ttl = 90;
                            }
                        }
                    }

                    if let Some((session_id, message_id, call_id, answer)) =
                        app.take_pending_question_answer()
                    {
                        sender.send(mahcode_tui::WsCommand::AnswerQuestion {
                            session_id,
                            message_id,
                            call_id,
                            answer,
                        });
                    }

                    if let Some((session_id, request_id, decision)) =
                        app.take_pending_permission_answer()
                    {
                        sender.send(mahcode_tui::WsCommand::AnswerPermission {
                            session_id,
                            request_id,
                            decision,
                        });
                    }

                    if let Some((rename_id, new_title)) = app.pending_session_rename.take() {
                        let client = http_client.clone();
                        let base_url = base_url.clone();
                        tokio::spawn(async move {
                            let _ = client
                                .patch(format!("{base_url}/api/sessions/{rename_id}"))
                                .json(&json!({ "title": new_title }))
                                .send()
                                .await;
                        });
                    }

                    if let Some((model_session, model_id)) = app.pending_model_update.take() {
                        pending_model_selections.insert(model_session, model_id.clone());
                        let _ = model_update_tx.send((model_session, model_id));
                    }

                    if app.active_session_id.is_none() {
                        subscribed_session = None;
                    }

                    // A session switch made in the Sessions modal (or a newly
                    // allocated session id): re-subscribe the WebSocket and
                    // load its persisted message history into the transcript.
                    let explicit_session_switch = app.pending_session_switch.take();
                    let switch_target = explicit_session_switch.or_else(|| {
                        (app.active_session_id != subscribed_session)
                            .then_some(app.active_session_id)
                            .flatten()
                    });
                    if let Some(new_id) = switch_target {
                        // A modal-selected session has persisted history. A
                        // freshly allocated TUI session has none yet, and its
                        // first user message is already in the transcript.
                        let load_history = explicit_session_switch.is_some();
                        app.session_history_loading = load_history;
                        app.set_available_skills(Vec::new());
                        let default_model = config
                            .selected_model()
                            .filter(|id| app.available_models.iter().any(|model| model.id == *id));
                        let pending_model = pending_model_selections
                            .get(&new_id)
                            .map(String::as_str);
apply_session_model(
                            &mut app,
                            config.model_override.as_deref().or(pending_model),
                            default_model,
                        );
                        // Mark the target immediately so the key handler does
                        // not schedule this same switch repeatedly.
                        subscribed_session = Some(new_id);
                        if !load_history {
                            sender.send(WsCommand::Subscribe {
                                session_id: Some(new_id),
                            });
                        }
                        let tx = model_tx.clone();
                        let client = http_client.clone();
                        let model_base_url = base_url.clone();
                        tokio::spawn(async move {
                            let result = get_json::<SessionRecord>(
                                &client,
                                &format!("{model_base_url}/api/sessions/{new_id}"),
                            ).await;
                            let _ = tx.send((new_id, result));
                        });
                        if load_history {
                            let tx = switch_tx.clone();
                            let client = http_client.clone();
                            let history_base_url = base_url.clone();
                            tokio::spawn(async move {
                                let result = get_json::<Vec<MessageRecord>>(
                                    &client,
                                    &format!("{history_base_url}/api/sessions/{new_id}/messages"),
                                )
                                .await;
                                let _ = tx.send((new_id, result));
                            });
                        }
                        let tx = skill_tx.clone();
                        let client = http_client.clone();
                        let skills_base_url = base_url.clone();
                        tokio::spawn(async move {
                            let result = get_json::<Vec<SkillSuggestion>>(
                                &client,
                                &format!("{skills_base_url}/api/sessions/{new_id}/skills"),
                            )
                            .await;
                            let _ = tx.send((new_id, result));
                        });
                    }
                }
                Ok(TuiEvent::Mouse(mouse)) => {
                    app.handle_mouse_event(mouse);
                }
                Ok(TuiEvent::Tick) => {
                    app.tick();
                    if app.is_running {
                        app.animation_tick = app.animation_tick.wrapping_add(1);
                    }
                }
                Ok(TuiEvent::Paste(text)) => app.handle_paste(&text),
                Ok(_) => {}
                Err(e) => return Err(CliError::Tui(e.to_string())),
            },
            Some((new_id, result)) = switch_rx.recv() => {
                // Only apply the history load if this session is still active
                // (the user may have switched again while the fetch flew).
                if app.active_session_id == Some(new_id) {
                    app.session_history_loading = false;
                    match result {
                        Ok(messages) => {
                            populate_transcript_from_messages(&mut app, messages);
                            app.restore_queued_transcript(new_id);
                        }
                        Err(e) => {
                            app.transcript.push(TranscriptItem::System(format!(
                                "failed to load history for {new_id}: {e}"
                            )));
                        }
                    }
                    sender.send(WsCommand::Subscribe { session_id: Some(new_id) });
                }
            },
            Some((new_id, result)) = skill_rx.recv() => {
                if app.active_session_id == Some(new_id) {
                    app.set_available_skills(result.unwrap_or_default());
                }
            },
            Some((new_id, result)) = model_rx.recv() => {
                if app.active_session_id == Some(new_id) {
                    if let Ok(session) = result {
                        app.is_running = session.status == mahcode_core::SessionStatus::Running;
                        let default_model = config
                            .selected_model()
                            .filter(|id| app.available_models.iter().any(|model| model.id == *id));
                        let saved_model = pending_model_selections
                            .get(&new_id)
                            .map(String::as_str)
                            .or(session.selected_model.as_deref());
                        apply_session_model(
                            &mut app,
                            config.model_override.as_deref().or(saved_model),
                            default_model,
                        );
                    }
                }
            },
            Some(result) = model_update_result_rx.recv() => {
                if let Err(message) = result {
                    app.status_hint = Some(message);
                    app.status_hint_ttl = 90;
                }
            },
        }
    }

    drop(model_update_tx);
    let mut model_update_task = model_update_task;
    if tokio::time::timeout(Duration::from_secs(4), &mut model_update_task)
        .await
        .is_err()
    {
        model_update_task.abort();
        let _ = model_update_task.await;
    }

    let _ = guard.restore();
    Ok(())
}

/// Rebuilds `app.transcript` and `app.session_token_usage` from persisted
/// [`MessageRecord`]s, including completed thinking traces and tool cards.
pub(crate) fn populate_transcript_from_messages(app: &mut App, messages: Vec<MessageRecord>) {
    app.transcript.clear();
    app.session_token_usage = TokenUsage::default();
    for message in messages {
        if message.role == Role::System && message.content.starts_with("<conversation-checkpoint>")
        {
            // A compaction checkpoint replaces earlier context token usage with
            // the compacted checkpoint size; subsequent turns add on top of it.
            app.session_token_usage = message.token_usage.unwrap_or_default();
            continue;
        }
        if let Some(usage) = message.token_usage {
            app.session_token_usage.input_tokens = app
                .session_token_usage
                .input_tokens
                .saturating_add(usage.input_tokens);
            app.session_token_usage.output_tokens = app
                .session_token_usage
                .output_tokens
                .saturating_add(usage.output_tokens);
            app.session_token_usage.reasoning_tokens = app
                .session_token_usage
                .reasoning_tokens
                .saturating_add(usage.reasoning_tokens);
            app.session_token_usage.cache_read_tokens = app
                .session_token_usage
                .cache_read_tokens
                .saturating_add(usage.cache_read_tokens);
            app.session_token_usage.cache_write_tokens = app
                .session_token_usage
                .cache_write_tokens
                .saturating_add(usage.cache_write_tokens);
        }
        match message.role {
            Role::User => {
                app.transcript.push(TranscriptItem::User(message.content));
            }
            Role::Assistant => {
                let thinking = message
                    .thinking
                    .filter(|t| !t.trim().is_empty())
                    .map(|t| ThinkingState::new(t).finish());
                let tools: Vec<ToolCardState> = message
                    .tool_calls
                    .into_iter()
                    .map(|tc| ToolCardState {
                        tool_name: tc.tool_name,
                        arguments: tc.arguments,
                        output: tc.result,
                        is_error: tc.is_error,
                        completed: true,
                        is_expanded: false,
                    })
                    .collect();
                if !message.content.trim().is_empty() || thinking.is_some() || !tools.is_empty() {
                    app.transcript.push(TranscriptItem::Assistant {
                        content: message.content,
                        thinking,
                        tools,
                        duration: None,
                    });
                }
            }
            Role::System | Role::Tool => {}
        }
    }
    app.transcript.scroll_to_bottom();
}

/// `GET` a JSON resource from the daemon, surfacing transport and HTTP
/// errors as [`CliError::Daemon`].
async fn get_json<T>(client: &reqwest::Client, url: &str) -> Result<T, CliError>
where
    T: serde::de::DeserializeOwned,
{
    let response = client
        .get(url)
        .send()
        .await
        .map_err(|e| CliError::Daemon(format!("failed to reach daemon at {url}: {e}")))?;
    let response = response
        .error_for_status()
        .map_err(|e| CliError::Daemon(format!("daemon rejected request to {url}: {e}")))?;
    response
        .json()
        .await
        .map_err(|e| CliError::Daemon(format!("failed to decode daemon response from {url}: {e}")))
}

/// `POST` a JSON payload to the daemon, surfacing transport and HTTP
/// errors as [`CliError::Daemon`].
async fn post_json<T>(
    client: &reqwest::Client,
    url: &str,
    payload: &serde_json::Value,
) -> Result<T, CliError>
where
    T: serde::de::DeserializeOwned,
{
    let response = client
        .post(url)
        .json(payload)
        .send()
        .await
        .map_err(|e| CliError::Daemon(format!("failed to reach daemon at {url}: {e}")))?;
    let response = response
        .error_for_status()
        .map_err(|e| CliError::Daemon(format!("daemon rejected request to {url}: {e}")))?;
    response
        .json()
        .await
        .map_err(|e| CliError::Daemon(format!("failed to decode daemon response from {url}: {e}")))
}

// ---------------------------------------------------------------------------
// `run` — run an agent turn
// ---------------------------------------------------------------------------

/// Run one agent turn.
///
/// With no `prompt`, delegates to [`handle_tui`]. With a prompt, ensures a
/// daemon is running, connects the WebSocket client, and submits the message
/// to `session_id` (from `--continue-session`, or a fresh session) via
/// [`WsCommand::SendMessage`]. A best-effort short wait surfaces an immediate
/// daemon error reply (for example "no such session") without blocking on a
/// daemon that never acknowledges.
pub async fn handle_run(
    prompt: Option<String>,
    continue_session: Option<String>,
    config: &MahcodeConfig,
) -> Result<(), CliError> {
    let Some(prompt) = prompt else {
        return handle_tui(continue_session, config).await;
    };

    // Fail fast on a malformed session id before involving the daemon.
    let continued_session = continue_session
        .as_deref()
        .map(|s| {
            SessionId::from_str(s)
                .map_err(|e| CliError::Config(format!("invalid session id '{s}': {e}")))
        })
        .transpose()?;

    ensure_daemon_running(config, DAEMON_STARTUP_TIMEOUT)?;

    let host = config.server_host();
    let port = config.server_port();
    let base_url = format!("http://{host}:{port}");
refresh_model_catalog(&base_url).await;
    validate_model_override(&base_url, config.model_override.as_deref()).await?;
    let ws_url = format!("ws://{host}:{port}/api/ws");
    let session_id = match continued_session {
        Some(session_id) => session_id,
        None => create_session_for_current_project(&base_url, &prompt).await?,
    };

    let mut client = TuiWsClient::connect(WsClientConfig {
        url: ws_url.clone(),
        session_id: Some(session_id),
        ..Default::default()
    })
    .await
    .map_err(|e| CliError::Tui(format!("failed to connect to daemon at {ws_url}: {e}")))?;
    client
        .sender()
        .send(run_message_command(session_id, prompt, config));

    if let Ok(Some(WsServerMessage::Error { message })) =
        time::timeout(WS_REPLY_TIMEOUT, client.next()).await
    {
        return Err(CliError::Daemon(format!(
            "daemon rejected message: {message}"
        )));
    }

    println!(
        "mahcode: message submitted to session {session_id} \
         (attach with `mahcode tui --session {session_id}`)"
    );
    Ok(())
}

fn run_message_command(
    session_id: SessionId,
    content: String,
    config: &MahcodeConfig,
) -> WsCommand {
    WsCommand::SendMessage {
        session_id,
        content,
        message_id: None,
        model: config.selected_model().map(str::to_string),
    }
}

// ---------------------------------------------------------------------------
// `config` — inspect resolved configuration
// ---------------------------------------------------------------------------

/// Output the resolved configuration in TOML format, or the value of a single
/// key when `key` is given.
pub fn handle_config(key: Option<String>, config: &MahcodeConfig) -> Result<(), CliError> {
    match key.as_deref() {
        None => {
            for (key, value) in config_entries(config) {
                println!("{key} = {value}");
            }
        }
        Some(key) => {
            if !CONFIG_KEYS.contains(&key) {
                return Err(CliError::Config(format!(
                    "unknown configuration key: {key}"
                )));
            }
            println!("{key} = {}", config_value(key, config));
        }
    }
    Ok(())
}

/// Recognized configuration keys, in file order.
const CONFIG_KEYS: &[&str] = &[
    "default_model",
    "models",
    "default_agent",
    "server_port",
    "server_host",
    "wirellm_url",
    "max_provider_retries",
];

/// TOML literal for a configuration field: quoted strings, bare integers,
/// empty string when unset.
fn config_value(key: &str, config: &MahcodeConfig) -> String {
    match key {
        "default_model" => opt_string(config.default_model.as_deref()),
        "models" => format!("{:?}", config.models.keys().collect::<Vec<_>>()),
        "default_agent" => opt_string(config.default_agent.as_deref()),
        "server_port" => config.server_port().to_string(),
        "server_host" => format!("{:?}", config.server_host()),
        "wirellm_url" => opt_string(config.wirellm_url.as_deref()),
        "max_provider_retries" => config.max_provider_retries().to_string(),
        _ => String::new(),
    }
}

/// `Some("v")` → `"v"` (quoted, TOML-valid); `None` → `""`.
fn opt_string(value: Option<&str>) -> String {
    match value {
        Some(v) => format!("{v:?}"),
        None => "".to_string(),
    }
}

/// All configuration fields as `(key, toml_literal)` pairs, in file order.
fn config_entries(config: &MahcodeConfig) -> Vec<(String, String)> {
    CONFIG_KEYS
        .iter()
        .map(|key| (key.to_string(), config_value(key, config)))
        .collect()
}

// ---------------------------------------------------------------------------
// Dispatch
// ---------------------------------------------------------------------------

/// Route a resolved [`Commands`] subcommand to its handler.
pub async fn dispatch(command: Commands, config: &MahcodeConfig) -> Result<(), CliError> {
    match command {
        Commands::Run {
            prompt,
            continue_session,
        } => handle_run(prompt, continue_session, config).await,
        Commands::Serve { port, host } => handle_serve(port, host, config).await,
        Commands::Web { port, no_open } => handle_web(port, no_open, config).await,
        Commands::Tui { session } => handle_tui(session, config).await,
        Commands::Config { key } => handle_config(key, config),
        Commands::Auth { action } => handle_auth(action).await,
        Commands::Mcp { action } => handle_mcp(action),
    }
}

/// Persist a user-level project trust decision for project MCP configurations.
pub fn handle_mcp(action: crate::cli::McpAction) -> Result<(), CliError> {
    let project = std::env::current_dir()
        .map_err(|error| CliError::Config(format!("cannot read current project path: {error}")))?;
    let trusted = matches!(action, crate::cli::McpAction::Trust);
    mahcode_server::mcp_client::set_project_trusted(&project, trusted).map_err(CliError::Config)?;
    if trusted {
        println!(
            "Trusted project MCP configuration for {}",
            project.display()
        );
    } else {
        println!(
            "Untrusted project MCP configuration for {}",
            project.display()
        );
    }
    Ok(())
}

/// Complete the local ChatGPT OAuth lifecycle without changing model config.
pub async fn handle_auth(action: AuthAction) -> Result<(), CliError> {
    let config_dir = mahcode_provider::chatgpt_auth::default_config_dir();
    match action {
        AuthAction::Login => {
            let login = mahcode_provider::chatgpt_auth::begin_login(config_dir)
                .await
                .map_err(|error| CliError::Config(error.to_string()))?;
            println!(
                "Opening ChatGPT sign-in in your browser. Subscription inference requires the direct-use permission; Business workspace eligibility depends on OpenAI's authorization."
            );
            if open_browser(&login.authorization_url).is_err() {
                return Err(CliError::Daemon("Could not open the sign-in browser. The authorization URL was withheld because it may contain credential hints; rerun `mahcode auth login` after fixing the system browser.".into()));
            }
            login
                .finish()
                .await
                .map_err(|error| CliError::Config(error.to_string()))?;
            println!(
                "ChatGPT sign-in completed. Add a [models.\"chatgpt/<slug>\"] entry to config to use a model."
            );
            Ok(())
        }
        AuthAction::Status => match mahcode_provider::chatgpt_auth::credential_status(&config_dir)
            .map_err(|error| CliError::Config(error.to_string()))?
        {
            Some((account, true)) => {
                println!(
                    "Connected to ChatGPT as {account}; direct subscription inference is authorized."
                );
                Ok(())
            }
            Some((account, false)) => Err(CliError::Config(format!(
                "{account} is connected but direct subscription inference is not authorized; run `mahcode auth login` again and grant the permission"
            ))),
            None => {
                println!("No ChatGPT account connected. Run `mahcode auth login`.");
                Ok(())
            }
        },
        AuthAction::Models => {
            let models = mahcode_provider::chatgpt_auth::list_models(&config_dir)
                .await
                .map_err(|error| CliError::Config(error.to_string()))?;
            if models.is_empty() {
                println!("No displayable models were returned for this account.");
            } else {
                println!(
                    "Account model catalog only; add a model explicitly to config before use:"
                );
                for model in models {
                    println!("  {}  {}", model.slug, model.display_name);
                }
            }
            Ok(())
        }
        AuthAction::Logout => {
            let removed = mahcode_provider::chatgpt_auth::logout(&config_dir)
                .map_err(|error| CliError::Config(error.to_string()))?;
            println!(
                "{}",
                if removed {
                    "ChatGPT credentials removed."
                } else {
                    "No ChatGPT credentials were saved."
                }
            );
            Ok(())
        }
    }
}

#[cfg(test)]
#[path = "handlers_tests.rs"]
mod handlers_tests;
