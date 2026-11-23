//! Persistent on-disk model catalog cache and hourly background refresh.
//!
//! On startup, the daemon immediately restores cached models from
//! `model_catalog_cache.json` if present, ensuring instant startup and offline
//! availability. When discovery succeeds (startup background run, hourly
//! interval, or manual `/refresh-models`), the cache is updated.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, RwLock};
use std::time::Duration;

use mahcode_provider::DiscoveredModel;
use serde::Deserialize;

#[derive(Clone, Debug, Default, Deserialize)]
pub struct ConfiguredGatewayProvider {
    #[serde(alias = "baseUrl")]
    pub base_url: Option<String>,
    #[serde(alias = "apiKey")]
    pub api_key: Option<String>,
    #[serde(
        default = "default_autodiscover",
        alias = "autoDiscover",
        alias = "auto_discover"
    )]
    pub autodiscover: bool,
    #[serde(default)]
    pub headers: BTreeMap<String, String>,
}

fn default_autodiscover() -> bool {
    true
}

#[derive(Default, Deserialize)]
struct GatewayConfigFile {
    wirellm_url: Option<String>,
    wirellm_key: Option<String>,
    #[serde(default)]
    providers: BTreeMap<String, ConfiguredGatewayProvider>,
}

/// Discovers models from `[providers.<name>]` entries configured in `~/.config/mahcode/config.toml`.
pub async fn discover_configured_gateway_models() -> BTreeMap<String, DiscoveredModel> {
    let Some(home) = std::env::home_dir() else {
        return BTreeMap::new();
    };
    discover_configured_gateway_models_from_path(&home.join(".config/mahcode/config.toml")).await
}

/// Discovers models from `[providers.<name>]` entries in a specific TOML config file.
pub async fn discover_configured_gateway_models_from_path(
    config_path: &Path,
) -> BTreeMap<String, DiscoveredModel> {
    let Ok(text) = fs::read_to_string(config_path) else {
        return BTreeMap::new();
    };
    let Ok(parsed) = toml::from_str::<GatewayConfigFile>(&text) else {
        return BTreeMap::new();
    };

    let mut discovered = BTreeMap::new();
    for (provider_name, cfg) in &parsed.providers {
        if !cfg.autodiscover {
            continue;
        }
        let Some(base_url) = cfg
            .base_url
            .as_deref()
            .or(parsed.wirellm_url.as_deref())
            .map(str::trim)
            .filter(|u| !u.is_empty())
        else {
            continue;
        };
        let mut api_key = cfg
            .api_key
            .as_deref()
            .or(parsed.wirellm_key.as_deref())
            .map(str::trim)
            .filter(|k| !k.is_empty())
            .map(|k| {
                if let Some(var) = k.strip_prefix('$') {
                    mahcode_core::secrets::get(var).unwrap_or_default()
                } else if let Some(var) = k.strip_prefix("env:") {
                    mahcode_core::secrets::get(var).unwrap_or_default()
                } else {
                    k.to_string()
                }
            })
            .filter(|k| !k.is_empty());

        if api_key.is_none() {
            // Check generic environment variable conventions:
            // e.g. <PROVIDER>_API_KEY or <PROVIDER>_KEY
            let env_prefix = provider_name.replace('-', "_").to_ascii_uppercase();
            // Resolved once at startup (`<NAME>_API_KEY_FILE` wins over env).
            api_key = mahcode_core::secrets::get(&format!("{env_prefix}_API_KEY"))
                .or_else(|| mahcode_core::secrets::get(&format!("{env_prefix}_KEY")))
                .map(|k| k.trim().to_string())
                .filter(|k| !k.is_empty());
        }
        if let Ok(models) =
            mahcode_provider::discover_gateway_provider_models(provider_name, base_url, api_key.as_deref(), Some(&cfg.headers))
                .await
        {
            for model in models {
                discovered.insert(model.id.clone(), model);
            }
        }
    }

    if !parsed.providers.contains_key("wirellm") {
        let wire_url = parsed.wirellm_url.as_deref().unwrap_or("http://127.0.0.1:8765/v1");
        if let Ok(models) = mahcode_provider::discover_gateway_provider_models(
            "wirellm",
            wire_url,
            parsed.wirellm_key.as_deref(),
            None,
        )
        .await
        {
            for model in models {
                discovered.insert(model.id.clone(), model);
            }
        }
    }

    discovered
}

