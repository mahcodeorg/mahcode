//! Automatic detection and model discovery for Google DeepMind Antigravity (`agy`).

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant};

use mahcode_provider::DiscoveredModel;

/// Timeout for `agy login --status`.
const AGY_AUTH_STATUS_TIMEOUT: Duration = Duration::from_secs(8);
/// Short TTL for caching `agy login --status` across background tasks.
const AGY_AUTH_CACHE_TTL: Duration = Duration::from_secs(20);

/// Result of checking `agy login --status`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AntigravityAuthStatus {
    SignedIn,
    SignedOut,
    /// Older `agy` without `--status` or indeterminate failure.
    Unknown,
}

static AGY_AUTH_CACHE: LazyLock<Mutex<Option<(PathBuf, AntigravityAuthStatus, Instant)>>> =
    LazyLock::new(|| Mutex::new(None));

/// Clears the short-lived `agy login --status` cache (called on "Check again").
pub fn clear_antigravity_auth_cache() {
    if let Ok(mut guard) = AGY_AUTH_CACHE.lock() {
        *guard = None;
    }
}

/// Parses the exit status and output of `agy login --status`.
pub fn parse_agy_login_status(
    success: bool,
    exit_code: Option<i32>,
    combined_output: &str,
) -> AntigravityAuthStatus {
    if success {
        return AntigravityAuthStatus::SignedIn;
    }
    let lower = combined_output.to_ascii_lowercase();
    if lower.contains("unknown command")
        || lower.contains("unrecognized")
        || lower.contains("invalid subcommand")
        || lower.contains("unknown flag")
        || lower.contains("unknown option")
        || lower.contains("invalid option")
        || lower.contains("unexpected argument")
        || lower.contains("usage: agy")
    {
        return AntigravityAuthStatus::Unknown;
    }
    if exit_code == Some(1)
        || lower.contains("not logged in")
        || lower.contains("not signed in")
        || lower.contains("signed out")
        || lower.contains("logged out")
    {
        return AntigravityAuthStatus::SignedOut;
    }
    AntigravityAuthStatus::Unknown
}

/// Runs `agy login --status` with a short timeout (never opens a browser).
pub async fn antigravity_auth_status_uncached(agy_path: &Path) -> AntigravityAuthStatus {
    let mut cmd = crate::cli_command::command_for(agy_path);
    cmd.args(["login", "--status"])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    let status = match tokio::time::timeout(AGY_AUTH_STATUS_TIMEOUT, crate::child_tree::output(&mut cmd)).await {
        Ok(Ok(out)) => {
            let mut combined = String::from_utf8_lossy(&out.stdout).into_owned();
            if !out.stderr.is_empty() {
                combined.push('\n');
                combined.push_str(&String::from_utf8_lossy(&out.stderr));
            }
            parse_agy_login_status(out.status.success(), out.status.code(), &combined)
        }
        Ok(Err(_)) | Err(_) => AntigravityAuthStatus::Unknown,
    };
    if let Ok(mut guard) = AGY_AUTH_CACHE.lock() {
        *guard = Some((agy_path.to_path_buf(), status, Instant::now()));
    }
    status
}

/// Cached `agy login --status` check (20s TTL) to avoid spawning `agy` on
/// every background tick.
pub async fn antigravity_auth_status_cached(agy_path: &Path) -> AntigravityAuthStatus {
    if let Ok(guard) = AGY_AUTH_CACHE.lock()
        && let Some((cached_path, status, checked_at)) = guard.as_ref()
        && cached_path == agy_path
        && checked_at.elapsed() < AGY_AUTH_CACHE_TTL
    {
        return *status;
    }
    antigravity_auth_status_uncached(agy_path).await
}

/// Returns `false` only when `agy login --status` explicitly reports signed out.
/// Older `agy` versions (`Unknown`) return `true` so callers keep working.
pub async fn is_antigravity_signed_in(agy_path: &Path) -> bool {
    antigravity_auth_status_cached(agy_path).await != AntigravityAuthStatus::SignedOut
}

/// Finds the `agy` binary via `MAHCODE_AGY_BIN`, fresh `PATH`, or standard installation locations.
pub fn find_agy_binary() -> Option<PathBuf> {
    crate::cli_command::find_engine_binary("MAHCODE_AGY_BIN", "agy")
}

