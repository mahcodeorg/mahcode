//! Unit tests for persistent model catalog caching.

use super::*;
use mahcode_provider::DiscoveredModel;
use tempfile::tempdir;

#[test]
fn load_non_existent_cache_returns_none() {
    let dir = tempdir().unwrap();
    let cache_file = dir.path().join("model_catalog_cache.json");
    assert!(load_cached_models(&cache_file).is_none());
}

#[test]
fn persist_and_load_cached_models() {
    let dir = tempdir().unwrap();
    let cache_file = dir.path().join("nested").join("model_catalog_cache.json");

    let mut models = BTreeMap::new();
    models.insert(
        "opencode/claude-sonnet".to_string(),
        DiscoveredModel {
            id: "opencode/claude-sonnet".to_string(),
            name: "Claude 3.7 Sonnet".to_string(),
            base_url: "cli://opencode".to_string(),
            context_window_tokens: Some(200_000),
        },
    );
    models.insert(
        "antigravity/gemini-2.5-pro".to_string(),
        DiscoveredModel {
            id: "antigravity/gemini-2.5-pro".to_string(),
            name: "Gemini 2.5 Pro".to_string(),
            base_url: "cli://antigravity".to_string(),
            context_window_tokens: Some(1_000_000),
        },
    );

    persist_cached_models(&cache_file, &models).expect("persist succeeds");

    let loaded = load_cached_models(&cache_file).expect("load succeeds");
    assert_eq!(loaded.len(), 2);
    assert_eq!(
        loaded["opencode/claude-sonnet"].name,
        "Claude 3.7 Sonnet"
    );
    assert_eq!(
        loaded["opencode/claude-sonnet"].context_window_tokens,
        Some(200_000)
    );
    assert_eq!(
        loaded["antigravity/gemini-2.5-pro"].context_window_tokens,
        Some(1_000_000)
    );
}

#[test]
fn corrupted_cache_returns_none() {
    let dir = tempdir().unwrap();
    let cache_file = dir.path().join("model_catalog_cache.json");
    fs::write(&cache_file, b"not valid json").unwrap();
    assert!(load_cached_models(&cache_file).is_none());
}

#[test]
fn empty_models_map_returns_none() {
    let dir = tempdir().unwrap();
    let cache_file = dir.path().join("model_catalog_cache.json");
    fs::write(&cache_file, b"{}").unwrap();
    assert!(load_cached_models(&cache_file).is_none());
}
