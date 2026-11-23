//! Model catalog entries for the local Codex CLI (`codex`).
//!
//! The CLI keeps the account's model list in `$CODEX_HOME/models_cache.json`
//! (default `~/.codex`); every model it lists as visible becomes a
//! `codex/<slug>` entry with its reasoning efforts. `codex/default` keeps the
//! model configured in Codex's own `config.toml`. Reasoning effort is passed
//! through `-c model_reasoning_effort=…` (see
//! [`crate::external_turn::engine_model_args`]).

use std::collections::BTreeMap;
use std::path::PathBuf;

use mahcode_provider::DiscoveredModel;
use serde_json::Value;

/// Locates the `codex` CLI binary if installed.
pub fn find_codex_binary() -> Option<PathBuf> {
    if let Ok(path) = std::env::var("MAHCODE_CODEX_BIN") {
        let p = PathBuf::from(path);
        if p.is_file() {
            return Some(p);
        }
    }
    if let Ok(path) = std::env::var("PATH") {
        for dir in std::env::split_paths(&path) {
            let candidate = dir.join("codex");
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    if let Some(home) = std::env::home_dir() {
        let candidate = home.join(".local/bin/codex");
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    ["/usr/local/bin/codex", "/opt/homebrew/bin/codex"]
        .into_iter()
        .map(PathBuf::from)
        .find(|candidate| candidate.is_file())
}

/// Returns true if the `codex` CLI is installed.
pub fn is_codex_installed() -> bool {
    find_codex_binary().is_some()
}

pub(crate) fn codex_home() -> Option<PathBuf> {
    std::env::var_os("CODEX_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::home_dir().map(|home| home.join(".codex")))
}

fn entry(slug: &str, name: String, context_window_tokens: Option<u64>, reasoning_efforts: Vec<String>) -> DiscoveredModel {
    DiscoveredModel {
        id: format!("codex/{slug}"),
        name,
        base_url: "cli://codex".to_string(),
        api_key: None,
        headers: BTreeMap::new(),
        context_window_tokens,
        reasoning: !reasoning_efforts.is_empty(),
        reasoning_efforts,
        vision: None,
    }
}

/// Catalog entries from the contents of Codex's `models_cache.json`: the
/// `default` alias first, then every model with `visibility: "list"`.
pub fn models_from_cache(json: &str) -> Vec<DiscoveredModel> {
    let mut models = vec![entry("default", "Codex (Default)".to_string(), None, Vec::new())];
    let Ok(cache) = serde_json::from_str::<Value>(json) else {
        return models;
    };
    let listed = cache.get("models").and_then(Value::as_array).into_iter().flatten();
    for model in listed.filter(|m| m.get("visibility").and_then(Value::as_str) == Some("list")) {
        let Some(slug) = model.get("slug").and_then(Value::as_str).filter(|s| !s.is_empty()) else {
            continue;
        };
        let display = model.get("display_name").and_then(Value::as_str).unwrap_or(slug);
        let efforts = model
            .get("supported_reasoning_levels")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|level| level.get("effort").and_then(Value::as_str).map(str::to_string))
            .collect();
        let context = model.get("context_window").and_then(Value::as_u64);
        models.push(entry(slug, format!("Codex · {display}"), context, efforts));
    }
    models
}

/// Catalog entries routed to the Codex engine (`codex/<slug>`).
pub fn codex_models() -> Vec<DiscoveredModel> {
    let cache = codex_home()
        .and_then(|home| std::fs::read_to_string(home.join("models_cache.json")).ok())
        .unwrap_or_default();
    models_from_cache(&cache)
}

#[cfg(test)]
#[path = "codex_discovery_tests.rs"]
mod codex_discovery_tests;
