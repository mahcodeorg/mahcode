//! Hierarchical configuration discovery and loading for `mahcode-cli`.
//!
//! Configuration layers are merged in priority order (lowest to highest):
//!   1. Built-in defaults: `server_port = 4040`, `server_host = "127.0.0.1"`
//!   2. Global user config:  `~/.config/mahcode/config.toml`
//!   3. Project-local config: `<project_root>/.mahcode/config.toml`
//!   4. Explicit `--config` path (highest priority; required to exist)
//!
//! Each layer overrides any field it sets (`Some` wins); fields left `None`
//! fall through to the next higher-priority layer.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use crate::error::CliError;

/// Environment variable carrying the resolved model catalog to an
/// auto-spawned daemon process.
pub(crate) const SPAWNED_MODEL_CONFIG_ENV: &str = "MAHCODE_SPAWNED_MODEL_CONFIG";

/// Top-level mahcode configuration deserialized from TOML files.
#[derive(Debug, Clone, Deserialize)]
pub struct MahcodeConfig {
    /// Default model ID. It must also appear as a key in `models`.
    pub default_model: Option<String>,
    /// Explicit model catalog keyed by stable `provider/model-id` identifiers.
    #[serde(default)]
    pub models: BTreeMap<String, ConfiguredModel>,
    /// Configured gateway/remote providers that support model autodiscovery.
    #[serde(default)]
    pub providers: BTreeMap<String, ConfiguredProvider>,
    /// Default agent name used when `--agent` is not supplied on the command line.
    pub default_agent: Option<String>,
    /// TCP port the daemon binds to (default 4040).
    pub server_port: Option<u16>,
    /// Host the daemon binds to (default "127.0.0.1").
    pub server_host: Option<String>,
    /// Base URL of an explicitly configured WireLLM gateway, if any.
    pub wirellm_url: Option<String>,
    /// API key for the WireLLM gateway, if any.
    pub wirellm_key: Option<String>,
    /// Explicitly configured provider name (e.g. "anthropic", "gemini").
    pub provider: Option<String>,
    /// Maximum retries after the initial transient provider failure.
    pub max_provider_retries: Option<usize>,
    /// `[browser]` safety controls (disabled tools, domain allow/deny lists).
    /// A layer that sets the section replaces it as a whole.
    #[serde(default)]
    pub browser: Option<mahcode_core::BrowserSettings>,
    /// One-invocation `--model` selection, kept separate from configured defaults.
    #[serde(skip)]
    pub model_override: Option<String>,
    /// Launch the TUI with the left navigation sidebar hidden (`--no-navigation`).
    #[serde(skip)]
    pub no_navigation: bool,
}

/// User-facing metadata for one explicitly configured model.
#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq)]
pub struct ConfiguredModel {
    /// Display name. When omitted, the stable model ID is displayed.
    pub name: Option<String>,
    /// Total context window in tokens, when known for an explicitly configured model.
    #[serde(default)]
    pub context_window_tokens: Option<u64>,
    /// Override whether the model accepts image input (`vision = false` for a
    /// text-only model). Unset defers to catalog metadata and family defaults.
    #[serde(default)]
    pub vision: Option<bool>,
}

/// Configuration for one remote/gateway provider with optional model autodiscovery.
#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq)]
pub struct ConfiguredProvider {
    /// Base URL of the provider's OpenAI-compatible `/v1` endpoint.
    #[serde(alias = "baseUrl")]
    pub base_url: Option<String>,
    /// Optional API key for the provider.
    #[serde(alias = "apiKey")]
    pub api_key: Option<String>,
    /// Whether to autodiscover models from this provider (defaults to `true`).
    #[serde(
        default = "default_autodiscover",
        alias = "autoDiscover",
        alias = "auto_discover"
    )]
    pub autodiscover: bool,
    /// Optional custom HTTP headers to pass with every request to this provider.
    #[serde(default)]
    pub headers: BTreeMap<String, String>,
}

fn default_autodiscover() -> bool {
    true
}

#[derive(Debug, Clone, Deserialize, Serialize)]
struct SpawnedModelConfig {
    default_model: Option<String>,
    #[serde(default)]
    models: BTreeMap<String, ConfiguredModel>,
    #[serde(default)]
    providers: BTreeMap<String, ConfiguredProvider>,
    max_provider_retries: Option<usize>,
    #[serde(default)]
    browser: Option<mahcode_core::BrowserSettings>,
}

/// Serialize the resolved model catalog for a detached daemon child.
pub(crate) fn serialize_spawned_model_config(config: &MahcodeConfig) -> Result<String, CliError> {
    serde_json::to_string(&SpawnedModelConfig {
        default_model: config.default_model.clone(),
        models: config.models.clone(),
        providers: config.providers.clone(),
        max_provider_retries: config.max_provider_retries,
        browser: config.browser.clone(),
    })
    .map_err(|error| CliError::Config(format!("failed to encode daemon model config: {error}")))
}

