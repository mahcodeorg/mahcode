//! Daemon auto-spawn and process lifecycle management.
//!
//! Provides health checking, background daemon spawning, and cross-platform
//! browser opening for the mahcode CLI entry point.

use std::time::{Duration, Instant};

use serde_json::Value;
use tokio::runtime::{Handle, Runtime};

use crate::config::{MahcodeConfig, SPAWNED_MODEL_CONFIG_ENV, serialize_spawned_model_config};
use crate::error::CliError;

/// Path of the daemon health endpoint.
const HEALTH_PATH: &str = "/api/health";
/// Timeout for a single health-check HTTP request.
const HEALTH_TIMEOUT: Duration = Duration::from_millis(500);
/// Interval between health polls while waiting for a spawned daemon.
const POLL_INTERVAL: Duration = Duration::from_millis(100);

/// Issue a fast `GET http://{host}:{port}/api/health` with a 500ms timeout.
///
/// Returns `Ok(true)` when the daemon answers with a successful status and a
/// valid health JSON body (an object carrying a `"status"` field, e.g.
/// `{"status": "ok", "version": "0.1.0"}`). Returns `Ok(false)` on connection
/// failure, timeout, non-successful status, or invalid JSON — any of those
/// means "daemon not ready". Only HTTP-client construction failures are
/// surfaced as [`CliError`].
pub async fn check_daemon_health(host: &str, port: u16) -> Result<bool, CliError> {
    let url = format!("http://{host}:{port}{HEALTH_PATH}");

    let client = reqwest::Client::builder()
        .timeout(HEALTH_TIMEOUT)
        .build()
        .map_err(|e| CliError::Daemon(format!("failed to build HTTP client: {e}")))?;

    let response = match client.get(&url).send().await {
        Ok(response) => response,
        // Connection refused, DNS failure, timeout, etc. — daemon not ready.
        Err(_) => return Ok(false),
    };

    if !response.status().is_success() {
        return Ok(false);
    }

    let body = match response.text().await {
        Ok(body) => body,
        Err(_) => return Ok(false),
    };

    let Ok(health) = serde_json::from_str::<Value>(&body) else {
        return Ok(false);
    };

    let valid = health.is_object() && health.get("status").and_then(Value::as_str).is_some();
    Ok(valid)
}

/// Ensure a mahcode daemon is reachable at the host/port from `config`.
///
/// If the daemon already answers [`check_daemon_health`], this is a no-op.
/// Otherwise a status message is printed, the current executable is spawned
/// detached with `serve --port {port} --host {host}`, and health is polled
/// until the daemon becomes responsive or `timeout` expires.
/// Poll the daemon health endpoint, driving `check_daemon_health` on the
/// runtime we own when off any async context, or via `block_in_place` on the
/// current runtime's handle when called from within one (e.g. tests).
fn poll_daemon_health(
    owned_rt: &Option<Runtime>,
    handle: &Handle,
    host: &str,
    port: u16,
) -> Result<bool, CliError> {
    let future = check_daemon_health(host, port);
    if let Some(rt) = owned_rt {
        rt.block_on(future)
    } else {
        tokio::task::block_in_place(|| handle.block_on(future))
    }
}

fn configure_spawned_daemon(
    command: &mut std::process::Command,
    config: &MahcodeConfig,
) -> Result<(), CliError> {
    command.env(
        SPAWNED_MODEL_CONFIG_ENV,
        serialize_spawned_model_config(config)?,
    );
    if let Some(url) = &config.wirellm_url {
        command.env("WIRELLM_BASE_URL", url);
    }
    if let Some(key) = &config.wirellm_key {
        command.env("WIRELLM_API_KEY", key);
    }
    Ok(())
}

/// How [`ensure_daemon_running`] brings a missing daemon up.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum LaunchPath {
    /// Start the installed OS service (launchd kickstart / systemctl start).
    Service,
    /// Spawn a detached `serve` child of this process.
    Spawn,
}

/// Use the OS service only when one is installed for the same port; any
/// other port (tests, ad-hoc instances) keeps the detached-spawn behaviour.
pub(crate) fn choose_launch_path(installed_service_port: Option<u16>, wanted_port: u16) -> LaunchPath {
    match installed_service_port {
        Some(port) if port == wanted_port => LaunchPath::Service,
        _ => LaunchPath::Spawn,
    }
}

fn start_via_service() -> Result<(), CliError> {
    let paths = crate::service::ServicePaths::current()?;
    let runner = crate::service::SystemRunner;
    crate::service::platform_manager(&paths, &runner)?.start(false)
}

