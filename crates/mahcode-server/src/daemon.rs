//! Daemon process lifecycle and HTTP server.
//!
//! [`PidFile`] guarantees single-instance operation through a PID file, and
//! [`start_server`] brings up the full HTTP daemon: SQLite persistence, JSONL
//! transcripts, the Axum router, and graceful shutdown on SIGINT / SIGTERM
//! (or an explicit `oneshot` channel).

use std::io;
use std::net::{IpAddr, SocketAddr};
use std::path::{Path, PathBuf};
use std::process;
#[cfg(unix)]
use std::process::Command;
use std::sync::Arc;

use axum::serve;
use tokio::net::TcpListener;

use crate::{
    antigravity_quota::AntigravityQuotaCache,
    Database, ServerError, TranscriptManager,
    routes::{AppState, build_router_with_cors},
    web_provider::WebProvider,
};

// ---------------------------------------------------------------------------
// PID file
// ---------------------------------------------------------------------------

/// PID-file guard guaranteeing single-instance daemon operation.
///
/// `acquire` reads an existing pid file, if any. When the recorded pid is
/// still alive and belongs to another process, acquisition fails with
/// [`ServerError::AlreadyRunning`]. Otherwise (stale file, missing file, or
/// our own pid) the current pid (`std::process::id()`) is written to the
/// file.
///
/// [`Drop`] removes the file, but only if it still records this instance's
/// pid, so a concurrent daemon instance never gets its file clobbered.
#[derive(Debug)]
pub struct PidFile {
    path: PathBuf,
    pid: u32,
}

impl PidFile {
    /// Acquire the pid file at `path`.
    pub fn acquire(path: impl AsRef<Path>) -> Result<Self, ServerError> {
        let path = path.as_ref().to_path_buf();
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                std::fs::create_dir_all(parent)?;
            }
        }
        let pid = process::id();

        if let Some(contents) = std::fs::read_to_string(&path)
            .ok()
            .filter(|s| !s.trim().is_empty())
        {
            if let Ok(recorded) = contents.trim().parse::<u32>() {
                if recorded != pid && process_is_alive(recorded) {
                    return Err(ServerError::AlreadyRunning(recorded));
                }
            }
        }

        std::fs::write(&path, pid.to_string())?;
        Ok(Self { path, pid })
    }
}

impl Drop for PidFile {
    fn drop(&mut self) {
        let still_ours = std::fs::read_to_string(&self.path)
            .ok()
            .and_then(|contents| contents.trim().parse::<u32>().ok())
            .is_some_and(|recorded| recorded == self.pid);
        if still_ours {
            let _ = std::fs::remove_file(&self.path);
        }
    }
}

#[cfg(windows)]
#[path = "daemon/windows.rs"]
mod windows;

/// Best-effort liveness check for another process.
#[cfg(unix)]
fn process_is_alive(pid: u32) -> bool {
    // `kill -0 <pid>` delivers no signal and succeeds exactly when the
    // process exists and we have permission to signal it.
    Command::new("kill")
        .arg("-0")
        .arg(pid.to_string())
        .status()
        .map(|status| status.success())
        .unwrap_or(false)
}

#[cfg(windows)]
use windows::process_is_alive;

// ---------------------------------------------------------------------------
// Daemon configuration
// ---------------------------------------------------------------------------

/// Configuration for [`start_server`].
pub struct DaemonConfig {
    /// Host to bind. Defaults to `127.0.0.1`.
    pub host: String,
    /// Port to bind. Defaults to `4040`.
    pub port: u16,
    /// Path of the PID file guarding single-instance operation.
    pub pid_file: PathBuf,
    /// Path of the SQLite database file.
    pub db_path: PathBuf,
    /// Directory holding JSONL session transcripts.
    pub transcripts_dir: PathBuf,
    /// Explicitly configured model catalog.
    pub models: std::collections::BTreeMap<String, crate::routes::ConfiguredModel>,
    /// Optional default model ID from that catalog.
    pub default_model: Option<String>,
    /// `default_model` is mahcode's own fallback, which background jobs skip.
    pub default_model_is_builtin: bool,
    /// Maximum retries after the initial transient provider failure.
    pub max_provider_retries: usize,
    /// Bearer token required when the HTTP API is exposed beyond loopback.
    pub api_token: Option<String>,
    /// Exact origins (from `MAHCODE_ALLOWED_ORIGINS`) granted CORS access to
    /// `/api/*`; see [`crate::cors`].
    pub allowed_origins: crate::cors::AllowedOrigins,
    /// `[browser]` safety controls, applied by the optional browser module.
    pub browser: mahcode_core::BrowserSettings,
}

