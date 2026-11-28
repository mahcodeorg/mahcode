//! Provider selection and the built-in echo fallback for server dispatch.

use std::sync::Arc;

use async_trait::async_trait;
use futures_util::stream::iter;
use mahcode_core::Role;
use mahcode_provider::{
    BoxStreamChunk, ChatGptProvider, CompletionRequest, LlmProvider, ProviderError, StreamChunk,
    openai::{OpenAiConfig, OpenAiProvider},
};
use tracing::debug;

use crate::{AppState, ServerError};

/// Resolve a requested/default model against the explicit configuration
/// registry and return the bare model name expected by the provider.
pub(crate) fn resolve_configured_model(
    state: &AppState,
    requested: Option<&str>,
) -> Result<String, ServerError> {
    let id = requested
        .or(state.default_model.as_deref())
        .ok_or_else(|| {
            ServerError::BadRequest(
                "no model configured; add a model under [models] or pass a configured model ID"
                    .to_string(),
            )
        })?;
    if !state.model_is_available(id) {
        return Err(ServerError::BadRequest(format!(
            "model '{id}' is not configured"
        )));
    }
    let (_, model_id) = id.split_once('/').ok_or_else(|| {
        ServerError::BadRequest(format!(
            "configured model ID '{id}' must be provider/model-id"
        ))
    })?;
    if model_id.is_empty() {
        return Err(ServerError::BadRequest(format!(
            "configured model ID '{id}' has no model name"
        )));
    }
    Ok(id.to_string())
}

// ---------------------------------------------------------------------------
// EchoProvider — built-in fallback when no external credentials exist
// ---------------------------------------------------------------------------

/// Built-in LLM provider used when no external credentials are configured.
///
/// Streams a helpful explanation of how to configure API keys or a WireLLM
/// gateway, and answers a few basic commands so a turn is never a dead end.
#[derive(Clone, Debug, Default)]
struct EchoProvider;

impl EchoProvider {
    /// Helpful onboarding text shown when no provider is configured.
    fn help_text() -> String {
        concat!(
            "No LLM provider is configured for this session.\n\n",
            "Responses are handled by a built-in fallback that can only explain or echo.\n",
            "To get real model replies, configure one of these environment variables\n",
            "and restart the daemon:\n",
            "  - ANTHROPIC_API_KEY   (Anthropic Claude)\n",
            "  - OPENAI_API_KEY      (OpenAI and OpenAI-compatible endpoints)\n",
            "  - GEMINI_API_KEY      (Google Gemini)\n\n",
            "Or point at a WireLLM-compatible gateway:\n",
            "  - WIRELLM_BASE_URL=https://gateway.example.com/v1\n\n",
            "Basic commands: `help`, `echo <text>`, `status`.",
        )
        .to_string()
    }

    /// Turn the user's input into a response. Recognizes `help`, `echo ...`,
    /// and `status`; anything else gets the configuration explanation.
    fn response(user_text: &str) -> String {
        let trimmed = user_text.trim();
        if trimmed.is_empty() {
            return Self::help_text();
        }
        match trimmed.to_lowercase().as_str() {
            "help" => Self::help_text(),
            s if s.starts_with("echo ") => trimmed["echo ".len()..].trim().to_string(),
            "status" => [
                "Provider: echo (built-in fallback)",
                "External LLM provider: not configured",
                "Set ANTHROPIC_API_KEY, OPENAI_API_KEY, GEMINI_API_KEY, or WIRELLM_BASE_URL and restart the daemon.",
            ]
            .join("\n"),
            s if s.starts_with("summarize our conversation") => [
                "### Objective & Current Goal",
                "Interactive coding session compacted.",
                "### Constraints & Technical Decisions",
                "Retained active session context and decisions.",
                "### Completed Work & Key Files",
                "Previous turns summarized into this checkpoint.",
                "### Active State & Next Steps",
                "Ready to continue from the compacted checkpoint.",
            ]
            .join("\n"),
            _ => {
                let mut message = Self::help_text();
                message.push_str(
                    "\n\nYour message was delivered, but no model is connected to answer it.\n",
                );
                message.push_str("Try `help`, `echo <text>`, or `status`.");
                message
            }
        }
    }
}

#[async_trait]
impl LlmProvider for EchoProvider {
    fn provider_name(&self) -> &'static str {
        "echo"
    }

    async fn stream(&self, req: &CompletionRequest) -> Result<BoxStreamChunk, ProviderError> {
        let user_text = req
            .messages
            .iter()
            .rev()
            .find(|message| message.role == Role::User)
            .map(|message| message.content.as_str())
            .unwrap_or("");
        let response = Self::response(user_text);
        let mut chunks: Vec<StreamChunk> = response
            .split_whitespace()
            .map(|word| StreamChunk::Content(format!("{word} ")))
            .collect();
        chunks.push(StreamChunk::Done(None));
        Ok(Box::pin(iter(chunks.into_iter().map(Ok))) as BoxStreamChunk)
    }
}

// ---------------------------------------------------------------------------
// Provider resolution
// ---------------------------------------------------------------------------

