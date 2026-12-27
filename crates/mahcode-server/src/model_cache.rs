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
    #[serde(default)]
    models: BTreeMap<String, crate::routes::ConfiguredModel>,
}

/// Synthesizes endpoint metadata for `[models]` entries whose provider is
/// declared in `[providers]`.
///
/// An explicit `[models]` entry carries display metadata only (name, context
/// window, vision) — never a base URL or API key. When its provider sets
/// `autoDiscover = false`, nothing else ever supplies an endpoint, so
/// `AppState::discovered_model` returns `None` and dispatch silently falls back
/// to the WireLLM default gateway, which then rejects the model id as unknown.
/// Binding each configured model to its declared provider fixes that.
fn synthesized_configured_models(parsed: &GatewayConfigFile) -> BTreeMap<String, DiscoveredModel> {
    let mut models = BTreeMap::new();
    for (id, entry) in &parsed.models {
        let Some((provider_name, slug)) = id.split_once('/') else {
            continue;
        };
        if slug.trim().is_empty() {
            continue;
        }
        let Some(cfg) = parsed.providers.get(provider_name) else {
            continue;
        };
        let Some(base_url) = cfg
            .base_url
            .as_deref()
            .map(str::trim)
            .filter(|url| !url.is_empty())
        else {
            continue;
        };
        models.insert(
            id.clone(),
            DiscoveredModel {
                id: id.clone(),
                name: entry.name.clone().unwrap_or_else(|| id.clone()),
                base_url: base_url.trim_end_matches('/').to_string(),
                api_key: resolve_provider_api_key(
                    provider_name,
                    cfg,
                    parsed.wirellm_key.as_deref(),
                ),
                headers: cfg.headers.clone(),
                context_window_tokens: entry.context_window_tokens,
                reasoning: false,
                reasoning_efforts: Vec::new(),
                vision: entry.vision,
            },
        );
    }
    models
}