/// Require a loopback-only listener when ChatGPT subscription models are
/// configured, since the daemon WebSocket currently has no authentication.
pub(crate) fn validate_chatgpt_bind_host(
    host: &str,
    models: &std::collections::BTreeMap<String, crate::routes::ConfiguredModel>,
) -> Result<(), ServerError> {
    let has_chatgpt_model = models.keys().any(|id| {
        id.split_once('/')
            .is_some_and(|(provider, slug)| provider == "chatgpt" && !slug.is_empty())
    });
    if !has_chatgpt_model {
        return Ok(());
    }
    let is_loopback = host
        .parse::<IpAddr>()
        .is_ok_and(|address| address.is_loopback());
    if is_loopback {
        return Ok(());
    }
    Err(ServerError::BadRequest(format!(
        "ChatGPT subscription models require the daemon bind host to be a loopback IP (127.0.0.1 or ::1), because the unauthenticated WebSocket can trigger model requests and consume subscription usage; got '{host}'"
    )))
}

/// Web provider operations are unauthenticated local proxy endpoints. Keep
/// them disabled when the daemon listens beyond the loopback interface.
pub(crate) fn web_tools_enabled_for_bind_host(host: &str) -> bool {
    host.parse::<IpAddr>()
        .is_ok_and(|address| address.is_loopback())
}

pub(crate) fn web_tools_enabled(host: &str, api_token: Option<&str>) -> bool {
    web_tools_enabled_for_bind_host(host)
        || api_token.is_some_and(|token| !token.trim().is_empty())
}

/// Whether all API endpoints need bearer authentication for this listener.
pub(crate) fn requires_api_token(host: &str) -> bool {
    !host
        .parse::<IpAddr>()
        .is_ok_and(|address| address.is_loopback())
}

/// Minimum recommended bearer-token length (characters).
pub(crate) const MIN_RECOMMENDED_TOKEN_LEN: usize = 32;

/// Warning text for a configured token shorter than
/// [`MIN_RECOMMENDED_TOKEN_LEN`]. Short tokens still work so existing
/// deployments keep running.
pub(crate) fn weak_token_warning(token: &str) -> Option<String> {
    let length = token.trim().chars().count();
    (length < MIN_RECOMMENDED_TOKEN_LEN).then(|| {
        format!(
            "MAHCODE_API_TOKEN is only {length} characters; the token grants remote code execution, use at least {MIN_RECOMMENDED_TOKEN_LEN} random characters (e.g. `openssl rand -base64 48 | tr -d '/+='`)"
        )
    })
}

/// Returns the persistent data directory (`~/.local/share/mahcode`), falling
/// back to `std::env::temp_dir()` only when `HOME` is unset.
pub fn default_data_dir() -> PathBuf {
    mahcode_core::platform::data_dir().unwrap_or_else(std::env::temp_dir)
}

impl Default for DaemonConfig {
    fn default() -> Self {
        let dir = default_data_dir();
        Self {
            host: "127.0.0.1".to_string(),
            port: 4040,
            pid_file: dir.join("mahcode-daemon.pid"),
            db_path: dir.join("mahcode.db"),
            transcripts_dir: dir.join("transcripts"),
            models: std::collections::BTreeMap::new(),
            default_model: None,
            default_model_is_builtin: false,
            max_provider_retries: 10,
            api_token: None,
            allowed_origins: crate::cors::AllowedOrigins::default(),
            browser: mahcode_core::BrowserSettings::default(),
        }
    }
}

// ---------------------------------------------------------------------------
// Server
// ---------------------------------------------------------------------------