fn spawn_detached(config: &MahcodeConfig, host: &str, port: u16, url: &str) -> Result<(), CliError> {
    eprintln!(
        "mahcode: daemon not reachable at {url}; spawning detached `serve --port {port} --host {host}`"
    );

    let mut command = std::process::Command::new(
        std::env::current_exe()
            .map_err(|e| CliError::Daemon(format!("failed to locate current executable: {e}")))?,
    );
    command.args(["serve", "--port", &port.to_string(), "--host", host]);
    command.stdin(std::process::Stdio::null());
    command.stdout(std::process::Stdio::null());
    command.stderr(std::process::Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // A console of its own that is never shown: this terminal's Ctrl+C
        // and closing it do not reach the daemon, and "Stop mahcode" and the
        // installer can still send it Ctrl+C. `DETACHED_PROCESS` would leave
        // it without a console, `CREATE_NEW_PROCESS_GROUP` deaf to Ctrl+C.
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    configure_spawned_daemon(&mut command, config)?;
    let child = command
        .spawn()
        .map_err(|e| CliError::Daemon(format!("failed to spawn daemon process: {e}")))?;
    // Detach: let the daemon outlive this process without waiting on it.
    std::mem::forget(child);
    Ok(())
}

pub fn ensure_daemon_running(config: &MahcodeConfig, timeout: Duration) -> Result<(), CliError> {
    let host = config.server_host();
    let port = config.server_port();
    let url = format!("http://{host}:{port}{HEALTH_PATH}");

    // Reuse the runtime we are already on when inside an async context (so the
    // runtime can be dropped from a sync context only); otherwise drive a
    // short-lived runtime of our own.
    let (owned_rt, handle) = match Handle::try_current() {
        Ok(handle) => (None, handle),
        Err(_) => {
            let rt = Runtime::new()
                .map_err(|e| CliError::Daemon(format!("failed to start async runtime: {e}")))?;
            let handle = rt.handle().clone();
            (Some(rt), handle)
        }
    };

    if poll_daemon_health(&owned_rt, &handle, &host, port)? {
        return Ok(());
    }

    // Never touch the user's real service from unit tests.
    let installed = if cfg!(test) { None } else { crate::service::installed_service_port() };
    let mut spawn = true;
    if choose_launch_path(installed, port) == LaunchPath::Service {
        eprintln!("mahcode: daemon not reachable at {url}; starting the mahcode service");
        match start_via_service() {
            Ok(()) => spawn = false,
            Err(e) => eprintln!("mahcode: service start failed ({e}); spawning a detached daemon"),
        }
    }
    if spawn {
        spawn_detached(config, &host, port, &url)?;
    }

    let start = Instant::now();
    loop {
        if poll_daemon_health(&owned_rt, &handle, &host, port)? {
            return Ok(());
        }
        let elapsed = start.elapsed();
        if elapsed >= timeout {
            return Err(CliError::Daemon(format!(
                "daemon at {url} did not become healthy within {timeout:?}"
            )));
        }
        let remaining = timeout - elapsed;
        std::thread::sleep(POLL_INTERVAL.min(remaining));
    }
}

/// Open `url` in the default browser using the platform's URL opener
/// (`open` on macOS, `xdg-open` on Linux, `cmd /c start` on Windows).
///
/// The opener is spawned detached; this returns once launch has been
/// requested, not when the browser exits.
pub fn open_browser(url: &str) -> Result<(), CliError> {
    // Never launch a browser under `cargo test` or when the user opts out
    // via `MAHCODE_NO_BROWSER`: `cargo test` must never call
    // `/usr/bin open http://127.0.0.1:1/api/health`.
    if cfg!(test) || std::env::var("MAHCODE_NO_BROWSER").is_ok() {
        return Ok(());
    }

    let opener = if cfg!(target_os = "macos") {
        "open"
    } else if cfg!(target_os = "windows") {
        "cmd"
    } else {
        "xdg-open"
    };

    let mut command = std::process::Command::new(opener);
    if cfg!(target_os = "windows") {
        command.args(["/c", "start", ""]);
    }
    command.arg(url);

    let child = command.spawn().map_err(|e| {
        CliError::Daemon(format!("failed to open browser with `{opener} {url}`: {e}"))
    })?;
    std::mem::forget(child);
    Ok(())
}

#[cfg(test)]
#[path = "daemon_mgr_tests.rs"]
mod daemon_mgr_tests;
