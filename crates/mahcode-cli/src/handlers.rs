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
use std::path::PathBuf;
use std::str::FromStr;
use std::time::Duration;

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use crossterm::terminal::size as terminal_size;
use mahcode_core::SessionId;
use mahcode_server::{DaemonConfig, MessageRecord, SessionRecord, default_data_dir, start_server};
use mahcode_tui::{
    App, EventHandler, SidePanelMode, SkillSuggestion, TerminalGuard, TranscriptItem, TuiEvent,
    TuiWsClient, WsClientConfig, WsCommand, modals::ModelSummary,
};
use serde::Deserialize;
use serde_json::json;
use tokio::time;
use crate::config::MahcodeConfig;
use crate::daemon_mgr::{ensure_daemon_running, open_browser};
use crate::error::CliError;

#[path = "transcript_hydration.rs"]
mod transcript_hydration;

/// How long to wait for an auto-spawned daemon to become healthy.
const DAEMON_STARTUP_TIMEOUT: Duration = Duration::from_secs(15);
/// How long to wait for a daemon reply after submitting a user message.
const WS_REPLY_TIMEOUT: Duration = Duration::from_secs(5);
/// Tick rate of the TUI event loop: 33 ms ≈ 30 FPS, which keeps the
/// gradient running animation fluid instead of stuttering at 4 FPS.
const TUI_TICK_RATE: Duration = Duration::from_millis(33);
/// Minimum interval between screen redraws while streaming server deltas.
/// Prevents flooding stdout and starving the Tokio event loop.
pub(crate) const MIN_STREAM_FRAME_INTERVAL: Duration = Duration::from_millis(30);

/// Decides whether the TUI should redraw this tick. Redraws immediately
/// when `force_draw` is true (e.g. on user typing or clicks), or when
/// `dirty` is set and at least `min_interval` has elapsed since the last draw.
pub(crate) fn should_render_frame(
    dirty: bool,
    force_draw: bool,
    elapsed_since_last_draw: Duration,
    min_interval: Duration,
) -> bool {
    dirty && (force_draw || elapsed_since_last_draw >= min_interval)
}

