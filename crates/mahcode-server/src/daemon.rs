//! Daemon process lifecycle and HTTP server.
//!
//! [`PidFile`] guarantees single-instance operation through a PID file, and
//! [`start_server`] brings up the full HTTP daemon: SQLite persistence, JSONL
//! transcripts, the Axum router, and graceful shutdown on SIGINT / SIGTERM
//! (or an explicit `oneshot` channel).

use std::io;
use std::net::{IpAddr, SocketAddr};
use std::path::{Path, PathBuf};
use std::process::{self, Command};
use std::sync::Arc;

use axum::serve;
use tokio::net::TcpListener;

use crate::{
    Database, ServerError, TranscriptManager,
    routes::{AppState, build_router_with_api_security},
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

#[cfg(not(unix))]
fn process_is_alive(_pid: u32) -> bool {
    // No dependency-free cross-platform check exists; treat the pid as dead
    // so a stale file is simply overwritten.
    false
}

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
    /// Maximum retries after the initial transient provider failure.
    pub max_provider_retries: usize,
    /// Bearer token required when the HTTP API is exposed beyond loopback.
    pub api_token: Option<String>,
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

/// Whether all API endpoints need bearer authentication for this listener.
pub(crate) fn requires_api_token(host: &str) -> bool {
    !host
        .parse::<IpAddr>()
        .is_ok_and(|address| address.is_loopback())
}

/// Returns the persistent data directory (`~/.local/share/mahcode`), falling
/// back to `std::env::temp_dir()` only when `HOME` is unset.
pub fn default_data_dir() -> PathBuf {
    if let Some(dir) = std::env::var_os("MAHCODE_DATA_DIR") {
        return PathBuf::from(dir);
    }
    if let Some(home) = std::env::var_os("HOME") {
        return PathBuf::from(home)
            .join(".local")
            .join("share")
            .join("mahcode");
    }
    std::env::temp_dir()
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
            max_provider_retries: 10,
            api_token: None,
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

    // 1. PID file: held for the entire lifetime of this call.
    let _pid_file = PidFile::acquire(&config.pid_file)?;

    // 2. Subsystems.
    let db = Arc::new(Database::open(&config.db_path)?);
    let interrupted = crate::recover_interrupted_sessions(&db)?;
    if interrupted > 0 {
        tracing::warn!(
            interrupted,
            "marked persisted running sessions as interrupted"
        );
    }
    let transcript_mgr = Arc::new(TranscriptManager::new(&config.transcripts_dir));
    let cache_path = crate::model_cache::model_catalog_cache_path();
    let initial_discovered = match crate::model_cache::load_cached_models(&cache_path) {
        Some(cached) => {
            tracing::info!(count = cached.len(), "loaded cached model catalog");
            cached
        }
        None => {
            let mut known = std::collections::BTreeMap::new();
            for (id, name) in mahcode_provider::KNOWN_ANTIGRAVITY_MODELS {
                let key = format!("antigravity/{id}");
                known.insert(
                    key.clone(),
                    mahcode_provider::DiscoveredModel {
                        id: key,
                        name: (*name).to_string(),
                        base_url: "cli://agy".to_string(),
                        context_window_tokens: None,
                    },
                );
            }
            for (id, name) in mahcode_provider::KNOWN_OPENCODE_FREE_MODELS {
                let key = (*id).to_string();
                known.insert(
                    key.clone(),
                    mahcode_provider::DiscoveredModel {
                        id: key,
                        name: (*name).to_string(),
                        base_url: "cli://opencode".to_string(),
                        context_window_tokens: None,
                    },
                );
            }
            known
        }
    };
    let discovered_models: Arc<std::sync::RwLock<std::collections::BTreeMap<String, mahcode_provider::DiscoveredModel>>> =
        Arc::new(std::sync::RwLock::new(initial_discovered));

    let bg_discovered = Arc::clone(&discovered_models);
    let bg_cache_path = cache_path.clone();
    tokio::spawn(async move {
        let fresh = crate::model_cache::run_discovery().await;
        if !fresh.is_empty() {
            if let Ok(mut map) = bg_discovered.write() {
                for (id, model) in fresh {
                    map.insert(id, model);
                }
                if let Err(e) = crate::model_cache::persist_cached_models(&bg_cache_path, &map) {
                    tracing::warn!(error = %e, "failed to persist discovered models to cache");
                }
            }
        }
    });

    crate::model_cache::spawn_hourly_model_refresh(Arc::clone(&discovered_models), cache_path);
    let state = AppState {
        db,
        transcript_mgr,
        active_cancellations: Arc::default(),
        child_controls: Default::default(),
        todo_tools: Arc::default(),
        active_steers: Arc::default(),
        permission_service: Arc::new(crate::PermissionCoordinator::new()),
        provider: None,
        models: config.models,
        discovered_models,
        default_model: config.default_model,
        max_provider_retries: config.max_provider_retries,
        wirellm_url,
        wirellm_key,
        event_bus: Default::default(),
        web_provider: Arc::new(if web_tools_enabled_for_bind_host(&config.host) {
            WebProvider::start_background(default_data_dir().join("web-provider"))
        } else {
            WebProvider::disabled(
                "Web tools are disabled because the daemon is not bound to a loopback address.",
            )
        }),
    };
    // Bind before spawning the scheduler so bind failures leave no tasks behind.
    let listener = TcpListener::bind(addr).await?;
    tracing::info!(%addr, "mahcode server listening");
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
    let router = build_router_with_api_security(state, config.api_token, remote_api);

    // 4. Shutdown: explicit channel wins; otherwise wait for signals.
    let shutdown = async move {
        if let Some(rx) = shutdown_rx {
            let _ = rx.await;
            return;
        }
        wait_for_shutdown_signal().await;
    };

    let result = serve(listener, router)
        .with_graceful_shutdown(shutdown)
        .await
        .map_err(|e| ServerError::Io(io::Error::other(e.to_string())));
    reaction_scheduler.abort();
    result?;
    Ok(())
}

/// Wait for a shutdown signal: `SIGINT`/`SIGTERM` on Unix, `CTRL+C`
/// elsewhere.
async fn wait_for_shutdown_signal() {
    #[cfg(unix)]
    wait_unix_signal().await;
    #[cfg(not(unix))]
    tokio::signal::ctrl_c()
        .await
        .expect("failed to install CTRL-C handler");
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
