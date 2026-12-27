//! Live model discovery for the local Claude Code CLI.
//!
//! Sends an `initialize` control request over the CLI's stream-json protocol
//! and reads the `models` list from the `control_response`. This makes no API
//! call and consumes no quota.

use std::path::Path;
use std::process::Stdio;
use std::time::Duration;

use serde::Deserialize;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::process::Command;

const PROBE_TIMEOUT: Duration = Duration::from_secs(15);
const INIT_REQUEST: &str =
    r#"{"type":"control_request","request_id":"mahcode-models","request":{"subtype":"initialize"}}"#;

/// One model entry reported by the CLI's `initialize` response.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ClaudeModelEntry {
    pub value: String,
    pub resolved_model: Option<String>,
    pub display_name: String,
    pub description: Option<String>,
    pub supports_effort: bool,
    pub supported_effort_levels: Vec<String>,
}

#[derive(Deserialize)]
struct InitPayload {
    #[serde(default)]
    models: Vec<ClaudeModelEntry>,
}

/// Parses one JSONL line; returns the model list if it is the
/// `control_response` carrying a non-empty `models` array.
fn parse_line(line: &str) -> Option<Vec<ClaudeModelEntry>> {
    let value: serde_json::Value = serde_json::from_str(line.trim()).ok()?;
    if value.get("type")?.as_str()? != "control_response" {
        return None;
    }
    let payload = value.get("response")?.get("response")?.clone();
    let models: Vec<_> = serde_json::from_value::<InitPayload>(payload)
        .ok()?
        .models
        .into_iter()
        .filter(|m| !m.value.is_empty())
        .collect();
    (!models.is_empty()).then_some(models)
}

/// Extracts the model list from the CLI's stream-json stdout. Unrelated and
/// malformed lines are ignored. Returns `None` when no models were reported.
pub fn parse_initialize_models(jsonl: &str) -> Option<Vec<ClaudeModelEntry>> {
    jsonl.lines().find_map(parse_line)
}

/// Asks the installed `claude` binary for its model list.
pub async fn probe_claude_models(binary: &Path) -> Option<Vec<ClaudeModelEntry>> {
    match tokio::time::timeout(PROBE_TIMEOUT, run_probe(binary)).await {
        Ok(Some(models)) => {
            tracing::debug!(count = models.len(), "claude code model probe succeeded");
            Some(models)
        }
        Ok(None) => {
            tracing::warn!("claude code model probe returned no models");
            None
        }
        Err(_) => {
            tracing::warn!("claude code model probe timed out");
            None
        }
    }
}

async fn run_probe(binary: &Path) -> Option<Vec<ClaudeModelEntry>> {
    let mut cmd = Command::new(binary);
    crate::claude_auth::apply(&mut cmd).await;
    cmd.args(["-p", "--input-format", "stream-json", "--output-format", "stream-json", "--verbose"])
        .current_dir(std::env::temp_dir())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true);
    crate::child_tree::prepare(&mut cmd);
    let mut child = cmd
        .spawn()
        .map_err(|e| tracing::warn!(error = %e, "failed to spawn claude for model probe"))
        .ok()?;
    let _tree_guard = crate::child_tree::adopt(&mut child)
        .map_err(|e| tracing::warn!(error = %e, "failed to adopt claude model probe into process tree"))
        .ok()?;
    {
        let mut stdin = child.stdin.take()?;
        if let Err(e) = stdin.write_all(format!("{INIT_REQUEST}\n").as_bytes()).await {
            tracing::debug!(error = %e, "failed to write claude initialize request");
            return None;
        }
        // Dropping stdin closes it so the CLI does not wait for more input.
    }
    let mut lines = BufReader::new(child.stdout.take()?).lines();
    let mut result = None;
    while let Ok(Some(line)) = lines.next_line().await {
        if let Some(models) = parse_line(&line) {
            result = Some(models);
            break;
        }
    }
    let _ = child.kill().await;
    result
}

#[cfg(test)]
#[path = "claude_code_models_probe_tests.rs"]
mod tests;
