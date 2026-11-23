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
        "opencode-free/deepseek-v4.1-flash-free".to_string(),
        DiscoveredModel {
            id: "opencode-free/deepseek-v4.1-flash-free".to_string(),
            name: "DeepSeek V4.1 Flash Free".to_string(),
            base_url: "http://127.0.0.1:8765/v1".to_string(),
            api_key: None,
            headers: std::collections::BTreeMap::new(),
            context_window_tokens: Some(200_000),
            reasoning: false,
            reasoning_efforts: Vec::new(),
            vision: None,
        },
    );
    models.insert(
        "wirellm/main".to_string(),
        DiscoveredModel {
            id: "wirellm/main".to_string(),
            name: "Main".to_string(),
            base_url: "http://127.0.0.1:8765/v1".to_string(),
            api_key: None,
            headers: std::collections::BTreeMap::new(),
            context_window_tokens: Some(1_000_000),
            reasoning: false,
            reasoning_efforts: Vec::new(),
            vision: None,
        },
    );
    // Legacy CLI entries are filtered out when loading the cache
    models.insert(
        "opencode/legacy-cli".to_string(),
        DiscoveredModel {
            id: "opencode/legacy-cli".to_string(),
            name: "Legacy CLI".to_string(),
            base_url: "cli://opencode".to_string(),
            api_key: None,
            headers: std::collections::BTreeMap::new(),
            context_window_tokens: None,
            reasoning: false,
            reasoning_efforts: Vec::new(),
            vision: None,
        },
    );

    persist_cached_models(&cache_file, &models).expect("persist succeeds");

    let loaded = load_cached_models(&cache_file).expect("load succeeds");
    assert_eq!(loaded.len(), 2);
    assert_eq!(
        loaded["opencode-free/deepseek-v4.1-flash-free"].name,
        "DeepSeek V4.1 Flash Free"
    );
    assert_eq!(
        loaded["opencode-free/deepseek-v4.1-flash-free"].context_window_tokens,
        Some(200_000)
    );
    assert_eq!(
        loaded["wirellm/main"].context_window_tokens,
        Some(1_000_000)
    );
    assert!(!loaded.contains_key("opencode/legacy-cli"));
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

#[tokio::test]
async fn discover_configured_gateway_models_discovers_wirellm_provider_models() {
    use axum::{Json, Router, routing::get};
    use serde_json::json;

    let app = Router::new().route(
        "/api/providers",
        get(|| async {
            Json(json!([
                {
                    "name": "opencode-free",
                    "enabled": true,
                    "models": ["deepseek-v4.1-flash-free", "glm-5.3-flash-free"]
                }
            ]))
        }),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });

    let dir = tempdir().unwrap();
    let config_file = dir.path().join("config.toml");
    fs::write(
        &config_file,
        format!(
            "wirellm_url = \"http://{addr}/v1\"\n\n[providers.opencode-free]\nbase_url = \"http://{addr}/v1\"\nautoDiscover = true\n"
        ),
    )
    .unwrap();

    let discovered = discover_configured_gateway_models_from_path(&config_file).await;
    assert_eq!(discovered.len(), 2);
    let ds = &discovered["opencode-free/deepseek-v4.1-flash-free"];
    assert_eq!(ds.name, "DeepSeek V4.1 Flash Free");
    assert_eq!(ds.base_url, format!("http://{addr}/v1"));
    assert_eq!(ds.context_window_tokens, Some(200_000));
}
