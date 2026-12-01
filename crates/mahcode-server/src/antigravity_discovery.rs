//! Automatic detection and model discovery for Google DeepMind Antigravity (`agy`).

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::Duration;

use mahcode_provider::DiscoveredModel;

/// Finds the `agy` binary in `PATH` or standard installation locations.
pub fn find_agy_binary() -> Option<PathBuf> {
    if let Ok(path) = std::env::var("PATH") {
        for dir in std::env::split_paths(&path) {
            let candidate = dir.join("agy");
            if is_executable_file(&candidate) {
                return Some(candidate);
            }
        }
    }
    if let Some(home) = std::env::home_dir() {
        let candidate = home.join(".local/bin/agy");
        if is_executable_file(&candidate) {
            return Some(candidate);
        }
    }
    for standard in ["/usr/local/bin/agy", "/opt/homebrew/bin/agy"] {
        let candidate = PathBuf::from(standard);
        if is_executable_file(&candidate) {
            return Some(candidate);
        }
    }
    None
}

/// Returns true if the `agy` CLI binary is installed and executable.
pub fn is_antigravity_installed() -> bool {
    find_agy_binary().is_some()
}

fn is_executable_file(path: &Path) -> bool {
    if !path.is_file() {
        return false;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if let Ok(metadata) = path.metadata() {
            return metadata.permissions().mode() & 0o111 != 0;
        }
        false
    }
    #[cfg(not(unix))]
    true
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
    let mut cmd = tokio::process::Command::new(agy_path);
    cmd.arg("models");
    cmd.stdin(std::process::Stdio::null());
    cmd.stdout(std::process::Stdio::piped());
    cmd.stderr(std::process::Stdio::null());
    cmd.kill_on_drop(true);

    let output = match tokio::time::timeout(timeout, cmd.output()).await {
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