#[path = "project_session.rs"]
mod project_session;
use project_session::{
    create_session_for_current_project, create_session_for_project_dir_with_client,
    parse_remote_endpoints, resolve_or_create_session,
};
#[path = "handoff.rs"]
mod handoff;
#[path = "model_discovery.rs"]
mod model_discovery;
#[path = "quota.rs"]
mod quota;
use model_discovery::{
    apply_session_model, apply_startup_model_catalog, dispatch_provider_refresh,
    refresh_model_catalog, spawn_startup_model_refresh, validate_model_override,
};
#[path = "session_catalog.rs"]
mod session_catalog;
#[path = "session_child_restore.rs"]
mod session_child_restore;
#[path = "session_switch.rs"]
mod session_switch;
use session_child_restore::{apply_current_history_snapshot, apply_startup_history_result};
#[path = "skill_refresh.rs"]
mod skill_refresh;
#[path = "subagent_history.rs"]
mod subagent_history;
#[path = "session_server_message.rs"]
mod session_server_message;
use session_server_message::{ServerMessageContext, process_server_message};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct ModelApiInfo {
    pub(super) id: String,
    pub(super) provider: String,
    pub(super) name: String,
    #[serde(default)]
    pub(super) context_window_tokens: Option<u64>,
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
                        context_window_tokens: model.context_window_tokens,
                        vision: model.vision,
                    },
                )
            })
            .collect(),
        // `--model` passed to the daemon counts as the user's choice.
        default_model: config.selected_model().map(str::to_string),
        default_model_is_builtin: config.model_override.is_none() && config.default_model.is_none(),
        max_provider_retries: config.max_provider_retries(),
        api_token: mahcode_core::secrets::get("MAHCODE_API_TOKEN"),
        allowed_origins: mahcode_server::cors::AllowedOrigins::from_env(),
        browser: config.browser.clone().unwrap_or_default(),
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
        (config.wirellm_key.clone()).or_else(|| mahcode_core::secrets::get("WIRELLM_API_KEY")),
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
    let bg_url = format!("http://{host}:{port}");
    tokio::spawn(async move {
        refresh_model_catalog(&bg_url).await;
    });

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
pub async fn handle_tui(
    session: Option<String>,
    address: Option<String>,
    token: Option<String>,
    project_dir: Option<PathBuf>,
    config: &MahcodeConfig,
) -> Result<(), CliError> {
    // Fail fast on a malformed session id before involving the daemon or the TTY.
    let session_id = match session.as_deref() {
        Some(s) => Some(
            SessionId::from_str(s)
                .map_err(|e| CliError::Config(format!("invalid session id '{s}': {e}")))?,
        ),
        None => None,
    };

    let token = token.map_or_else(tui_env_token, |t| Ok(Some(t)))?;

    let is_remote = address.is_some();
    let (base_url, ws_url) = if let Some(addr) = address {
        parse_remote_endpoints(&addr)
    } else {
        let host = config.server_host();
        let port = config.server_port();
        ensure_daemon_running(config, DAEMON_STARTUP_TIMEOUT)?;
        (
            format!("http://{host}:{port}"),
            format!("ws://{host}:{port}/api/ws"),
        )
    };

    let mut http_headers = reqwest::header::HeaderMap::new();
    if let Some(t) = &token {
        if let Ok(val) = format!("Bearer {t}").parse() {
            http_headers.insert(reqwest::header::AUTHORIZATION, val);
        }
    }
    let http_client = reqwest::Client::builder()
        .default_headers(http_headers)
        .build()
        .map_err(|e| CliError::Daemon(format!("failed to build HTTP client: {e}")))?;

    let mut startup_models_rx = spawn_startup_model_refresh(&http_client, &base_url);
    validate_model_override(&base_url, config.model_override.as_deref()).await?;

    // When no session was requested on the command line, resume the most
    // recent session for this working directory (or create one).
    let target_dir = project_dir.or_else(|| {
        if is_remote {
            Some(PathBuf::from("/workspace"))
        } else {
            None
        }
    });

    let session_id = match session_id {
        Some(id) => id,
        None => resolve_or_create_session(&base_url, &http_client, target_dir.as_deref()).await?,
    };

    let ws_config = WsClientConfig {
        url: ws_url.clone(),
        session_id: Some(session_id),
        auth_token: token,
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
    let mut app = App::new();
    if config.no_navigation {
        app.sidebar_visible = false;
    }
    let mut herdr = crate::herdr::HerdrReporter::from_env(is_remote.then_some(base_url.as_str()));
    app.active_session_id = Some(session_id);
    app.sidebar_selected_session = Some(session_id);
    app.active_model = None;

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
    session_switch::refresh_git_branch(&mut app);

    // Channel for MCP status updates. Fetching external MCP servers can take
    // ~1-2s, so we offload it to the background rather than blocking startup.
    let (mcp_tx, mut mcp_rx) =
        tokio::sync::mpsc::unbounded_channel::<(SessionId, Vec<mahcode_tui::McpStatusRow>)>();
    session_switch::refresh_mcp(
        session_id,
        http_client.clone(),
        base_url.clone(),
        mcp_tx.clone(),
    );

    let skills_url = format!("{base_url}/api/sessions/{session_id}/skills");
    let models_url = format!("{base_url}/api/models");
    let session_url = format!("{base_url}/api/sessions/{session_id}");
    let sessions_url = format!("{base_url}/api/sessions");
    let messages_url = format!("{base_url}/api/sessions/{session_id}/messages");

    // Fetch lightweight startup metadata concurrently (~3ms).
    let (skills_res, sessions_res, models_res, session_rec_res, children_res, messages_res) = tokio::join!(
        get_json::<Vec<SkillSuggestion>>(&http_client, &skills_url),
        session_catalog::load(&http_client, &base_url),
        get_json::<Vec<ModelApiInfo>>(&http_client, &models_url),
        get_json::<SessionRecord>(&http_client, &session_url),
        get_json::<Vec<SessionRecord>>(&http_client, &sessions_url),
        get_json::<Vec<MessageRecord>>(&http_client, &messages_url),
    );

    if let Ok(skills) = skills_res {
        app.set_available_skills(skills);
    }

    // Populate the project-aware top-level session catalog for the sidebar and modal.
    if let Ok(sessions) = sessions_res {
        app.available_sessions = sessions;
        app.reveal_sidebar_selection();
        if let Some((project, title)) = app
            .available_sessions
            .iter()
            .find(|session| session.id == session_id)
            .map(|session| (session.project.clone(), session.title.clone()))
        {
            if !project.trim().is_empty() {
                project_session::remember_viewed(&project, session_id);
                session_switch::sync_workspace(&mut app, &project);
            }
            if !title.trim().is_empty() {
                app.session_title = title;
            }
        }
    }

    let mut active_session_saved_model = session_rec_res.ok().and_then(|record| record.selected_model);
    let mut active_session_model_overridden = false;
    if let Ok(models) = models_res {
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
        apply_session_model(
            &mut app,
            config
                .model_override
                .as_deref()
                .or(active_session_saved_model.as_deref()),
            configured_default,
        );
    }

    // The child catalog is applied before parent reports so an earlier run's
    // delivered failure cannot overwrite a resumed child's Running status.
    apply_startup_history_result(&mut app, session_id, children_res.ok(), messages_res);

    // Initial draw: with metadata loaded, the very first rendered frame already
    // contains sessions, title, model, and transcript without delay.
    terminal
        .draw(|f| app.render(f))
        .map_err(|e| CliError::Tui(e.to_string()))?;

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
    let (provider_refresh_tx, mut provider_refresh_rx) =
        tokio::sync::mpsc::unbounded_channel::<Result<Vec<ModelSummary>, String>>();
    let (handoff_tx, mut handoff_rx) =
        tokio::sync::mpsc::unbounded_channel::<handoff::HandoffStreamUpdate>();
    let (quota_tx, mut quota_rx) =
        tokio::sync::mpsc::unbounded_channel::<quota::QuotaUpdate>();
    let mut quota_poller = quota::QuotaPoller::new(quota_tx, http_client.clone(), base_url.clone());
    quota_poller.sync(&mut app, true);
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
                    mcp_tx: &mcp_tx,
                },
            );
        };

    let mut dirty = true;
    let mut force_draw = true;
    let mut last_draw = std::time::Instant::now();

    loop {
        if should_render_frame(dirty, force_draw, last_draw.elapsed(), MIN_STREAM_FRAME_INTERVAL) {
            terminal
                .draw(|frame| app.render(frame))
                .map_err(|e| CliError::Tui(e.to_string()))?;
            dirty = false;
            force_draw = false;
            last_draw = std::time::Instant::now();
        }

        tokio::select! {
            biased;

            event = events.next() => match event {
                Ok(TuiEvent::Key(key)) => {
                    if tui_should_quit(key, &app) {
                        break; // Clean exit: `guard` is dropped on scope exit,
                               // and `TerminalGuard` restores the terminal
                               // (raw mode, alternate screen) via RAII.
                    }
                    app.handle_key_event(key, &sender);
                    if app.should_quit {
                        break;
                    }

                    if app.pending_session_create {
                        app.pending_session_create = false;
                        let target_dir = app
                            .sidebar_selected_session
                            .or(app.active_session_id)
                            .and_then(|id| {
                                app.available_sessions
                                    .iter()
                                    .find(|session| session.id == id)
                            })
                            .map(|session| session.project.trim())
                            .filter(|project| !project.is_empty())
                            .map(std::path::PathBuf::from)
                            .or_else(|| {
                                let trimmed = app.cwd.trim();
                                if !trimmed.is_empty() {
                                    Some(std::path::PathBuf::from(trimmed))
                                } else {
                                    None
                                }
                            });
                        match create_session_for_project_dir_with_client(
                            &http_client,
                            &base_url,
                            "Interactive Session",
                            target_dir.as_deref(),
                        )
                        .await
                        {
                            Ok(session_id) => {
                                if let Some(dir) = target_dir {
                                    app.cwd = dir.to_string_lossy().to_string();
                                    app.git_branch.clear();
                                }
                                app.active_session_id = Some(session_id);
                                app.sidebar_selected_session = Some(session_id);
                                app.session_title = "Interactive Session".to_string();
                                app.pending_session_switch = Some(session_id);
                                if let Some(model_id) = app.pending_new_session_model.take() {
                                    app.pending_model_update = Some((session_id, model_id));
                                }
                            }
                            Err(error) => {
                                app.pending_session_create = true;
                                app.status_hint =
                                    Some(format!("Could not create project session: {error}"));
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
                        if app.active_session_id == Some(model_session) {
                            active_session_saved_model = Some(model_id.clone());
                            active_session_model_overridden = true;
                        }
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
                    dispatch_provider_refresh(
                        &mut app,
                        &http_client,
                        &base_url,
                        &provider_refresh_tx,
                    );
                    handoff::dispatch_pending_handoff(
                        &mut app,
                        &http_client,
                        &base_url,
                        &handoff_tx,
                    );
                    process_session_switch(
                        &mut app,
                        &mut subscribed_session,
                        &pending_model_selections,
                        &mut skill_refresh,
                    );
                    child_history.request_visible(&app, false);
                    force_draw = true;
                    dirty = true;
                }
                Ok(TuiEvent::Mouse(mouse)) => {
                    app.handle_mouse_event(mouse);
                    while let Ok(Some(next_evt)) = events.try_next() {
                        match next_evt {
                            TuiEvent::Mouse(m) => {
                                app.handle_mouse_event(m);
                            }
                            other => {
                                events.unget(other);
                                break;
                            }
                        }
                    }
                    dispatch_provider_refresh(
                        &mut app,
                        &http_client,
                        &base_url,
                        &provider_refresh_tx,
                    );
                    handoff::dispatch_pending_handoff(
                        &mut app,
                        &http_client,
                        &base_url,
                        &handoff_tx,
                    );
                    process_session_switch(
                        &mut app,
                        &mut subscribed_session,
                        &pending_model_selections,
                        &mut skill_refresh,
                    );
                    child_history.request_visible(&app, false);
                    force_draw = true;
                    dirty = true;
                }
                Ok(TuiEvent::Resize(columns, _)) => {
                    app.handle_terminal_resize(columns);
                    force_draw = true;
                    dirty = true;
                }
                Ok(TuiEvent::Tick) => {
                    app.tick();
                    quota_poller.sync(&mut app, false);
                    herdr.iter_mut().for_each(|h| h.sync(&app));
                    let caret_blink = app.input.tick % 15 == 0;
                    if app.is_running || app.has_active_animation() || caret_blink {
                        if app.is_running || app.has_active_animation() {
                            app.animation_tick = app.animation_tick.wrapping_add(1);
                        }
                        dirty = true;
                    }
                }
                Ok(TuiEvent::Paste(text)) => {
                    app.handle_paste(&text);
                    force_draw = true;
                    dirty = true;
                }
                Err(e) => return Err(CliError::Tui(e.to_string())),
            },
            msg = client.next() => match msg {
                Some(msg) => {
                    let mut ctx = ServerMessageContext {
                        app: &mut app,
                        sender: &sender,
                        switch_tx: &switch_tx,
                        http_client: &http_client,
                        base_url: &base_url,
                        catalog_tx: &catalog_tx,
                        status_event_revision: &mut status_event_revision,
                        skill_refresh: &mut skill_refresh,
                        mcp_tx: &mcp_tx,
                        child_history: &mut child_history,
                        pending_model_selections: &mut pending_model_selections,
                        quota_poller: &mut quota_poller,
                        active_session_saved_model: &mut active_session_saved_model,
                        active_session_model_overridden: &mut active_session_model_overridden,
                    };
                    process_server_message(&mut ctx, msg);
                    while let Ok(next_msg) = client.try_next() {
                        process_server_message(&mut ctx, next_msg);
                    }
                    dirty = true;
                }
                None => break, // client shut down: the daemon is gone
            },
            _ = catalog_status_refresh.tick() => session_catalog::request_running_refresh(&app, &catalog_tx, http_client.clone(), base_url.clone(), status_event_revision),
            Some((new_id, revision, input_generation, request_sequence, load_kind, result)) = switch_rx.recv() => {
                // Only apply the history load if this session is still active
                // (the user may have switched again while the fetch flew).
                if app.is_current_session_view(new_id, revision) {
                    if !app.is_latest_history_request(request_sequence) {
                        if load_kind.sends_subscribe_after_load() {
                            sender.send(WsCommand::Subscribe { session_id: Some(new_id) });
                        }
                        continue;
                    }
                    if session_switch::history_input_changed(&app, input_generation) {
                        session_switch::schedule_history_load(&mut app, &switch_tx, &http_client, &base_url, new_id, revision, load_kind);
                        continue;
                    }
                    app.session_history_loading = false;
                    match result {
                        Ok(snapshot) => {
                            apply_current_history_snapshot(&mut app, new_id, revision, request_sequence, load_kind, snapshot);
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
                    dirty = true;
                }
            },
            Some((new_id, skills)) = skill_refresh.results.recv() => {
                if app.active_session_id == Some(new_id) {
                    app.set_available_skills(skills);
                    dirty = true;
                }
            },
            Some((new_id, rows)) = mcp_rx.recv() => {
                if app.active_session_id == Some(new_id) {
                    app.set_mcp_servers(rows);
                    dirty = true;
                }
            },
            Some(result) = child_history.receiver.recv() => {
                child_history.apply_result(&mut app, result);
                dirty = true;
            },
            Some(catalog) = catalog_rx.recv() => {
                session_catalog::apply_result(
                    &mut app,
                    catalog,
                    status_event_revision,
                );
                dirty = true;
            },
            Some((deleted_id, result)) = delete_rx.recv() => {
                app.complete_session_delete(deleted_id, result);
                process_session_switch(
                    &mut app,
                    &mut subscribed_session,
                    &pending_model_selections,
                    &mut skill_refresh,
                );
                dirty = true;
            },
            Some((new_id, result)) = model_rx.recv() => {
                if app.active_session_id == Some(new_id) {
                    if let Ok(session) = result {
                        app.restore_parent_running_status(
                            session.status == mahcode_core::SessionStatus::Running,
                        );
                        let default_model = config
                            .selected_model()
                            .filter(|id| app.available_models.iter().any(|model| model.id == *id));
                        let saved_model = pending_model_selections
                            .get(&new_id)
                            .map(String::as_str)
                            .or(session.selected_model.as_deref());
                        active_session_saved_model = saved_model.map(str::to_string);
                        active_session_model_overridden = pending_model_selections.contains_key(&new_id);
                        apply_session_model(
                            &mut app,
                            config.model_override.as_deref().or(saved_model),
                            default_model,
                        );
                        quota_poller.sync(&mut app, true);
                    }
                    dirty = true;
                }
            },
            Some(models) = startup_models_rx.recv() => {
                apply_startup_model_catalog(
                    &mut app,
                    models,
                    config.model_override.as_deref(),
                    config.selected_model(),
                    active_session_saved_model.as_deref(),
                    active_session_model_overridden,
                );
                quota_poller.sync(&mut app, true);
                dirty = true;
            },
            Some(result) = model_update_result_rx.recv() => {
                if let Err(message) = result {
                    app.status_hint = Some(message);
                    app.status_hint_ttl = 90;
                    dirty = true;
                }
            },
            Some(result) = provider_refresh_rx.recv() => {
                match result {
                    Ok(models) => {
                        app.complete_provider_refresh(models);
                    }
                    Err(message) => {
                        app.transcript.push(TranscriptItem::System(format!(
                            "Failed to refresh models: {message}"
                        )));
                    }
                }
                dirty = true;
            },
            Some(update) = handoff_rx.recv() => {
                handoff::apply_handoff_update(&mut app, update);
                dirty = true;
            },
            Some(update) = quota_rx.recv() => {
                quota_poller.apply(&mut app, update);
                dirty = true;
            },
        }
    }

    herdr.iter_mut().for_each(|h| h.release());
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
    crate::resume::print_resume_hint(is_remote.then_some(base_url.as_str()), app.active_session_id);
    Ok(())
}

/// Rebuilds parent history for unit tests, including completed child reports.
#[cfg(test)]
pub(crate) fn populate_transcript_from_messages(app: &mut App, messages: Vec<MessageRecord>) {
    use self::transcript_hydration::{
        populate_transcript_from_messages_deferred_reports, reconcile_subagent_results,
    };
    use std::collections::HashSet;
    let reports =
        populate_transcript_from_messages_deferred_reports(app, messages, &HashSet::new());
    reconcile_subagent_results(app, reports, &HashSet::new());
}

/// `GET` a JSON resource from the daemon, surfacing transport and HTTP
/// errors as [`CliError::Daemon`].
pub(super) async fn get_json<T>(client: &reqwest::Client, url: &str) -> Result<T, CliError>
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
    if let Err(e) = response.error_for_status_ref() {
        // The daemon says why in the body (a project folder that is missing).
        let body: serde_json::Value = response.json().await.unwrap_or_default();
        let why = body["error"].as_str().map(|why| format!(": {why}")).unwrap_or_default();
        return Err(CliError::Daemon(format!("daemon rejected request to {url}: {e}{why}")));
    }
    response
        .json()
        .await
        .map_err(|e| CliError::Daemon(format!("failed to decode daemon response from {url}: {e}")))
}

#[path = "handlers_subcommands.rs"]
mod handlers_subcommands;
pub use handlers_subcommands::{dispatch, handle_auth, handle_config, handle_mcp, handle_run};
#[cfg(test)]
use handlers_subcommands::run_message_command;
use handlers_subcommands::tui_env_token;

#[cfg(test)]
#[path = "handlers_tests.rs"]
mod handlers_tests;