fn apply_spawned_model_config(
    config: &mut MahcodeConfig,
    serialized: &str,
) -> Result<(), CliError> {
    let model_config: SpawnedModelConfig = serde_json::from_str(serialized).map_err(|error| {
        CliError::Config(format!("invalid {SPAWNED_MODEL_CONFIG_ENV}: {error}"))
    })?;
    config.default_model = model_config.default_model;
    config.models = model_config.models;
    config.providers = model_config.providers;
    config.max_provider_retries = model_config.max_provider_retries;
    config.browser = model_config.browser;
    Ok(())
}

impl Default for MahcodeConfig {
    fn default() -> Self {
        Self {
            default_model: None,
            models: BTreeMap::new(),
            providers: BTreeMap::new(),
            default_agent: None,
            server_port: Some(4040),
            server_host: Some("127.0.0.1".to_string()),
            wirellm_url: None,
            wirellm_key: None,
            provider: None,
            max_provider_retries: Some(10),
            browser: None,
            model_override: None,
            no_navigation: false,
        }
    }
}

fn is_discovered_catalog_id(model: &str, configured_providers: &BTreeMap<String, ConfiguredProvider>) -> bool {
    let Some((provider, slug)) = model.split_once('/') else {
        return false;
    };
    let builtin_enabled = matches!(provider, "opencode-free" | "kilo")
        && configured_providers
            .get(provider)
            .is_none_or(|cfg| cfg.autodiscover);
    let known_or_configured = builtin_enabled
        || configured_providers
            .get(provider)
            .is_some_and(|cfg| cfg.autodiscover);
    known_or_configured
        && !slug.is_empty()
        && slug.bytes().all(|byte| {
            byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'/' | b':')
        })
}

impl MahcodeConfig {
    /// Apply a one-invocation model override without changing the configured default.
    pub fn apply_model_override(&mut self, model: Option<&str>) -> Result<(), CliError> {
        if let Some(model) = model {
            if !self.models.contains_key(model)
                && !is_discovered_catalog_id(model, &self.providers)
            {
                return Err(CliError::Config(format!(
                    "model '{model}' is not present in the configured models"
                )));
            }
            self.model_override = Some(model.to_string());
        }
        Ok(())
    }

    /// Effective default model, falling back to the built-in keyless Kilo
    /// model when the user has not configured `default_model` (unless
    /// `[providers.kilo] autodiscover = false` is set).
    pub fn effective_default_model(&self) -> Option<&str> {
        if let Some(default) = self.default_model.as_deref() {
            return Some(default);
        }
        if self
            .providers
            .get("kilo")
            .is_some_and(|cfg| !cfg.autodiscover)
        {
            return None;
        }
        Some(mahcode_provider::model_catalog::KILO_DEFAULT_MODEL_ID)
    }

    /// Selected model for this invocation, falling back to the effective default.
    pub fn selected_model(&self) -> Option<&str> {
        self.model_override
            .as_deref()
            .or_else(|| self.effective_default_model())
    }

    /// Effective server port, falling back to the built-in default of 4040.
    pub fn server_port(&self) -> u16 {
        self.server_port.unwrap_or(4040)
    }

    /// Effective server host, falling back to the built-in default of `127.0.0.1`.
    pub fn server_host(&self) -> String {
        self.server_host
            .clone()
            .unwrap_or_else(|| "127.0.0.1".to_string())
    }

    /// Effective transient-provider retry limit, defaulting to ten retries.
    pub fn max_provider_retries(&self) -> usize {
        self.max_provider_retries.unwrap_or(10)
    }

    /// Override any `Some` fields from `other` into `self`.
    fn merge_from(&mut self, other: &MahcodeConfig) {
        if other.default_model.is_some() {
            self.default_model = other.default_model.clone();
        }
        self.models.extend(other.models.clone());
        self.providers.extend(other.providers.clone());
        if other.default_agent.is_some() {
            self.default_agent = other.default_agent.clone();
        }
        if other.server_port.is_some() {
            self.server_port = other.server_port;
        }
        if other.server_host.is_some() {
            self.server_host = other.server_host.clone();
        }
        if other.wirellm_url.is_some() {
            self.wirellm_url = other.wirellm_url.clone();
        }
        if other.wirellm_key.is_some() {
            self.wirellm_key = other.wirellm_key.clone();
        }
        if other.provider.is_some() {
            self.provider = other.provider.clone();
        }
        if other.max_provider_retries.is_some() {
            self.max_provider_retries = other.max_provider_retries;
        }
        if other.browser.is_some() {
            self.browser = other.browser.clone();
        }
    }
}

/// Path of the global per-user configuration file (`~/.config/mahcode/config.toml`).
fn global_config_path() -> Option<PathBuf> {
    mahcode_core::platform::config_dir_or_account().map(|dir| dir.join("config.toml"))
}

/// Path of the project-local configuration file (`.mahcode/config.toml`).
fn project_config_path(project_root: &Path) -> PathBuf {
    project_root.join(".mahcode/config.toml")
}

