//! Subprocess-based streaming provider for OpenCode free models via CLI (`opencode run`).
//!
//! Spawns `opencode run --format json --thinking --auto` and streams NDJSON events
//! into [`StreamChunk`]s.

use std::path::{Path, PathBuf};
use std::process::Stdio;

use mahcode_core::{Role, TokenUsage};
use tokio::process::Command;
use tracing::debug;

use crate::cli_stream_provider::{CliStreamAdapter, CliStreamProvider};
use crate::error::ProviderError;
use crate::model_catalog::DiscoveredModel;
use crate::types::{CompletionRequest, StreamChunk, ToolCallDelta};

/// Known free OpenCode models available for discovery and offline fallback.
pub const KNOWN_OPENCODE_FREE_MODELS: &[(&str, &str)] = &[
    ("opencode/big-pickle", "Big Pickle (Free)"),
    (
        "opencode/deepseek-v4.1-flash-free",
        "DeepSeek V4.1 Flash Free",
    ),
    ("opencode/beam-free", "Beam Free"),
    ("opencode/flint-40b-free", "Flint 40B Free"),
    ("opencode/glm-5.3-flash-free", "GLM 5.3 Flash Free"),
    ("opencode/mimo-v2.6-flash-free", "MIMO V2.6 Flash Free"),
    (
        "opencode/nemotron-3.5-lightning-free",
        "Nemotron 3.5 Lightning Free",
    ),
    (
        "opencode/nemotron-3.5-super-vl-free",
        "Nemotron 3.5 Super VL Free",
    ),
];

/// Resolve the `opencode` executable path.
///
/// Order of precedence:
/// 1. Explicit override passed in `custom`.
/// 2. `OPENCODE_BIN` environment variable.
/// 3. User home directory candidate: `~/.opencode/bin/opencode`.
/// 4. Common local install paths: `/Users/nc/.opencode/bin/opencode`,
///    `/usr/local/bin/opencode`, `/opt/homebrew/bin/opencode`.
/// 5. Standard `PATH` lookup.
/// 6. Fallback string `"opencode"`.
pub fn resolve_opencode_binary(custom: Option<&Path>) -> PathBuf {
    if let Some(path) = custom {
        if path.exists() {
            return path.to_path_buf();
        }
    }

    if let Ok(bin) = std::env::var("OPENCODE_BIN") {
        let p = PathBuf::from(bin);
        if p.exists() {
            return p;
        }
    }

    if let Ok(home) = std::env::var("HOME") {
        let candidate = PathBuf::from(home).join(".opencode/bin/opencode");
        if candidate.is_file() {
            return candidate;
        }
    }

    for fallback in [
        "/Users/nc/.opencode/bin/opencode",
        "/usr/local/bin/opencode",
        "/opt/homebrew/bin/opencode",
    ] {
        let p = PathBuf::from(fallback);
        if p.is_file() {
            return p;
        }
    }

    if let Ok(path_var) = std::env::var("PATH") {
        for dir in std::env::split_paths(&path_var) {
            let candidate = dir.join("opencode");
            if candidate.is_file() {
                return candidate;
            }
        }
    }

    PathBuf::from("opencode")
}

/// Compile a conversation history into a unified prompt string for stdin.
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

/// CLI streaming adapter for OpenCode free models via `opencode run`.
#[derive(Clone, Debug)]
pub struct OpencodeFreeAdapter {
    binary_path: PathBuf,
}

impl Default for OpencodeFreeAdapter {
    fn default() -> Self {
        Self::new()
    }
}

impl OpencodeFreeAdapter {
    /// Create a new adapter resolving `opencode` from standard locations.
    pub fn new() -> Self {
        Self {
            binary_path: resolve_opencode_binary(None),
        }
    }

    /// Create an adapter pointing to a specific executable path.
    pub fn with_binary_path(path: impl Into<PathBuf>) -> Self {
        Self {
            binary_path: path.into(),
        }
    }

    /// Path to the configured `opencode` binary.
    pub fn binary_path(&self) -> &Path {
        &self.binary_path
    }
}

impl CliStreamAdapter for OpencodeFreeAdapter {
    fn provider_name(&self) -> &'static str {
        "opencode-free"
    }

    fn build_command(&self, req: &CompletionRequest) -> Result<Command, ProviderError> {
        let mut cmd = Command::new(&self.binary_path);
        let model = if req.model.contains('/') {
            req.model.clone()
        } else {
            format!("opencode/{}", req.model)
        };

        cmd.arg("run")
            .arg("--model")
            .arg(model)
            .arg("--format")
            .arg("json")
            .arg("--thinking")
            .arg("--auto");

        Ok(cmd)
    }

    fn format_stdin(&self, req: &CompletionRequest) -> Result<Option<String>, ProviderError> {
        let prompt = compile_prompt(req);
        Ok(Some(prompt))
    }

    fn parse_stdout_line(&self, line: &str) -> Result<Vec<StreamChunk>, ProviderError> {
        parse_opencode_stdout_line(line)
    }

    fn handle_stderr_line(&self, _line: &str) {
        debug!(target: "opencode_free::stderr", "%_line");
    }
}