/// Start the HTTP daemon and run it until shutdown is requested.
///
/// Steps:
///
/// 1. Acquires [`PidFile`] at `config.pid_file` (held for the whole call;
///    its `Drop` removes the file on return).
/// 2. Opens [`Database`] at `config.db_path` and [`TranscriptManager`] at
///    `config.transcripts_dir`.
/// 3. Builds [`AppState`] and the Axum router via [`build_router`].
/// 4. Binds a [`TcpListener`] to `{config.host}:{config.port}` and runs
///    [`axum::serve`] with graceful shutdown.
///
/// `wirellm_url`/`wirellm_key` are the config-driven WireLLM gateway
/// connection details, stored on [`AppState`] for
/// [`crate::dispatch::resolve_provider`].
///
/// Shutdown is triggered by `shutdown_rx` when `Some`, otherwise by
/// SIGINT/SIGTERM (CTRL+C on non-Unix platforms).
pub async fn start_server(
    config: DaemonConfig,
    shutdown_rx: Option<tokio::sync::oneshot::Receiver<()>>,
    wirellm_url: Option<String>,
    wirellm_key: Option<String>,
) -> Result<(), ServerError> {
    // 0. Validate listen address before touching PID file or SQLite.
    let listen_address = if config
        .host
        .parse::<IpAddr>()
        .is_ok_and(|address| address.is_ipv6())
    {
        format!("[{}]:{}", config.host, config.port)
    } else {
        format!("{}:{}", config.host, config.port)
    };
    let addr: SocketAddr = listen_address.parse().map_err(|e| {
        ServerError::Io(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("invalid listen address: {e}"),
        ))
    })?;
    validate_chatgpt_bind_host(&config.host, &config.models)?;
    #[cfg(all(unix, feature = "browser"))]
    mahcode_browser::configure(&config.browser);
    let remote_api = requires_api_token(&config.host);
    let api_token = config
        .api_token
        .as_deref()
        .filter(|token| !token.trim().is_empty());
    if remote_api && api_token.is_none() {
        return Err(ServerError::BadRequest(
            "non-loopback binds require MAHCODE_API_TOKEN to protect all HTTP API routes".into(),
        ));
    }
    if let Some(warning) = api_token.and_then(weak_token_warning) {
        tracing::warn!("{warning}");
    }

    // Windows takes the port before anything else, so a second daemon fails
    // there without touching the PID file or the database of the first.
    #[cfg(windows)]
    let early_listener = Some(TcpListener::bind(addr).await.map_err(|e| map_bind_error(addr, e))?);
    #[cfg(not(windows))]
    let early_listener: Option<TcpListener> = None;

    // 1. PID file: held for the entire lifetime of this call.
    let _pid_file = PidFile::acquire(&config.pid_file)?;

    // 2. Subsystems.
    let db = Arc::new(Database::open(&config.db_path)?);
    crate::personal::lock::git::load(&db);
    let interrupted = crate::recover_interrupted_sessions(&db)?;
    if interrupted > 0 {
        tracing::warn!(
            interrupted,
            "marked persisted running sessions as interrupted"
        );
    }
    let transcript_mgr = Arc::new(TranscriptManager::new(&config.transcripts_dir));
    let cache_path = crate::model_cache::model_catalog_cache_path();
    let mut initial_discovered = match crate::model_cache::load_cached_models(&cache_path) {
        Some(cached) => {
            tracing::info!(count = cached.len(), "loaded cached model catalog");
            cached
        }
        None => std::collections::BTreeMap::new(),
    };
    crate::model_cache::seed_builtin_kilo_models(&mut initial_discovered);
    crate::model_cache::seed_synthesized_configured_models(&mut initial_discovered);
    let discovered_models: Arc<std::sync::RwLock<std::collections::BTreeMap<String, mahcode_provider::DiscoveredModel>>> =
        Arc::new(std::sync::RwLock::new(initial_discovered));

    let bg_discovered = Arc::clone(&discovered_models);
    let bg_cache_path = cache_path.clone();
    tokio::spawn(async move {
        let fresh = crate::model_cache::run_discovery().await;
        crate::model_cache::apply_and_persist_discovered_models(
            &bg_discovered,
            &bg_cache_path,
            fresh,
        );
    });

    crate::model_cache::spawn_hourly_model_refresh(Arc::clone(&discovered_models), cache_path);
    let event_bus = mahcode_core::EventBus::default();
    let data_dir = config
        .db_path
        .parent()
        .map_or_else(default_data_dir, Path::to_path_buf);
    let processes = crate::process_registry::ProcessRegistry::new(
        Arc::clone(&db),
        event_bus.clone(),
        data_dir.join("processes"),
    );
    // Keep only the bounded 200-line SQLite tail (no unbounded raw .log files on disk).
    let terminals = Arc::new(crate::terminals::TerminalRegistry::with_db(
        None,
        Arc::clone(&db),
    ));
    if config.default_model_is_builtin {
        db.mark_default_model_builtin();
    }
    let state = AppState {
        db,
        transcript_mgr,
        active_cancellations: Arc::default(),
        child_controls: Default::default(),
        todo_tools: Arc::default(),
        active_steers: Arc::default(),
        active_migrations: Arc::default(),
        permission_service: Arc::new(crate::PermissionCoordinator::new()),
        provider: None,
        models: config.models,
        discovered_models,
        default_model: config.default_model,
        max_provider_retries: config.max_provider_retries,
        wirellm_url,
        wirellm_key,
        event_bus,
        relay: Default::default(),
        web_provider: Arc::new(if web_tools_enabled(&config.host, api_token) {
            WebProvider::start_background(default_data_dir().join("web-provider"))
        } else {
            WebProvider::disabled(
                "Web tools are disabled because the daemon is not bound to a loopback address.",
            )
        }),
        antigravity_quota: AntigravityQuotaCache::new(),
        opencode_quota: crate::opencode_quota::OpenCodeQuotaCache::new(),
        processes,
        terminals,
    };
    // So the first opening of the model picker already knows who is signed out.
    crate::engine_status::refresh_if_stale(&state);
    crate::utility_model::apply_saved_concurrency(&state);
    // Marks a daemon already in use, before anything can be deleted.
    if let Err(error) = crate::onboarding::progress(&state.db) {
        tracing::warn!(%error, "failed to read first-launch state");
    }
    // Bind before spawning the scheduler so bind failures leave no tasks behind.
    let listener = match early_listener {
        Some(listener) => listener,
        None => TcpListener::bind(addr).await.map_err(|e| map_bind_error(addr, e))?,
    };
    tracing::info!(%addr, "mahcode server listening");
    let relay_dir = config
        .db_path
        .parent()
        .map_or_else(default_data_dir, Path::to_path_buf)
        .join("relay");
    let bound = listener.local_addr()?;
    crate::mcp_client::set_listen_port(bound.port());
    state
        .relay
        .configure(Arc::clone(&state.db), relay_dir, loopback_authority(bound));
    state.relay.start_if_enabled();
    let telegram = crate::telegram::TelegramHandle::default();
    let data = config
        .db_path
        .parent()
        .map_or_else(default_data_dir, Path::to_path_buf);
    telegram.configure(data.join("telegram"));
    // Speech recognition belongs to the daemon; Telegram is one user of it.
    let speech: Arc<dyn crate::voice::Voice> = Arc::new(crate::voice::LocalVoice::new(
        data.join("speech-recognition"),
    ));
    telegram.set_voice(speech.clone());
    telegram.attach(state.clone());
    telegram.start_if_enabled();
    if crate::assets::web_ui_available() {
        tracing::info!(url = %format!("http://{addr}/"), "serving embedded Web UI");
    } else {
        tracing::warn!("Web UI bundle not embedded; build frontend/ and rebuild to serve it");
    }
    crate::claude_context_backfill::spawn_backfill(Arc::clone(&state.db));
    if !cfg!(test) {
        crate::combine_runner::recover_combine_jobs(state.clone());
    }
    let reaction_state = state.clone();
    let reaction_scheduler = tokio::spawn(async move {
        let mut interval = tokio::time::interval(std::time::Duration::from_secs(1));
        let mut tasks = tokio::task::JoinSet::new();
        loop {
            interval.tick().await;
            while tasks.try_join_next().is_some() {}
            match reaction_state.db.parents_needing_reaction() {
                Ok(parents) => {
                    for parent in parents {
                        let state = reaction_state.clone();
                        tasks.spawn(async move {
                            crate::background_reaction::dispatch_background_reaction(state, parent)
                                .await
                        });
                    }
                }
                Err(error) => tracing::warn!(%error, "failed to load pending subagent reactions"),
            }
        }
    });
    crate::held_messages::resume(&state);
    let session_sweeper = crate::session_ttl::spawn_session_ttl_sweeper(state.clone());
    let automation_scheduler = crate::automation_runner::spawn_automation_scheduler(state.clone());
    let reflection_scheduler = crate::reflection_scheduler::spawn_reflection_scheduler(state.clone());
    let quota_warmup_scheduler =
        crate::antigravity_quota_warmup::spawn_quota_warmup_scheduler(state.clone());
    let update_check = crate::update_check::spawn_update_check(Arc::clone(&state.db));
    let model_stats_refresh = crate::model_stats::spawn_refresh(Arc::clone(&state.db));
    let quota_release_tick = crate::quota_block::spawn_quota_release_tick(state.clone());
    let claude_quota_probe = crate::claude_quota::spawn_background_probe();
    let usage_poller = crate::routes_usage::spawn_usage_poller(state.clone());
    let process_wake = crate::process_wake::spawn_process_wake(state.clone());
    let session_wake = crate::session_wake::spawn_session_wake(state.clone());
    crate::personal::messages::deliver::spawn(state.clone());
    crate::personal::access::deliver::spawn(state.clone());
    let mailbox_checker = crate::mailbox_check::spawn_mailbox_checker(state.clone());
    let bot_auto_compact = crate::bot_compactor::spawn_bot_auto_compact(state.clone());
    let bot_idle_compact = crate::bot_compactor::spawn_bot_idle_compact(state.clone());
    let relay = state.relay.clone();
    let router =
        build_router_with_cors(state, config.api_token, remote_api, config.allowed_origins)
            .layer(axum::Extension(telegram.clone()))
            .layer(axum::Extension(speech));

    // 4. Shutdown: explicit channel wins; otherwise wait for signals.
    let shutdown = async move {
        if let Some(rx) = shutdown_rx {
            let _ = rx.await;
            return;
        }
        wait_for_shutdown_signal().await;
    };

    let result = serve(
        listener,
        router.into_make_service_with_connect_info::<SocketAddr>(),
    )
    .with_graceful_shutdown(shutdown)
    .await
    .map_err(|e| ServerError::Io(io::Error::other(e.to_string())));
    reaction_scheduler.abort();
    session_sweeper.abort();
    automation_scheduler.abort();
    reflection_scheduler.abort();
    quota_warmup_scheduler.abort();
    update_check.abort();
    model_stats_refresh.abort();
    quota_release_tick.abort();
    claude_quota_probe.abort();
    usage_poller.abort();
    process_wake.abort();
    session_wake.abort();
    mailbox_checker.abort();
    bot_auto_compact.abort();
    bot_idle_compact.abort();
    relay.stop();
    telegram.stop().await;
    result?;
    Ok(())
}

