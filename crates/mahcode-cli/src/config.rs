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

use serde::Deserialize;
use std::path::{Path, PathBuf};

use crate::error::CliError;

/// Top-level mahcode configuration deserialized from TOML files.
#[derive(Debug, Clone, Deserialize)]
pub struct MahcodeConfig {
    /// Default LLM model used when `--model` is not supplied on the command line.
    pub default_model: Option<String>,
    /// Default agent name used when `--agent` is not supplied on the command line.
    pub default_agent: Option<String>,
    /// TCP port the daemon binds to (default 4040).
    pub server_port: Option<u16>,
    /// Host the daemon binds to (default "127.0.0.1").
    pub server_host: Option<String>,
    /// Base URL of the WireLLM gateway, if any.
    pub wirellm_url: Option<String>,
    /// API key for the WireLLM gateway, if any.
    pub wirellm_key: Option<String>,
    /// Explicitly configured provider name (e.g. "anthropic", "gemini").
    pub provider: Option<String>,
}

impl Default for MahcodeConfig {
    fn default() -> Self {
        Self {
            default_model: Some("wirellm/main".to_string()),
            default_agent: None,
            server_port: Some(4040),
            server_host: Some("127.0.0.1".to_string()),
            wirellm_url: Some("http://127.0.0.1:8765/v1".to_string()),
            wirellm_key: None,
            provider: None,
        }
    }
}

impl MahcodeConfig {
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

    /// Override any `Some` fields from `other` into `self`.
    fn merge_from(&mut self, other: &MahcodeConfig) {
        if other.default_model.is_some() {
            self.default_model = other.default_model.clone();
        }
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
    }
}

/// Path of the global per-user configuration file (`~/.config/mahcode/config.toml`).
fn global_config_path() -> Option<PathBuf> {
    std::env::home_dir().map(|home| home.join(".config/mahcode/config.toml"))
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
        apply_layer(&mut config, &project_config_path(root), false)?;
    }

    if let Some(path) = custom_path {
        apply_layer(&mut config, path, true)?;
    }

    Ok(config)
}

#[cfg(test)]
#[path = "config_tests.rs"]
mod config_tests;