/// Parse a single NDJSON line from `opencode run --format json`.
pub fn parse_opencode_stdout_line(line: &str) -> Result<Vec<StreamChunk>, ProviderError> {
    let trimmed = line.trim();
    if trimmed.is_empty() {
        return Ok(Vec::new());
    }

    let val: serde_json::Value = match serde_json::from_str(trimmed) {
        Ok(val) => val,
        Err(_) => return Ok(Vec::new()),
    };

    let event_type = val.get("type").and_then(|v| v.as_str()).unwrap_or("");

    match event_type {
        "error" => {
            let error_msg = val
                .get("error")
                .and_then(|e| {
                    e.get("message")
                        .and_then(|m| m.as_str())
                        .or_else(|| e.as_str())
                })
                .or_else(|| val.get("message").and_then(|m| m.as_str()))
                .unwrap_or("opencode CLI reported an error");
            Err(ProviderError::RemoteApi(error_msg.to_string()))
        }
        "reasoning" => {
            let text = val
                .get("part")
                .and_then(|p| p.get("text"))
                .and_then(|t| t.as_str())
                .or_else(|| val.get("text").and_then(|t| t.as_str()));

            if let Some(text) = text {
                if !text.is_empty() {
                    return Ok(vec![StreamChunk::Thinking(text.to_string())]);
                }
            }
            Ok(Vec::new())
        }
        "text" => {
            let text = val
                .get("part")
                .and_then(|p| p.get("text"))
                .and_then(|t| t.as_str())
                .or_else(|| val.get("text").and_then(|t| t.as_str()));

            if let Some(text) = text {
                if !text.is_empty() {
                    return Ok(vec![StreamChunk::Content(text.to_string())]);
                }
            }
            Ok(Vec::new())
        }
        "tool_use" | "tool_call" => {
            let part = val.get("part");
            let tool_name = part
                .and_then(|p| p.get("tool").or_else(|| p.get("name")))
                .and_then(|v| v.as_str())
                .or_else(|| {
                    val.get("tool")
                        .or_else(|| val.get("name"))
                        .and_then(|v| v.as_str())
                });

            let call_id = part
                .and_then(|p| p.get("callID").or_else(|| p.get("id")))
                .and_then(|v| v.as_str())
                .or_else(|| {
                    val.get("callID")
                        .or_else(|| val.get("id"))
                        .and_then(|v| v.as_str())
                });

            let arguments_delta = part
                .and_then(|p| {
                    p.get("input")
                        .or_else(|| p.get("arguments"))
                        .or_else(|| p.get("args"))
                })
                .or_else(|| {
                    val.get("input")
                        .or_else(|| val.get("arguments"))
                        .or_else(|| val.get("args"))
                })
                .map(|args| {
                    if let Some(s) = args.as_str() {
                        s.to_string()
                    } else {
                        serde_json::to_string(args).unwrap_or_default()
                    }
                })
                .unwrap_or_default();

            let index = part
                .and_then(|p| p.get("index"))
                .or_else(|| val.get("index"))
                .and_then(|v| v.as_u64())
                .unwrap_or(0) as usize;

            if tool_name.is_some() || !arguments_delta.is_empty() {
                return Ok(vec![StreamChunk::ToolCall(ToolCallDelta {
                    index,
                    id: call_id.map(str::to_string),
                    name: tool_name.map(str::to_string),
                    arguments_delta,
                })]);
            }
            Ok(Vec::new())
        }
        "step_finish" => {
            let mut chunks = Vec::new();
            let tokens_val = val
                .get("part")
                .and_then(|p| p.get("tokens"))
                .or_else(|| val.get("tokens"))
                .or_else(|| val.get("usage"));

            if let Some(tokens) = tokens_val {
                let input = tokens
                    .get("input")
                    .or_else(|| tokens.get("prompt_tokens"))
                    .and_then(|v| v.as_u64())
                    .unwrap_or(0);
                let output = tokens
                    .get("output")
                    .or_else(|| tokens.get("completion_tokens"))
                    .and_then(|v| v.as_u64())
                    .unwrap_or(0);
                let reasoning = tokens
                    .get("reasoning")
                    .and_then(|v| v.as_u64())
                    .unwrap_or(0);
                let cached = tokens
                    .get("cache")
                    .and_then(|v| v.get("read"))
                    .or_else(|| tokens.get("cached_prompt_tokens"))
                    .and_then(|v| v.as_u64())
                    .unwrap_or(0);

                if input > 0 || output > 0 {
                    chunks.push(StreamChunk::Usage(TokenUsage {
                        input_tokens: input,
                        output_tokens: output,
                        reasoning_tokens: reasoning,
                        cache_read_tokens: cached,
                        cache_write_tokens: 0,
                    }));
                }
            }
            Ok(chunks)
        }
        _ => Ok(Vec::new()),
    }
}