/// Resolve the LLM provider for a turn.
///
/// Resolution is strictly config-driven — no ambient scanning of vendor API
/// keys. Precedence:
/// 1. An explicitly configured provider instance on [`AppState`]
///    (`state.provider`); this covers explicitly configured vendor providers
///    such as Anthropic/Gemini injected as instances.
/// 2. A WireLLM-compatible gateway: `state.wirellm_url` else the
///    `WIRELLM_BASE_URL` env var, when non-empty, yields an OpenAI-shaped
///    provider keyed by `state.wirellm_key` else `WIRELLM_API_KEY` (or
///    `WIRELLM_API_KEY_FILE`, resolved at startup) else `""`.
/// 3. Explicit OpenAI-compatible config: `OPENAI_API_BASE` or
///    `OPENAI_API_KEY` set in the environment → `OpenAiProvider` (key from
///    `OPENAI_API_KEY`, base from `OPENAI_API_BASE` when set).
/// 4. Else → the built-in [`EchoProvider`].
pub(crate) fn resolve_provider(state: &AppState) -> Arc<dyn LlmProvider> {
    if let Some(provider) = state.provider.as_ref() {
        return Arc::clone(provider);
    }

    // WireLLM-compatible gateway (OpenAI-shaped chat completions).
    let env_url = std::env::var("WIRELLM_BASE_URL").ok();
    let url = state
        .wirellm_url
        .as_deref()
        .or(env_url.as_deref())
        .filter(|url| !url.trim().is_empty());
    if let Some(url) = url {
        let env_key = mahcode_core::secrets::get("WIRELLM_API_KEY");
        let key = state
            .wirellm_key
            .as_deref()
            .or(env_key.as_deref())
            .unwrap_or("");
        debug!(%url, "resolved WireLLM-compatible OpenAI provider");
        return Arc::new(OpenAiProvider::new(
            OpenAiConfig::new(key).with_base_url(url.to_string()),
        ));
    }

    // Explicit OpenAI-compatible configuration from the environment.
    let openai_key = mahcode_core::secrets::get("OPENAI_API_KEY");
    if std::env::var("OPENAI_API_BASE").is_ok() || openai_key.is_some() {
        let key = openai_key.unwrap_or_default();
        let config = OpenAiConfig::new(&key);
        let config = match std::env::var("OPENAI_API_BASE").ok() {
            Some(base) => config.with_base_url(base),
            None => config,
        };
        debug!("resolved OpenAI-compatible provider from environment");
        return Arc::new(OpenAiProvider::new(config));
    }

    debug!("no external LLM credentials configured; using built-in echo provider");
    Arc::new(EchoProvider)
}

/// Parse a model identifier into `(base_model_id, Option<effort>)`.
///
/// Recognizes `#effort`, `:effort`, and trailing `-effort` (`-high`, `-low`,
/// `-medium`, `-xhigh`, `-max`, `-none`).
pub(crate) fn parse_model_and_effort(model_id: &str) -> (String, Option<String>) {
    let trimmed = model_id.trim();
    if let Some((base, effort)) = trimmed.split_once('#') {
        let eff = effort.trim();
        if !eff.is_empty() {
            return (base.trim().to_string(), Some(eff.to_string()));
        }
    }
    if let Some((base, effort)) = trimmed.rsplit_once(':')
        && mahcode_provider::model_registry::is_known_effort_suffix(effort)
    {
        return (base.trim().to_string(), Some(effort.trim().to_string()));
    }
    for suffix in &["-high", "-low", "-medium", "-xhigh", "-max", "-none"] {
        if let Some(base) = trimmed.strip_suffix(suffix) {
            let effort = suffix.trim_start_matches('-');
            return (base.to_string(), Some(effort.to_string()));
        }
    }
    (trimmed.to_string(), None)
}

/// Resolve the provider selected by an explicitly configured `provider/model`
/// identifier. ChatGPT subscription inference is opt-in through the
/// `chatgpt/` provider prefix and never changes the configured model list.
pub(crate) fn resolve_provider_for_model(state: &AppState, model_id: &str) -> Arc<dyn LlmProvider> {
    let base_id = crate::routes::strip_model_effort_suffix(model_id);
    if let Some(model) = state.discovered_model(model_id).or_else(|| state.discovered_model(base_id)) {
        let is_opencode = model.base_url.contains("opencode.ai")
            || base_id.starts_with("opencode")
            || model.headers.contains_key("x-opencode-session");
        let env_kilo_key = if base_id.starts_with("kilo/") && model.api_key.is_none() {
            mahcode_core::secrets::get("KILO_API_KEY")
                .or_else(|| mahcode_core::secrets::get("KILO_KEY"))
                .map(|k| k.trim().to_string())
                .filter(|k| !k.is_empty())
        } else {
            None
        };
        let key = model
            .api_key
            .as_deref()
            .filter(|k| !k.trim().is_empty())
            .or(env_kilo_key.as_deref())
            .unwrap_or(if is_opencode { "public" } else { "" });
        let mut config = OpenAiConfig::new(key)
            .with_base_url(model.base_url.clone())
            .with_request_header(
                "User-Agent",
                format!("mahcode/{}", env!("CARGO_PKG_VERSION")),
            );
        for (header_name, header_value) in &model.headers {
            config = config.with_request_header(header_name, header_value);
        }
        if model.base_url.contains("opencode.ai")
            || base_id.starts_with("opencode")
            || model.headers.contains_key("x-opencode-session")
        {
            config = config.with_opencode_compatibility();
        }
        return Arc::new(OpenAiProvider::new(config));
    }
    if base_id
        .split_once('/')
        .is_some_and(|(provider, slug)| provider == "chatgpt" && !slug.is_empty())
    {
        let config_dir = mahcode_provider::chatgpt_auth::default_config_dir();
        return Arc::new(ChatGptProvider::new(config_dir));
    }
    if let Some(provider) = state.provider.as_ref() {
        return Arc::clone(provider);
    }
    resolve_provider(state)
}