/// Maps a [`TcpListener::bind`] error to a clear user-facing [`ServerError`],
/// turning `AddrInUse` (e.g. Windows `os error 10048`) into an actionable message.
pub(crate) fn map_bind_error(addr: SocketAddr, err: io::Error) -> ServerError {
    if err.kind() == io::ErrorKind::AddrInUse {
        ServerError::Io(io::Error::new(
            io::ErrorKind::AddrInUse,
            format!(
                "Port {} is already in use ({addr}). mahcode is likely already running, or another program is using that port.",
                addr.port()
            ),
        ))
    } else {
        ServerError::Io(err)
    }
}

/// `host:port` the relay client uses to reach this listener over loopback
/// (design §6.3): wildcard binds map to `127.0.0.1` / `[::1]`, anything else
/// is used as bound. Relay callers are only recognised from loopback peers,
/// so a daemon bound to one specific non-loopback address cannot serve the relay.
pub(crate) fn loopback_authority(bound: SocketAddr) -> String {
    match bound {
        SocketAddr::V4(v4) if v4.ip().is_unspecified() => format!("127.0.0.1:{}", bound.port()),
        SocketAddr::V6(v6) if v6.ip().is_unspecified() => format!("[::1]:{}", bound.port()),
        other => other.to_string(),
    }
}

/// Wait for a shutdown signal: `SIGINT`/`SIGTERM` on Unix; Ctrl+C,
/// Ctrl+Break, a closed console or system shutdown on Windows.
pub(crate) async fn wait_for_shutdown_signal() {
    #[cfg(unix)]
    wait_unix_signal().await;
    #[cfg(not(unix))]
    windows::wait_for_shutdown().await;
}

/// Wait for `SIGINT` or `SIGTERM` on Unix.
#[cfg(unix)]
async fn wait_unix_signal() {
    let mut sigterm = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
        .expect("failed to install SIGTERM handler");
    tokio::select! {
        _ = tokio::signal::ctrl_c() => {}
        _ = sigterm.recv() => {}
    }
}
