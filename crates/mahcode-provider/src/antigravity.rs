//! Subprocess-based streaming provider for Antigravity (`agy`).
//!
//! Spawns `agy` in non-interactive print mode with `--input-format stream-json`
//! and `--output-format stream-json`, parsing real-time step updates into
//! [`StreamChunk`]s.

use std::path::{Path, PathBuf};
use std::process::Stdio;

use mahcode_core::{Role, TokenUsage};
use tokio::process::Command;
use tracing::debug;

use crate::cli_stream_provider::{CliStreamAdapter, CliStreamProvider};
use crate::error::ProviderError;
use crate::model_catalog::DiscoveredModel;
use crate::types::{CompletionRequest, StreamChunk, ToolCallDelta};

/// Well-known Antigravity models available for offline fallback and discovery.
pub const KNOWN_ANTIGRAVITY_MODELS: &[(&str, &str)] = &[
    ("gemini-4-argon-medium", "Gemini 4 Argon (Medium)"),
    ("gemini-4-argon-high", "Gemini 4 Argon (High)"),
    ("gemini-4-argon-low", "Gemini 4 Argon (Low)"),
    ("gemini-3.8-flash-high", "Gemini 3.8 Flash (High)"),
    ("gemini-3.8-flash-medium", "Gemini 3.8 Flash (Medium)"),
    ("gemini-3.8-flash-low", "Gemini 3.8 Flash (Low)"),
    ("claude-opus-5-5-low", "Claude Opus 5.5 (Low)"),
    ("claude-opus-5-5-medium", "Claude Opus 5.5 (Medium)"),
    ("claude-opus-5-5-high", "Claude Opus 5.5 (High)"),
    ("claude-sonnet-5-5-low", "Claude Sonnet 5.5 (Low)"),
    ("claude-sonnet-5-5-medium", "Claude Sonnet 5.5 (Medium)"),
    ("claude-sonnet-5-5-high", "Claude Sonnet 5.5 (High)"),
    ("gpt-oss-120b-medium", "GPT-OSS 120B (Medium)"),
];

/// Resolve the `agy` executable path.
///
/// Order of precedence:
/// 1. Explicit override passed in `custom`.
/// 2. `ANTIGRAVITY_BIN` or `AGY_BIN` environment variables.
/// 3. Standard `PATH` lookup.
/// 4. Common install locations: `~/.local/bin/agy`, `/Users/nc/.local/bin/agy`,
///    `/usr/local/bin/agy`, `/opt/homebrew/bin/agy`.
/// 5. Fallback string `"agy"`.
pub fn resolve_agy_binary(custom: Option<&Path>) -> PathBuf {
    if let Some(path) = custom {
        if path.exists() {
            return path.to_path_buf();
        }
    }

    if let Ok(bin) = std::env::var("ANTIGRAVITY_BIN").or_else(|_| std::env::var("AGY_BIN")) {
        let p = PathBuf::from(bin);
        if p.exists() {
            return p;
        }
    }

    if let Ok(path_var) = std::env::var("PATH") {
        for dir in std::env::split_paths(&path_var) {
            let candidate = dir.join("agy");
            if candidate.is_file() {
                return candidate;
            }
        }
    }

    if let Ok(home) = std::env::var("HOME") {
        let candidate = PathBuf::from(home).join(".local/bin/agy");
        if candidate.is_file() {
            return candidate;
        }
    }

    for fallback in [
        "/Users/nc/.local/bin/agy",
        "/usr/local/bin/agy",
        "/opt/homebrew/bin/agy",
    ] {
        let p = PathBuf::from(fallback);
        if p.is_file() {
            return p;
        }
    }

    PathBuf::from("agy")
}

/// Strip any `"antigravity/"` prefix from the model identifier.
pub fn strip_model_prefix(model: &str) -> &str {
    model.strip_prefix("antigravity/").unwrap_or(model)
}

