//! CLI fallback for the Antigravity quota meter.
//!
//! When no Antigravity desktop `language_server` process is running (e.g. on
//! headless Linux or when using the `agy` CLI standalone), `agy usage --json`
//! queries the account's quota summary directly without an IDE daemon.

use std::path::Path;
use std::process::Stdio;
use std::time::Duration;

use serde::Deserialize;

use crate::antigravity_discovery::find_agy_binary;
use crate::antigravity_quota::{QuotaBucket, QuotaError, QuotaGroup, QuotaSummary};

/// Timeout for `agy usage --json` (allows cold-start binary verification).
const AGY_USAGE_TIMEOUT: Duration = Duration::from_secs(15);

#[derive(Deserialize)]
struct AgyUsageEnvelope {
    #[serde(default)]
    status: Option<String>,
    #[serde(default)]
    response: Option<String>,
    #[serde(default)]
    command: Option<AgyUsageCommand>,
}

#[derive(Deserialize)]
struct AgyUsageCommand {
    #[serde(default)]
    data: Option<AgyUsageData>,
}

#[derive(Deserialize)]
struct AgyUsageData {
    #[serde(default)]
    description: Option<String>,
    #[serde(default)]
    groups: Vec<AgyUsageGroup>,
}

#[derive(Deserialize)]
struct AgyUsageGroup {
    name: String,
    #[serde(default)]
    description: Option<String>,
    #[serde(default)]
    buckets: Vec<AgyUsageBucket>,
}

#[derive(Deserialize)]
struct AgyUsageBucket {
    id: String,
    name: String,
    #[serde(default)]
    description: Option<String>,
    window: String,
    remaining_fraction: f64,
    #[serde(default)]
    reset_time: Option<String>,
}

/// Parse the JSON payload produced by `agy usage --json` into [`QuotaSummary`].
pub(crate) fn parse_agy_usage_json(raw: &str) -> Result<QuotaSummary, QuotaError> {
    let trimmed = raw.trim();
    let json_slice = if trimmed.starts_with('{') {
        trimmed
    } else if let Some(idx) = trimmed.find('{') {
        // Skip any leading spinner or status lines emitted before the JSON object.
        &trimmed[idx..]
    } else {
        return Err(QuotaError::Client(
            "agy usage returned no JSON payload".to_string(),
        ));
    };

    let envelope: AgyUsageEnvelope = serde_json::from_str(json_slice)?;
    if let Some(status) = envelope.status.as_deref()
        && !status.eq_ignore_ascii_case("SUCCESS")
    {
        let detail = envelope
            .response
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(status);
        return Err(QuotaError::Client(format!("agy usage failed: {detail}")));
    }

    let data = envelope
        .command
        .and_then(|c| c.data)
        .ok_or_else(|| QuotaError::Client("agy usage output missing command.data".to_string()))?;

    let groups = data
        .groups
        .into_iter()
        .map(|g| QuotaGroup {
            display_name: g.name,
            description: g.description,
            buckets: g
                .buckets
                .into_iter()
                .map(|b| QuotaBucket {
                    bucket_id: b.id,
                    display_name: b.name,
                    description: b.description,
                    window: b.window,
                    remaining_fraction: b.remaining_fraction,
                    reset_time: b.reset_time,
                    multiplier: None,
                })
                .collect(),
        })
        .collect();

    Ok(QuotaSummary {
        groups,
        description: data.description,
        notes: Vec::new(),
    })
}

/// Fetch Antigravity quota via the installed `agy` CLI (`agy usage --json`).
pub(crate) async fn fetch_cli_quota_summary() -> Result<QuotaSummary, QuotaError> {
    let agy_path = find_agy_binary()
        .ok_or_else(|| QuotaError::Client("agy binary not found".to_string()))?;
    fetch_cli_quota_summary_from(&agy_path).await
}

/// Run `<agy_path> usage --json` with a bounded timeout and parse the summary.
pub(crate) async fn fetch_cli_quota_summary_from(
    agy_path: &Path,
) -> Result<QuotaSummary, QuotaError> {
    if !crate::antigravity_discovery::is_antigravity_signed_in(agy_path).await {
        return Err(QuotaError::Client(
            "Antigravity is not signed in".to_string(),
        ));
    }
    let mut cmd = crate::cli_command::command_for(agy_path);
    cmd.args(["usage", "--json"])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);

    let output = tokio::time::timeout(AGY_USAGE_TIMEOUT, crate::child_tree::output(&mut cmd))
        .await
        .map_err(|_| QuotaError::Client("agy usage timed out".to_string()))?
        .map_err(|e| QuotaError::Client(format!("failed to run agy usage: {e}")))?;

    let stdout = String::from_utf8_lossy(&output.stdout);
    if !output.status.success() {
        // Prefer structured error status from stdout if present; otherwise report stderr.
        if let Err(err @ QuotaError::Client(_)) = parse_agy_usage_json(&stdout)
            && !stdout.trim().is_empty()
        {
            return Err(err);
        }
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
        let detail = if stderr.is_empty() {
            format!("exit status {}", output.status)
        } else {
            stderr
        };
        return Err(QuotaError::Client(format!("agy usage failed: {detail}")));
    }

    parse_agy_usage_json(&stdout)
}

#[cfg(test)]
#[path = "antigravity_quota_cli_tests.rs"]
mod tests;
