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
use mahcode_core::{SessionId, SystemEvent};
use mahcode_server::{DaemonConfig, MessageRecord, SessionRecord, default_data_dir, start_server};
use mahcode_tui::{
    App, EventHandler, SidePanelMode, SkillSuggestion, TerminalGuard, TranscriptItem, TuiEvent,
    TuiWsClient, WsClientConfig, WsCommand, WsServerMessage, modals::ModelSummary,
};
use serde::Deserialize;
use serde_json::json;
use tokio::time;

use crate::cli::{AuthAction, Commands};
use crate::config::MahcodeConfig;
use crate::daemon_mgr::{ensure_daemon_running, open_browser};
use crate::error::CliError;

#[path = "transcript_hydration.rs"]
mod transcript_hydration;
use transcript_hydration::populate_transcript_from_messages as rebuild_transcript;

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
#[path = "session_catalog.rs"]
mod session_catalog;
#[path = "session_child_restore.rs"]
mod session_child_restore;
#[path = "session_switch.rs"]
mod session_switch;
use session_child_restore::{apply_history_snapshot, restore_child_summaries};
#[path = "skill_refresh.rs"]
mod skill_refresh;
#[path = "subagent_history.rs"]
mod subagent_history;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ModelApiInfo {
    id: String,
    provider: String,
    name: String,
    #[serde(default)]
    context_window_tokens: Option<u64>,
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