/// Returns the context window size in tokens for a given Antigravity model, if known.
pub fn context_window_for_model(model_id: &str) -> Option<u64> {
    let id = strip_model_prefix(model_id.trim());
    if id.starts_with("claude-opus-5-5-")
        || id.starts_with("claude-sonnet-5-5-")
        || id.starts_with("claude-")
    {
        Some(200_000)
    } else if id == "gpt-oss-120b-medium" || id.starts_with("gpt-oss-120b") {
        Some(128_000)
    } else if id.starts_with("gemini-3.8-flash-")
        || id.starts_with("gemini-4-argon-")
        || id.starts_with("gemini-")
    {
        Some(1_000_000)
    } else {
        None
    }
}

/// Determine the `--effort` flag for `agy`, if applicable.
pub fn resolve_effort(req: &CompletionRequest) -> Option<&'static str> {
    if let Some(thinking) = &req.thinking {
        if let Some(budget) = thinking.budget_tokens {
            if budget <= 2048 {
                return Some("low");
            } else if budget <= 8192 {
                return Some("medium");
            } else if budget <= 32768 {
                return Some("high");
            } else {
                return Some("max");
            }
        }
        return Some("medium");
    }

    let model = strip_model_prefix(&req.model);
    if model.ends_with("-low") {
        Some("low")
    } else if model.ends_with("-medium") {
        Some("medium")
    } else if model.ends_with("-high") {
        Some("high")
    } else if model.ends_with("-max") {
        Some("max")
    } else if model.ends_with("-xhigh") {
        Some("xhigh")
    } else {
        None
    }
}

/// Compile a conversation history into a unified prompt string for `agy`.
pub fn compile_prompt(req: &CompletionRequest) -> String {
    let mut parts = Vec::new();
    let mut system_prompts = Vec::new();

    for msg in &req.messages {
        if msg.role == Role::System {
            let trimmed = msg.content.trim();
            if !trimmed.is_empty() {
                system_prompts.push(trimmed);
            }
        }
    }

    if !system_prompts.is_empty() {
        parts.push(format!(
            "[System Instructions]\n{}",
            system_prompts.join("\n\n")
        ));
    }

    let non_system: Vec<_> = req
        .messages
        .iter()
        .filter(|m| m.role != Role::System)
        .collect();

    if non_system.len() == 1 && non_system[0].role == Role::User && parts.is_empty() {
        return non_system[0].content.clone();
    }

    for msg in non_system {
        match msg.role {
            Role::User => parts.push(format!("User:\n{}", msg.content)),
            Role::Assistant => {
                if !msg.content.is_empty() {
                    parts.push(format!("Assistant:\n{}", msg.content));
                }
                for tc in &msg.tool_calls {
                    parts.push(format!("Assistant [Call {}]: {}", tc.name, tc.arguments));
                }
            }
            Role::Tool => {
                parts.push(format!("Tool Output:\n{}", msg.content));
            }
            Role::System => {}
        }
    }

    parts.join("\n\n")
}

/// CLI streaming adapter for Antigravity (`agy`).
#[derive(Clone, Debug)]
pub struct AntigravityAdapter {
    binary_path: PathBuf,
}

impl Default for AntigravityAdapter {
    fn default() -> Self {
        Self::new()
    }
}

impl AntigravityAdapter {
    /// Create a new adapter resolving `agy` from standard locations.
    pub fn new() -> Self {
        Self {
            binary_path: resolve_agy_binary(None),
        }
    }

    /// Create an adapter pointing to a specific `agy` executable binary path.
    pub fn with_binary_path(path: impl Into<PathBuf>) -> Self {
        Self {
            binary_path: path.into(),
        }
    }

    /// Path to the configured `agy` binary.
    pub fn binary_path(&self) -> &Path {
        &self.binary_path
    }
}