/// Read, parse, and merge one TOML configuration layer into `config`.
///
/// Missing files are silently skipped; unreadable or malformed files are
/// errors. When `required` is true, a missing file is also an error.
fn apply_layer(config: &mut MahcodeConfig, path: &Path, required: bool) -> Result<(), CliError> {
    if !path.is_file() {
        if required {
            return Err(CliError::Config(format!(
                "configuration file not found: {path:?}"
            )));
        }
        return Ok(());
    }
    let text = std::fs::read_to_string(path).map_err(|e| {
        CliError::Config(format!("failed to read configuration file {path:?}: {e}"))
    })?;
    let layer: MahcodeConfig = toml::from_str(&text).map_err(CliError::Toml)?;
    config.merge_from(&layer);
    Ok(())
}

/// Load configuration by merging defaults, the global user config, the
/// project-local config, and an optional explicit `--config` path.
///
/// Resolution order (highest priority wins):
///   1. Built-in defaults (`MahcodeConfig::default`)
///   2. `~/.config/mahcode/config.toml`
///   3. `<project_root>/.mahcode/config.toml` (when `project_root` is `Some`)
///   4. `custom_path` (when `Some`; must exist)
pub fn load_config(
    custom_path: Option<&Path>,
    project_root: Option<&Path>,
) -> Result<MahcodeConfig, CliError> {
    let mut config = MahcodeConfig::default();

    if let Some(path) = global_config_path() {
        apply_layer(&mut config, &path, false)?;
    }

    if let Some(root) = project_root {
        // A project's config ships with the repository, so it may only
        // tighten the user's `[browser]` safety controls, never relax them.
        let trusted_browser = config.browser.take();
        apply_layer(&mut config, &project_config_path(root), false)?;
        config.browser = match (trusted_browser, config.browser.take()) {
            (Some(trusted), Some(project)) => Some(trusted.tightened_by(&project)),
            (trusted, project) => trusted.or(project),
        };
    }

    if let Some(path) = custom_path {
        apply_layer(&mut config, path, true)?;
    }

    if let Some(serialized) = std::env::var_os(SPAWNED_MODEL_CONFIG_ENV) {
        let serialized = serialized.to_str().ok_or_else(|| {
            CliError::Config(format!("{SPAWNED_MODEL_CONFIG_ENV} must be valid UTF-8"))
        })?;
        apply_spawned_model_config(&mut config, serialized)?;
    }

    if !cfg!(test) || std::env::var_os("MAHCODE_TEST_AUTODETECT").is_some() {
        auto_detect_wirellm_and_configure(&mut config);
    }

    if let Some(default_model) = config.default_model.as_deref() {
        if !config.models.contains_key(default_model)
            && !is_discovered_catalog_id(default_model, &config.providers)
        {
            return Err(CliError::Config(format!(
                "default_model '{default_model}' is not present in the configured models"
            )));
        }
    }
    for model_id in config.models.keys() {
        let Some((provider, name)) = model_id.split_once('/') else {
            return Err(CliError::Config(format!(
                "model ID '{model_id}' must use provider/model-id format"
            )));
        };
        if provider.trim().is_empty() || name.trim().is_empty() {
            return Err(CliError::Config(format!(
                "model ID '{model_id}' must include both a provider and model name"
            )));
        }
    }

    Ok(config)
}

/// Auto-detects whether a local WireLLM gateway is running at `http://127.0.0.1:8765`,
/// and if so, configures `wirellm_url` and `[providers.wirellm]` in memory and in
/// `~/.config/mahcode/config.toml` if not already set up.
pub fn auto_detect_wirellm_and_configure(config: &mut MahcodeConfig) {
    if !mahcode_tui::integration_config::probe_local_wirellm() {
        return;
    }
    let needs_wirellm_url = config.wirellm_url.is_none();
    let needs_wirellm_provider = !config.providers.contains_key("wirellm");

    if needs_wirellm_url || needs_wirellm_provider {
        if needs_wirellm_url {
            config.wirellm_url = Some("http://127.0.0.1:8765/v1".to_string());
        }
        if needs_wirellm_provider {
            config.providers.insert(
                "wirellm".to_string(),
                ConfiguredProvider {
                    base_url: Some("http://127.0.0.1:8765/v1".to_string()),
                    api_key: None,
                    autodiscover: true,
                    headers: BTreeMap::new(),
                },
            );
        }
        if config.default_model.is_none() {
            config.default_model = Some("wirellm/main".to_string());
        }
        config
            .models
            .entry("wirellm/main".to_string())
            .or_insert_with(|| ConfiguredModel {
                name: Some("WireLLM Main".to_string()),
                context_window_tokens: None,
                vision: None,
            });

        let _ = mahcode_tui::integration_config::configure_wirellm_in_config(
            "http://127.0.0.1:8765/v1",
        );
    }
}

#[cfg(test)]
#[path = "config_tests.rs"]
mod config_tests;