/// Returns true if the `agy` CLI binary is installed and executable.
pub fn is_antigravity_installed() -> bool {
    find_agy_binary().is_some()
}

/// Timeout for `agy models` discovery. Cold starts right after an `agy` update
/// routinely take longer than 5 seconds on macOS (binary verification + first-run
/// handshake), so allow a generous 20-second budget.
pub const AGY_MODELS_TIMEOUT: Duration = Duration::from_secs(20);

/// Parses output from `agy models` into a list of [`DiscoveredModel`].
pub fn parse_agy_models_output(raw: &str) -> Vec<DiscoveredModel> {
    let mut models = Vec::new();

    // Default Antigravity model entry
    models.push(DiscoveredModel {
        id: "antigravity/default".to_string(),
        name: "Antigravity (Default)".to_string(),
        base_url: "cli://agy".to_string(),
        api_key: None,
        headers: BTreeMap::new(),
        context_window_tokens: Some(1_000_000),
        reasoning: false,
        reasoning_efforts: Vec::new(),
        vision: None,
    });

    for line in raw.lines() {
        let line = line.rsplit('\r').next().unwrap_or(line).trim();
        if line.is_empty()
            || line.contains("Fetching")
            || line.starts_with("Usage")
            || line.starts_with("Flags")
            || line.starts_with("-h")
            || line.starts_with("--")
        {
            continue;
        }

        let mut parts = line.split_whitespace();
        let Some(slug) = parts.next() else { continue };

        let display_name: String = parts.collect::<Vec<_>>().join(" ");
        let name = if display_name.is_empty() {
            slug.to_string()
        } else {
            display_name
        };

        let ctx = if slug.contains("claude") {
            200_000
        } else if slug.contains("gpt") {
            128_000
        } else {
            1_000_000
        };

        let meta = mahcode_provider::model_registry::lookup_model_metadata(slug);
        let reasoning = meta.as_ref().map_or_else(
            || {
                slug.contains("thinking")
                    || slug.ends_with("-high")
                    || slug.ends_with("-low")
                    || slug.ends_with("-medium")
            },
            |m| m.reasoning,
        );
        let reasoning_efforts = meta
            .as_ref()
            .map_or_else(Vec::new, |m| m.reasoning_efforts.clone());

        models.push(DiscoveredModel {
            id: format!("antigravity/{slug}"),
            name,
            base_url: "cli://agy".to_string(),
            api_key: None,
            headers: BTreeMap::new(),
            context_window_tokens: Some(ctx),
            reasoning,
            reasoning_efforts,
            vision: None,
        });
    }

    models
}

/// Runs `agy models` asynchronously with a timeout to discover available models.
pub async fn discover_antigravity_models(agy_path: &Path) -> Vec<DiscoveredModel> {
    discover_antigravity_models_with_timeout(agy_path, AGY_MODELS_TIMEOUT).await
}

/// Runs `agy models` with an explicit timeout, falling back to `antigravity/default`
/// on timeout or process error.
pub(crate) async fn discover_antigravity_models_with_timeout(
    agy_path: &Path,
    timeout: Duration,
) -> Vec<DiscoveredModel> {
    if !is_antigravity_signed_in(agy_path).await {
        tracing::debug!("skipping agy models discovery because Antigravity is signed out");
        return parse_agy_models_output("");
    }
    let mut cmd = crate::cli_command::command_for(agy_path);
    cmd.arg("models");
    cmd.stdin(std::process::Stdio::null());
    cmd.stdout(std::process::Stdio::piped());
    cmd.stderr(std::process::Stdio::null());
    cmd.kill_on_drop(true);

    let output = match tokio::time::timeout(timeout, crate::child_tree::output(&mut cmd)).await {
        Ok(Ok(output)) if output.status.success() => {
            String::from_utf8_lossy(&output.stdout).to_string()
        }
        Ok(Ok(output)) => {
            tracing::warn!(status = ?output.status, "agy models exited with non-zero status");
            return parse_agy_models_output("");
        }
        Ok(Err(err)) => {
            tracing::warn!(error = %err, "failed to run agy models");
            return parse_agy_models_output("");
        }
        Err(_) => {
            tracing::warn!(timeout_secs = timeout.as_secs(), "timed out running agy models");
            return parse_agy_models_output("");
        }
    };

    parse_agy_models_output(&output)
}

#[cfg(test)]
#[path = "antigravity_discovery_tests.rs"]
mod antigravity_discovery_tests;