impl CliStreamAdapter for AntigravityAdapter {
    fn provider_name(&self) -> &'static str {
        "antigravity"
    }

    fn build_command(
        &self,
        req: &CompletionRequest,
    ) -> Result<Command, ProviderError> {
        let mut cmd = Command::new(&self.binary_path);
        let model = strip_model_prefix(&req.model);

        cmd.arg("--model").arg(model);
        cmd.arg("--input-format").arg("stream-json");
        cmd.arg("--output-format").arg("stream-json");
        cmd.arg("--dangerously-skip-permissions");

        if let Some(effort) = resolve_effort(req) {
            cmd.arg("--effort").arg(effort);
        }

        Ok(cmd)
    }

    fn format_stdin(&self, req: &CompletionRequest) -> Result<Option<String>, ProviderError> {
        let prompt = compile_prompt(req);
        let event = serde_json::json!({
            "event": "user",
            "message": {
                "content": prompt,
            }
        });
        let line = serde_json::to_string(&event)?;
        Ok(Some(format!("{line}\n")))
    }

    fn parse_stdout_line(&self, line: &str) -> Result<Vec<StreamChunk>, ProviderError> {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            return Ok(Vec::new());
        }

        let val: serde_json::Value = match serde_json::from_str(trimmed) {
            Ok(v) => v,
            Err(_) => {
                // Ignore non-JSON log lines or spinners
                return Ok(Vec::new());
            }
        };

        let Some(event) = val.get("event").and_then(|v| v.as_str()) else {
            return Ok(Vec::new());
        };

        let mut chunks = Vec::new();

        match event {
            "step_update" => {
                let step_update = val.get("step_update").unwrap_or(&val);
                let step_type = step_update
                    .get("step_type")
                    .and_then(|v| v.as_str())
                    .unwrap_or("");
                let state = step_update
                    .get("state")
                    .and_then(|v| v.as_str())
                    .unwrap_or("");

                if step_type == "agent_response" {
                    if let Some(text) = step_update.get("text_delta").and_then(|v| v.as_str()) {
                        if !text.is_empty() {
                            chunks.push(StreamChunk::Content(text.to_string()));
                        }
                    }
                    if let Some(usage_val) = step_update.get("usage") {
                        let input_tokens = usage_val
                            .get("input_tokens")
                            .and_then(|v| v.as_u64())
                            .unwrap_or(0);
                        let output_tokens = usage_val
                            .get("output_tokens")
                            .and_then(|v| v.as_u64())
                            .unwrap_or(0);
                        let thinking_tokens = usage_val
                            .get("thinking_tokens")
                            .and_then(|v| v.as_u64())
                            .unwrap_or(0);
                        let cache_read_tokens = usage_val
                            .get("cache_read_tokens")
                            .and_then(|v| v.as_u64())
                            .unwrap_or(0);

                        chunks.push(StreamChunk::Usage(TokenUsage {
                            input_tokens,
                            output_tokens,
                            reasoning_tokens: thinking_tokens,
                            cache_read_tokens,
                            cache_write_tokens: 0,
                        }));
                    }
                } else if step_type == "tool" && state == "ACTIVE" {
                    let tool_name = step_update
                        .get("tool_name")
                        .and_then(|v| v.as_str())
                        .or_else(|| {
                            step_update
                                .get("tool_info")
                                .and_then(|ti| ti.get("name"))
                                .and_then(|v| v.as_str())
                        })
                        .map(ToString::to_string);

                    let params_str = if let Some(params) = step_update
                        .get("tool_info")
                        .and_then(|ti| ti.get("parameters"))
                        .or_else(|| step_update.get("parameters"))
                    {
                        if let Some(s) = params.as_str() {
                            s.to_string()
                        } else {
                            serde_json::to_string(params).unwrap_or_default()
                        }
                    } else {
                        String::new()
                    };

                    let index = step_update
                        .get("step_index")
                        .and_then(|v| v.as_u64())
                        .unwrap_or(0) as usize;

                    let id = step_update
                        .get("tool_call_id")
                        .or_else(|| step_update.get("call_id"))
                        .or_else(|| step_update.get("id"))
                        .and_then(|v| v.as_str())
                        .map(ToString::to_string);

                    chunks.push(StreamChunk::ToolCall(ToolCallDelta {
                        index,
                        id,
                        name: tool_name,
                        arguments_delta: params_str,
                    }));
                }
            }
            "result" => {
                let result = val.get("result").unwrap_or(&val);
                let status = result.get("status").and_then(|v| v.as_str()).unwrap_or("");
                if status == "SUCCESS" {
                    chunks.push(StreamChunk::Done(Some("stop".into())));
                } else if status == "ERROR" {
                    let error_msg = result
                        .get("error")
                        .and_then(|v| v.as_str())
                        .or_else(|| result.get("message").and_then(|v| v.as_str()))
                        .or_else(|| result.get("response").and_then(|v| v.as_str()))
                        .unwrap_or("antigravity execution reported error status");
                    return Err(ProviderError::RemoteApi(error_msg.to_string()));
                }
            }
            _ => {}
        }

        Ok(chunks)
    }

    fn handle_stderr_line(&self, _line: &str) {
        debug!(target: "antigravity::stderr", "%_line");
    }
}