    // Populate the project-aware top-level session catalog for the sidebar and modal.
    if let Ok(sessions) = session_catalog::load(&http_client, &base_url).await {
        app.available_sessions = sessions;
        if let Some(active) = app
            .available_sessions
            .iter()
            .find(|session| session.id == session_id)
        {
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
                context_window_tokens: model.context_window_tokens,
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
    // Child records are persisted before their runner starts. Discover them
    // independently from the parent transcript so a live child stays visible
    // even while the parent's tool-call result has not been committed yet.
    if let Ok(sessions) =
        get_json::<Vec<SessionRecord>>(&http_client, &format!("{base_url}/api/sessions")).await
    {
        restore_child_summaries(&mut app, session_id, sessions);
    }

    // The session the WebSocket is currently subscribed to; diverges from
    // `app.active_session_id` when the user switches sessions in a modal.
    let mut subscribed_session = app.active_session_id;
    // Session-switch history results are delivered here from spawned fetch
    // tasks so the event loop stays synchronous.
    let (switch_tx, mut switch_rx) =
        tokio::sync::mpsc::unbounded_channel::<session_switch::HistoryLoadResult>();
    let mut child_history =
        subagent_history::ChildHistoryWorker::new(http_client.clone(), base_url.clone());
    let mut skill_refresh =
        skill_refresh::SkillRefreshWorker::start(http_client.clone(), base_url.clone());
    let (model_tx, mut model_rx) =
        tokio::sync::mpsc::unbounded_channel::<(SessionId, Result<SessionRecord, CliError>)>();
    let (model_update_tx, mut model_update_rx) =
        tokio::sync::mpsc::unbounded_channel::<(SessionId, String)>();
    let (model_update_result_tx, mut model_update_result_rx) =
        tokio::sync::mpsc::unbounded_channel::<Result<(), String>>();
    let (catalog_tx, mut catalog_rx) =
        tokio::sync::mpsc::unbounded_channel::<session_catalog::RefreshResult>();
    let mut catalog_status_refresh = time::interval(Duration::from_secs(5));
    // Catalog snapshots use this monotonic revision so a status cycle that
    // returns to its original value still invalidates an in-flight response.
    let mut status_event_revision = 0_u64;
    let (delete_tx, mut delete_rx) =
        tokio::sync::mpsc::unbounded_channel::<(SessionId, Result<(), String>)>();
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

    let process_session_switch =
        |app: &mut App,
         subscribed_session: &mut Option<SessionId>,
         pending_models: &std::collections::HashMap<SessionId, String>,
         skills: &mut skill_refresh::SkillRefreshWorker| {
            session_switch::process(
                app,
                session_switch::SessionSwitchContext {
                    subscribed_session,
                    sender: &sender,
                    client: &http_client,
                    base_url: &base_url,
                    config,
                    pending_models,
                    model_tx: &model_tx,
                    switch_tx: &switch_tx,
                    skills,
                },
            );
        };

    loop {
        terminal
            .draw(|frame| app.render(frame))
            .map_err(|e| CliError::Tui(e.to_string()))?;

        tokio::select! {
            msg = client.next() => match msg {
                Some(msg) => {
                    let completed_child = match &msg {
                        WsServerMessage::Event(SystemEvent::SubagentCompleted {
                            parent_session_id,
                            child_session_id,
                            ..
                        }) => Some((*parent_session_id, *child_session_id)),
                        _ => None,
                    };
                    // Subscribe is the server's completion-report delivery
                    // barrier. Refresh history after its acknowledgement so
                    // reports committed between the first GET and subscribe
                    // are reconciled into the transcript and drawer.
                    if let Some(session_id) =
                        session_switch::history_refresh_after_subscribe(&msg, app.active_session_id)
                    {
                        let revision = app.session_view_revision();
                        let history_sender = switch_tx.clone();
                        let history_client = http_client.clone();
                        let history_url = base_url.clone();
                        tokio::spawn(async move {
                            let result = session_switch::load_session_history(
                                &history_client,
                                &history_url,
                                session_id,
                            )
                            .await;
                            let _ = history_sender.send((
                                session_id,
                                revision,
                                session_switch::HistoryLoadKind::PostSubscribeReconciliation,
                                result,
                            ));
                        });
                    }
                    if session_catalog::observe_message(&mut status_event_revision, &msg) {
                        session_catalog::request_refresh(&catalog_tx, http_client.clone(), base_url.clone(), &app, status_event_revision);
                    }
                    if let Some(session_id) =
                        skill_refresh::completed_active_session(&msg, app.active_session_id)
                    {
                        skill_refresh.request(session_id);
                    }
                    app.handle_server_message(msg, &sender);
                    if let Some((parent_id, child_id)) = completed_child
                        && app.active_session_id == Some(parent_id)
                        && subagent_history::selected_child(&app) == Some(child_id)
                    {
                        child_history.request_visible(&app, true);
                    }
                }
                None => break, // client shut down: the daemon is gone
            },
            _ = catalog_status_refresh.tick() => session_catalog::request_running_refresh(&app, &catalog_tx, http_client.clone(), base_url.clone(), status_event_revision),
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

                    if let Some(delete_id) = app.pending_session_delete.take() {
                        let tx = delete_tx.clone();
                        let client = http_client.clone();
                        let url = base_url.clone();
                        tokio::spawn(async move {
                            let result = match client.delete(format!("{url}/api/sessions/{delete_id}")).send().await {
                                Ok(response) if response.status().is_success() => Ok(()),
                                Ok(response) => Err(format!("server returned {}", response.status())),
                                Err(error) => Err(error.to_string()),
                            };
                            let _ = tx.send((delete_id, result));
                        });
                    }
                    process_session_switch(
                        &mut app,
                        &mut subscribed_session,
                        &pending_model_selections,
                        &mut skill_refresh,
                    );
                    child_history.request_visible(&app, false);
                }
                Ok(TuiEvent::Mouse(mouse)) => {
                    app.handle_mouse_event(mouse);
                    process_session_switch(
                        &mut app,
                        &mut subscribed_session,
                        &pending_model_selections,
                        &mut skill_refresh,
                    );
                    child_history.request_visible(&app, false);
                }
                Ok(TuiEvent::Resize(columns, _)) => app.handle_terminal_resize(columns),
                Ok(TuiEvent::Tick) => {
                    app.tick();
                    if app.is_running
                        || app.available_sessions.iter().any(|session| session.status == "running")
                    {
                        app.animation_tick = app.animation_tick.wrapping_add(1);
                    }
                }
                Ok(TuiEvent::Paste(text)) => app.handle_paste(&text),
                Err(e) => return Err(CliError::Tui(e.to_string())),
            },
            Some((new_id, revision, load_kind, result)) = switch_rx.recv() => {
                // Only apply the history load if this session is still active
                // (the user may have switched again while the fetch flew).
                if app.is_current_session_view(new_id, revision) {
                    app.session_history_loading = false;
                    match result {
                        Ok(snapshot) => {
                            apply_history_snapshot(&mut app, new_id, revision, load_kind, snapshot);
                        }
                        Err(e) => {
                            app.transcript.push(TranscriptItem::System(format!(
                                "failed to load history for {new_id}: {e}"
                            )));
                        }
                    }
                    if load_kind.sends_subscribe_after_load() {
                        sender.send(WsCommand::Subscribe { session_id: Some(new_id) });
                    }
                    child_history.request_visible(&app, false);
                }
            },
            Some((new_id, skills)) = skill_refresh.results.recv() => {
                if app.active_session_id == Some(new_id) {
                    app.set_available_skills(skills);
                }
            },
            Some(result) = child_history.receiver.recv() => child_history.apply_result(&mut app, result),
            Some(catalog) = catalog_rx.recv() => session_catalog::apply_result(
                &mut app,
                catalog,
                status_event_revision,
            ),
            Some((deleted_id, result)) = delete_rx.recv() => {
                app.complete_session_delete(deleted_id, result);
                process_session_switch(
                    &mut app,
                    &mut subscribed_session,
                    &pending_model_selections,
                    &mut skill_refresh,
                );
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
    rebuild_transcript(app, messages);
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