/// Synthesizes endpoint metadata for configured `[models]` entries from a
/// specific TOML config file.
pub fn synthesized_configured_models_from_path(
    config_path: &Path,
) -> BTreeMap<String, DiscoveredModel> {
    let parsed = fs::read_to_string(config_path)
        .ok()
        .and_then(|text| toml::from_str::<GatewayConfigFile>(&text).ok())
        .unwrap_or_default();
    synthesized_configured_models(&parsed)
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
    let parsed = fs::read_to_string(config_path)
        .ok()
        .and_then(|text| toml::from_str::<GatewayConfigFile>(&text).ok())
        .unwrap_or_default();

    // Configured `[models]` entries first: real discovery below overwrites any
    // of the same id with richer provider metadata.
    let mut discovered = synthesized_configured_models(&parsed);
    for (provider_name, cfg) in &parsed.providers {
        if !cfg.autodiscover {
            continue;
        }
        let default_base = if provider_name == "kilo" {
            Some(mahcode_provider::model_catalog::KILO_GATEWAY_BASE_URL)
        } else {
            parsed.wirellm_url.as_deref()
        };
        let Some(base_url) = cfg
            .base_url
            .as_deref()
            .or(default_base)
            .map(str::trim)
            .filter(|u| !u.is_empty())
        else {
            continue;
        };
        let api_key = resolve_provider_api_key(provider_name, cfg, parsed.wirellm_key.as_deref());
        if provider_name == "kilo" {
            for model in mahcode_provider::model_catalog::builtin_kilo_models(
                api_key.as_deref(),
                Some(&cfg.headers),
            ) {
                discovered.insert(model.id.clone(), model);
            }
        }
        if let Ok(models) = mahcode_provider::discover_gateway_provider_models(
            provider_name,
            base_url,
            api_key.as_deref(),
            Some(&cfg.headers),
        )
        .await
        {
            for model in models {
                discovered.insert(model.id.clone(), model);
            }
        }
    }

    if !parsed.providers.contains_key("kilo") {
        let kilo_key = resolve_env_provider_key("kilo");
        for model in
            mahcode_provider::model_catalog::builtin_kilo_models(kilo_key.as_deref(), None)
        {
            discovered.insert(model.id.clone(), model);
        }
        if let Ok(models) = mahcode_provider::discover_gateway_provider_models(
            "kilo",
            mahcode_provider::model_catalog::KILO_GATEWAY_BASE_URL,
            kilo_key.as_deref(),
            None,
        )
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

fn resolve_env_provider_key(provider_name: &str) -> Option<String> {
    let env_prefix = provider_name.replace('-', "_").to_ascii_uppercase();
    mahcode_core::secrets::get(&format!("{env_prefix}_API_KEY"))
        .or_else(|| mahcode_core::secrets::get(&format!("{env_prefix}_KEY")))
        .map(|k| k.trim().to_string())
        .filter(|k| !k.is_empty())
}

fn resolve_provider_api_key(
    provider_name: &str,
    cfg: &ConfiguredGatewayProvider,
    wirellm_key: Option<&str>,
) -> Option<String> {
    let mut api_key = cfg
        .api_key
        .as_deref()
        .or(if provider_name == "kilo" {
            None
        } else {
            wirellm_key
        })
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
        api_key = resolve_env_provider_key(provider_name);
    }
    api_key
}

/// Seeds built-in keyless Kilo models into `models` synchronously at daemon
/// startup (unless `[providers.kilo] autodiscover = false` is configured).
pub fn seed_builtin_kilo_models(models: &mut BTreeMap<String, DiscoveredModel>) {
    let parsed = std::env::home_dir()
        .and_then(|home| fs::read_to_string(home.join(".config/mahcode/config.toml")).ok())
        .and_then(|text| toml::from_str::<GatewayConfigFile>(&text).ok())
        .unwrap_or_default();
    if let Some(cfg) = parsed.providers.get("kilo") {
        if !cfg.autodiscover {
            return;
        }
        let api_key = resolve_provider_api_key("kilo", cfg, None);
        for model in mahcode_provider::model_catalog::builtin_kilo_models(
            api_key.as_deref(),
            Some(&cfg.headers),
        ) {
            models.entry(model.id.clone()).or_insert(model);
        }
        return;
    }
    let kilo_key = resolve_env_provider_key("kilo");
    for model in mahcode_provider::model_catalog::builtin_kilo_models(kilo_key.as_deref(), None) {
        models.entry(model.id.clone()).or_insert(model);
    }
}

/// Seeds endpoint metadata for configured `[models]` entries at daemon startup.
///
/// Runs synchronously (unlike gateway discovery) so a configured model bound to
/// an `autoDiscover = false` provider resolves correctly on the very first turn,
/// even offline. Configured entries are authoritative, so they overwrite any
/// cached copy of the same id.
pub fn seed_synthesized_configured_models(models: &mut BTreeMap<String, DiscoveredModel>) {
    let Some(home) = std::env::home_dir() else {
        return;
    };
    for (id, model) in synthesized_configured_models_from_path(&home.join(".config/mahcode/config.toml")) {
        models.insert(id, model);
    }
}

/// Returns the default path for the persistent model catalog cache.
pub fn model_catalog_cache_path() -> PathBuf {
    crate::daemon::default_data_dir().join("model_catalog_cache.json")
}

/// Filters cached models using explicit engine-availability flags.
pub fn filter_cached_models_with(
    mut models: BTreeMap<String, DiscoveredModel>,
    agy_installed: bool,
    claude_installed: bool,
    codex_installed: bool,
) -> Option<BTreeMap<String, DiscoveredModel>> {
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
        !model.base_url.starts_with("cli://") && !id.starts_with("opencode/")
    });
    if models.is_empty() {
        None
    } else {
        Some(models)
    }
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
        Ok(models) => filter_cached_models_with(
            models,
            crate::antigravity_discovery::is_antigravity_installed(),
            crate::claude_code_discovery::is_claude_code_installed(),
            crate::codex_discovery::is_codex_installed(),
        ),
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
    for engine in ["antigravity", "claude-code", "codex"] {
        for model in discover_engine_models(engine).await {
            discovered.insert(model.id.clone(), model);
        }
    }
    discovered
}

/// The models of one CLI engine (`claude-code`, `codex` or `antigravity`);
/// none when it is not installed.
async fn discover_engine_models(engine: &str) -> Vec<DiscoveredModel> {
    match engine {
        "antigravity" => match crate::antigravity_discovery::find_agy_binary() {
            Some(path) => crate::antigravity_discovery::discover_antigravity_models(&path).await,
            None => Vec::new(),
        },
        "claude-code" => match crate::dispatch_external::find_claude_binary() {
            Some(path) => match crate::claude_code_models_probe::probe_claude_models(&path).await {
                Some(entries) => crate::claude_code_discovery::claude_code_models_from(&entries),
                None => crate::claude_code_discovery::claude_code_models(),
            },
            None => Vec::new(),
        },
        "codex" if crate::codex_discovery::is_codex_installed() => {
            crate::codex_discovery::codex_models()
        }
        _ => Vec::new(),
    }
}

