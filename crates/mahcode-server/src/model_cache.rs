//! Persistent on-disk model catalog cache and hourly background refresh.
//!
//! On startup, the daemon immediately restores cached models from
//! `model_catalog_cache.json` if present, ensuring instant startup and offline
//! availability. When discovery succeeds (startup background run, hourly
//! interval, or manual `/refresh-cli-providers`), the cache is updated.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, RwLock};
use std::time::Duration;

use mahcode_provider::DiscoveredModel;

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
        Ok(models) if !models.is_empty() => Some(models),
        Ok(_) => None,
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

/// Discovers chat models from both Antigravity and OpenCode providers concurrently.
pub async fn run_discovery() -> BTreeMap<String, DiscoveredModel> {
    let (agy_res, opencode_res) = tokio::join!(
        mahcode_provider::discover_antigravity_models(),
        mahcode_provider::discover_opencode_free_models(),
    );

    let mut discovered = BTreeMap::new();
    if let Ok(models) = agy_res {
        for model in models {
            discovered.insert(model.id.clone(), model);
        }
    }
    if let Ok(models) = opencode_res {
        for model in models {
            let key = if model.id.starts_with("opencode/") {
                model.id.clone()
            } else {
                format!("opencode/{}", model.id)
            };
            discovered.insert(key, model);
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
                    for (id, model) in &fresh {
                        map.insert(id.clone(), model.clone());
                    }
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