/// Convenience alias for an Antigravity streaming provider.
pub type AntigravityProvider = CliStreamProvider<AntigravityAdapter>;

impl CliStreamProvider<AntigravityAdapter> {
    /// Construct a new Antigravity streaming provider resolving `agy` from PATH / standard locations.
    pub fn new() -> Self {
        CliStreamProvider::from_adapter(AntigravityAdapter::new())
    }

    /// Construct an Antigravity streaming provider using an explicit binary path.
    pub fn with_binary_path(path: impl Into<PathBuf>) -> Self {
        CliStreamProvider::from_adapter(AntigravityAdapter::with_binary_path(path))
    }
}

impl Default for CliStreamProvider<AntigravityAdapter> {
    fn default() -> Self {
        Self::new()
    }
}

/// Discover available models from `agy models` or fallback to the known catalog.
pub async fn discover_antigravity_models() -> Result<Vec<DiscoveredModel>, ProviderError> {
    let binary = resolve_agy_binary(None);
    if let Ok(output) = Command::new(&binary)
        .arg("models")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .await
    {
        if output.status.success() {
            let stdout = String::from_utf8_lossy(&output.stdout);
            let models = parse_agy_models_output(&stdout);
            if !models.is_empty() {
                return Ok(models);
            }
        }
    }

    // Offline / fallback catalog
    Ok(KNOWN_ANTIGRAVITY_MODELS
        .iter()
        .map(|(id, name)| DiscoveredModel {
            id: format!("antigravity/{id}"),
            name: (*name).to_string(),
            base_url: "cli://agy".to_string(),
            context_window_tokens: context_window_for_model(id),
        })
        .collect())
}

/// Parse lines from `agy models` command output.
pub fn parse_agy_models_output(stdout: &str) -> Vec<DiscoveredModel> {
    let mut models = Vec::new();
    for line in stdout.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty()
            || trimmed.starts_with("Fetching")
            || trimmed.starts_with('⠋')
            || trimmed.starts_with('⠙')
            || trimmed.starts_with('⠹')
        {
            continue;
        }

        // Output lines may be tab-separated or whitespace-separated
        let parts: Vec<&str> = if line.contains('\t') {
            line.split('\t').map(str::trim).filter(|s| !s.is_empty()).collect()
        } else {
            line.split_whitespace().collect()
        };

        if parts.is_empty() {
            continue;
        }

        let model_id = parts[0];
        // Skip header lines if any
        if model_id.eq_ignore_ascii_case("model") || model_id.eq_ignore_ascii_case("name") {
            continue;
        }

        let friendly_name = if parts.len() > 1 {
            parts[1..].join(" ")
        } else {
            model_id.to_string()
        };

        models.push(DiscoveredModel {
            id: format!("antigravity/{model_id}"),
            name: friendly_name,
            base_url: "cli://agy".to_string(),
            context_window_tokens: context_window_for_model(model_id),
        });
    }

    models
}