/// `current` with the entries of `engine` replaced by `models`.
pub(crate) fn with_engine_models(
    current: &BTreeMap<String, DiscoveredModel>,
    engine: &str,
    models: Vec<DiscoveredModel>,
) -> BTreeMap<String, DiscoveredModel> {
    let prefix = format!("{engine}/");
    let mut next = current.clone();
    next.retain(|id, _| !id.starts_with(&prefix));
    next.extend(models.into_iter().map(|model| (model.id.clone(), model)));
    next
}

/// List one engine's models again, after it was signed in or installed.
pub(crate) async fn refresh_engine_models(
    discovered_models: &RwLock<BTreeMap<String, DiscoveredModel>>,
    engine: &str,
) {
    let models = discover_engine_models(engine).await;
    if models.is_empty() {
        return;
    }
    let fresh = {
        let current = discovered_models
            .read()
            .expect("discovered model catalog lock poisoned");
        with_engine_models(&current, engine, models)
    };
    apply_and_persist_discovered_models(discovered_models, &model_catalog_cache_path(), fresh);
}

/// Merges freshly discovered models with previously cached entries.
///
/// When Antigravity is installed (`fresh` contains `antigravity/default`) but
/// `agy models` timed out or failed (so `fresh` has no concrete `antigravity/*`
/// models beyond `antigravity/default`), previously cached `antigravity/*`
/// entries are preserved instead of wiping out the user's Antigravity model
/// catalog until the next refresh.
pub fn merge_discovered_models(
    existing: &BTreeMap<String, DiscoveredModel>,
    mut fresh: BTreeMap<String, DiscoveredModel>,
) -> BTreeMap<String, DiscoveredModel> {
    let has_agy_default = fresh.contains_key("antigravity/default");
    let has_concrete_agy = fresh
        .keys()
        .any(|id| id.starts_with("antigravity/") && id != "antigravity/default");
    if has_agy_default && !has_concrete_agy {
        let mut preserved = 0usize;
        for (id, model) in existing {
            if id.starts_with("antigravity/") && id != "antigravity/default" {
                fresh.entry(id.clone()).or_insert_with(|| {
                    preserved += 1;
                    model.clone()
                });
            }
        }
        if preserved > 0 {
            tracing::warn!(
                preserved,
                "agy models discovery degraded; preserved cached Antigravity models"
            );
        }
    }
    fresh
}

/// Applies `fresh` discovery results to `discovered_models`, preserving cached
/// entries for degraded probes, and persists the merged snapshot to `cache_path`.
/// Returns `None` when `fresh` is empty (leaving the existing catalog untouched).
pub fn apply_and_persist_discovered_models(
    discovered_models: &RwLock<BTreeMap<String, DiscoveredModel>>,
    cache_path: &Path,
    fresh: BTreeMap<String, DiscoveredModel>,
) -> Option<usize> {
    if fresh.is_empty() {
        return None;
    }
    Some(replace_and_persist_discovered_models(
        discovered_models,
        cache_path,
        fresh,
    ))
}

/// Replaces `discovered_models` with `merge_discovered_models(existing, fresh)`
/// (even when `fresh` is empty, for explicit refresh endpoints) and persists
/// the resulting catalog to `cache_path`.
pub fn replace_and_persist_discovered_models(
    discovered_models: &RwLock<BTreeMap<String, DiscoveredModel>>,
    cache_path: &Path,
    fresh: BTreeMap<String, DiscoveredModel>,
) -> usize {
    let merged = {
        let mut map = discovered_models
            .write()
            .expect("discovered model catalog lock poisoned");
        let merged = merge_discovered_models(&map, fresh);
        *map = merged.clone();
        merged
    };
    if let Err(e) = persist_cached_models(cache_path, &merged) {
        tracing::warn!(error = %e, "failed to persist discovered models to cache");
    }
    merged.len()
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
            if let Some(count) =
                apply_and_persist_discovered_models(&discovered_models, &cache_path, fresh)
            {
                tracing::info!(count, "persisted hourly model catalog cache");
            }
        }
    })
}

#[cfg(test)]
#[path = "model_cache_tests.rs"]
mod model_cache_tests;
