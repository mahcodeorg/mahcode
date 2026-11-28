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
            "wirellm_url = \"http://{addr}/v1\"\n\n[providers.opencode-free]\nbase_url = \"http://{addr}/v1\"\nautoDiscover = true\n\n[providers.kilo]\nautoDiscover = false\n"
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

#[test]
fn filter_cached_models_hides_external_engines_when_binaries_absent() {
    let mut models = BTreeMap::new();
    for m in mahcode_provider::model_catalog::builtin_kilo_models(None, None) {
        models.insert(m.id.clone(), m);
    }
    models.insert(
        "antigravity/default".to_string(),
        DiscoveredModel {
            id: "antigravity/default".to_string(),
            name: "Antigravity".to_string(),
            base_url: "cli://agy".to_string(),
            api_key: None,
            headers: BTreeMap::new(),
            context_window_tokens: Some(1_000_000),
            reasoning: false,
            reasoning_efforts: vec![],
            vision: None,
        },
    );
    models.insert(
        "claude-code/default".to_string(),
        DiscoveredModel {
            id: "claude-code/default".to_string(),
            name: "Claude Code".to_string(),
            base_url: "cli://claude".to_string(),
            api_key: None,
            headers: BTreeMap::new(),
            context_window_tokens: Some(200_000),
            reasoning: false,
            reasoning_efforts: vec![],
            vision: None,
        },
    );
    models.insert(
        "codex/default".to_string(),
        DiscoveredModel {
            id: "codex/default".to_string(),
            name: "Codex".to_string(),
            base_url: "cli://codex".to_string(),
            api_key: None,
            headers: BTreeMap::new(),
            context_window_tokens: None,
            reasoning: false,
            reasoning_efforts: vec![],
            vision: None,
        },
    );

    let none_installed = filter_cached_models_with(models.clone(), false, false, false)
        .expect("kilo models remain");
    assert!(!none_installed.contains_key("antigravity/default"));
    assert!(!none_installed.contains_key("claude-code/default"));
    assert!(!none_installed.contains_key("codex/default"));
    assert!(none_installed.contains_key(mahcode_provider::model_catalog::KILO_DEFAULT_MODEL_ID));

    let some_installed =
        filter_cached_models_with(models, true, false, true).expect("models remain");
    assert!(some_installed.contains_key("antigravity/default"));
    assert!(!some_installed.contains_key("claude-code/default"));
    assert!(some_installed.contains_key("codex/default"));
}