/// Convenience type alias for an OpenCode Free streaming provider.
pub type OpencodeFreeProvider = CliStreamProvider<OpencodeFreeAdapter>;

impl CliStreamProvider<OpencodeFreeAdapter> {
    /// Construct a new OpenCode Free streaming provider resolving `opencode` from PATH / standard locations.
    pub fn new() -> Self {
        CliStreamProvider::from_adapter(OpencodeFreeAdapter::new())
    }

    /// Construct an OpenCode Free streaming provider using an explicit binary path.
    pub fn with_binary_path(path: impl Into<PathBuf>) -> Self {
        CliStreamProvider::from_adapter(OpencodeFreeAdapter::with_binary_path(path))
    }
}

/// Check if a model identifier belongs to the free OpenCode catalog.
pub fn is_opencode_free_model(model_id: &str) -> bool {
    let id = model_id.trim();
    if id.starts_with("opencode-go/") {
        return false;
    }
    if !id.starts_with("opencode/") {
        return false;
    }

    id == "opencode/big-pickle"
        || id.ends_with("-free")
        || KNOWN_OPENCODE_FREE_MODELS
            .iter()
            .any(|(known, _)| *known == id)
}

/// Derive a human-readable display name for an OpenCode model.
pub fn friendly_name_for_opencode_model(model_id: &str) -> String {
    for (id, name) in KNOWN_OPENCODE_FREE_MODELS {
        if *id == model_id {
            return (*name).to_string();
        }
    }

    let suffix = model_id.strip_prefix("opencode/").unwrap_or(model_id);
    suffix
        .split('-')
        .map(|segment| {
            let mut c = segment.chars();
            match c.next() {
                None => String::new(),
                Some(f) => f.to_uppercase().collect::<String>() + c.as_str(),
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// Returns the context window size in tokens for a given OpenCode model, if known.
pub fn context_window_for_model(model_id: &str) -> Option<u64> {
    let id = model_id.trim();
    let norm = id.strip_prefix("opencode/").unwrap_or(id);
    match norm {
        "big-pickle"
        | "deepseek-v4.1-flash-free"
        | "glm-5.3-flash-free"
        | "mimo-v2.6-flash-free" => Some(200_000),
        "flint-40b-free" | "nemotron-3.5-lightning-free" => Some(262_144),
        "beam-free" | "nemotron-3.5-super-vl-free" => Some(1_048_576),
        "pulse-alpha-free" => Some(200_000),
        _ => None,
    }
}

/// Parse lines from `opencode models` CLI output.
pub fn parse_opencode_models_output(stdout: &str) -> Vec<DiscoveredModel> {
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

        let parts: Vec<&str> = if line.contains('\t') {
            line.split('\t')
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .collect()
        } else {
            line.split_whitespace().collect()
        };

        if parts.is_empty() {
            continue;
        }

        let model_id = parts[0];
        if !is_opencode_free_model(model_id) {
            continue;
        }

        let friendly_name = if parts.len() > 1 {
            parts[1..].join(" ")
        } else {
            friendly_name_for_opencode_model(model_id)
        };

        models.push(DiscoveredModel {
            id: model_id.to_string(),
            name: friendly_name,
            base_url: "cli://opencode".to_string(),
            context_window_tokens: context_window_for_model(model_id),
        });
    }

    models
}

/// Discover available free models from `opencode models` or fallback to the known catalog.
pub async fn discover_opencode_free_models() -> Result<Vec<DiscoveredModel>, ProviderError> {
    let binary = resolve_opencode_binary(None);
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
            let models = parse_opencode_models_output(&stdout);
            if !models.is_empty() {
                return Ok(models);
            }
        }
    }

    // Static fallback list if offline or CLI not found
    Ok(KNOWN_OPENCODE_FREE_MODELS
        .iter()
        .map(|(id, name)| DiscoveredModel {
            id: (*id).to_string(),
            name: (*name).to_string(),
            base_url: "cli://opencode".to_string(),
            context_window_tokens: context_window_for_model(id),
        })
        .collect())
}