/// Returns the default path for the persistent model catalog cache.
pub fn model_catalog_cache_path() -> PathBuf {
    crate::daemon::default_data_dir().join("model_catalog_cache.json")
}

/// Reads cached models from the JSON cache file at `path`.
///
/// Returns `Some(map)` if the cache file exists, is valid JSON, and is non-empty;
/// otherwise returns `None`.
pub fn load_cached_models(path: &Path) -> Option<BTreeMap<String, DiscoveredModel>> {
    let content = match fs::read_to_string(path) {
        Ok(c) => c,
        Err(_) => return None,
    };

    match serde_json::from_str::<BTreeMap<String, DiscoveredModel>>(&content) {
        Ok(mut models) => {
            let agy_installed = crate::antigravity_discovery::is_antigravity_installed();
            let claude_installed = crate::claude_code_discovery::is_claude_code_installed();
            let codex_installed = crate::codex_discovery::is_codex_installed();
            models.retain(|id, model| {
                if id.starts_with("antigravity/") {
                    return agy_installed;
                }
                if id.starts_with("claude-code/") {
                    return claude_installed;
                }
                if id.starts_with("codex/") {
                    return codex_installed;
                }
                !model.base_url.starts_with("cli://")
                    && !id.starts_with("opencode/")
            });
            if models.is_empty() {
                None
            } else {
                Some(models)
            }
        }
        Err(e) => {
            tracing::warn!(error = %e, path = %path.display(), "corrupted model catalog cache; ignoring");
            None
        }
    }
}

/// Persists discovered models to the JSON cache file at `path`.
pub fn persist_cached_models(
    path: &Path,
    models: &BTreeMap<String, DiscoveredModel>,
) -> Result<(), std::io::Error> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let json = serde_json::to_string_pretty(models)
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
    // Write to a temporary sibling file and rename to achieve atomic updates.
    let temp_path = path.with_extension("tmp");
    fs::write(&temp_path, json.as_bytes())?;
    fs::rename(&temp_path, path)?;
    Ok(())
}

/// Discovers chat models from configured gateway providers and local external engines.
pub async fn run_discovery() -> BTreeMap<String, DiscoveredModel> {
    let mut discovered = discover_configured_gateway_models().await;
    if let Some(agy_path) = crate::antigravity_discovery::find_agy_binary() {
        for model in crate::antigravity_discovery::discover_antigravity_models(&agy_path).await {
            discovered.insert(model.id.clone(), model);
        }
    }
    if let Some(claude_path) = crate::dispatch_external::find_claude_binary() {
        let models = match crate::claude_code_models_probe::probe_claude_models(&claude_path).await {
            Some(entries) => crate::claude_code_discovery::claude_code_models_from(&entries),
            None => crate::claude_code_discovery::claude_code_models(),
        };
        for model in models {
            discovered.insert(model.id.clone(), model);
        }
    }
    if crate::codex_discovery::is_codex_installed() {
        for model in crate::codex_discovery::codex_models() {
            discovered.insert(model.id.clone(), model);
        }
    }
    discovered
}

/// Spawns an hourly background task that refreshes discovered models and persists them.
pub fn spawn_hourly_model_refresh(
    discovered_models: Arc<RwLock<BTreeMap<String, DiscoveredModel>>>,
    cache_path: PathBuf,
) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        let mut interval = tokio::time::interval(Duration::from_secs(3600));
        interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        // Skip the immediate initial tick since startup discovery runs separately.
        interval.tick().await;

        loop {
            interval.tick().await;
            tracing::info!("running hourly model catalog auto-refresh");
            let fresh = run_discovery().await;
            if !fresh.is_empty() {
                if let Ok(mut map) = discovered_models.write() {
                    *map = fresh;
                    if let Err(e) = persist_cached_models(&cache_path, &map) {
                        tracing::warn!(error = %e, "failed to persist hourly model catalog cache");
                    } else {
                        tracing::info!(count = map.len(), "persisted hourly model catalog cache");
                    }
                }
            }
        }
    })
}

#[cfg(test)]
#[path = "model_cache_tests.rs"]
mod model_cache_tests;
