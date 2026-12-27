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

fn sample_agy_model(id: &str, name: &str) -> DiscoveredModel {
    DiscoveredModel {
        id: id.to_string(),
        name: name.to_string(),
        base_url: "cli://agy".to_string(),
        api_key: None,
        headers: BTreeMap::new(),
        context_window_tokens: Some(1_000_000),
        reasoning: true,
        reasoning_efforts: vec![],
        vision: None,
    }
}

#[test]
fn merge_discovered_models_preserves_cached_antigravity_on_degraded_probe() {
    let mut existing = BTreeMap::new();
    existing.insert(
        "antigravity/default".into(),
        sample_agy_model("antigravity/default", "Antigravity (Default)"),
    );
    existing.insert(
        "antigravity/gemini-4-neon-high".into(),
        sample_agy_model("antigravity/gemini-4-neon-high", "Gemini 4 Neon (High)"),
    );
    existing.insert(
        "antigravity/gemini-4-hydrogen-medium".into(),
        sample_agy_model(
            "antigravity/gemini-4-hydrogen-medium",
            "Gemini 4 Hydrogen (Medium)",
        ),
    );

    // Degraded discovery: agy is installed (default present), but `agy models` timed out.
    let mut degraded = BTreeMap::new();
    degraded.insert(
        "antigravity/default".into(),
        sample_agy_model("antigravity/default", "Antigravity (Default)"),
    );

    let merged = merge_discovered_models(&existing, degraded);
    assert!(merged.contains_key("antigravity/default"));
    assert!(merged.contains_key("antigravity/gemini-4-neon-high"));
    assert!(merged.contains_key("antigravity/gemini-4-hydrogen-medium"));
}

#[test]
fn merge_discovered_models_replaces_antigravity_when_fresh_succeeds_or_uninstalled() {
    let mut existing = BTreeMap::new();
    existing.insert(
        "antigravity/default".into(),
        sample_agy_model("antigravity/default", "Antigravity (Default)"),
    );
    existing.insert(
        "antigravity/old-model".into(),
        sample_agy_model("antigravity/old-model", "Old Model"),
    );

    // Successful discovery replaces stale Antigravity models cleanly.
    let mut fresh_ok = BTreeMap::new();
    fresh_ok.insert(
        "antigravity/default".into(),
        sample_agy_model("antigravity/default", "Antigravity (Default)"),
    );
    fresh_ok.insert(
        "antigravity/new-model".into(),
        sample_agy_model("antigravity/new-model", "New Model"),
    );
    let replaced = merge_discovered_models(&existing, fresh_ok);
    assert!(replaced.contains_key("antigravity/default"));
    assert!(replaced.contains_key("antigravity/new-model"));
    assert!(!replaced.contains_key("antigravity/old-model"));

    // When agy is uninstalled (`antigravity/default` absent), cached entries are dropped.
    let uninstalled = merge_discovered_models(&existing, BTreeMap::new());
    assert!(!uninstalled.contains_key("antigravity/default"));
    assert!(!uninstalled.contains_key("antigravity/old-model"));
}

#[test]
fn configured_model_binds_to_declared_provider_without_autodiscovery() {
    let dir = tempdir().unwrap();
    let config_file = dir.path().join("config.toml");
    fs::write(
        &config_file,
        "wirellm_url = \"http://127.0.0.1:8765/v1\"\n\
         \n\
         [providers.openrouter-ds]\n\
         base_url = \"https://openrouter.ai/api/v1/\"\n\
         api_key = \"sk-or-test\"\n\
         autoDiscover = false\n\
         \n\
         [models.\"openrouter-ds/deepseek/deepseek-v4.1-flash-1017:floor\"]\n\
         name = \"DeepSeek Floor\"\n\
         context_window_tokens = 1048576\n",
    )
    .unwrap();

    let synthesized = synthesized_configured_models_from_path(&config_file);
    let model = synthesized
        .get("openrouter-ds/deepseek/deepseek-v4.1-flash-1017:floor")
        .expect("configured model gains an endpoint despite autoDiscover = false");
    assert_eq!(model.base_url, "https://openrouter.ai/api/v1");
    assert_eq!(model.api_key.as_deref(), Some("sk-or-test"));
    assert_eq!(model.name, "DeepSeek Floor");
    assert_eq!(model.context_window_tokens, Some(1_048_576));
}

#[test]
fn configured_model_without_declared_provider_is_not_synthesized() {
    let dir = tempdir().unwrap();
    let config_file = dir.path().join("config.toml");
    fs::write(
        &config_file,
        "[models.\"mystery/some-model\"]\nname = \"No Provider\"\n",
    )
    .unwrap();

    assert!(synthesized_configured_models_from_path(&config_file).is_empty());
}

#[test]
fn provider_headers_and_wirellm_key_fallbacks_apply_to_configured_models() {
    let dir = tempdir().unwrap();
    let config_file = dir.path().join("config.toml");
    fs::write(
        &config_file,
        "wirellm_key = \"shared-gateway-key\"\n\
         \n\
         [providers.gw]\n\
         base_url = \"https://gw.example/v1\"\n\
         autoDiscover = false\n\
         \n\
         [providers.gw.headers]\n\
         X-Trace = \"on\"\n\
         \n\
         [models.\"gw/model-a\"]\nname = \"Model A\"\n",
    )
    .unwrap();

    let synthesized = synthesized_configured_models_from_path(&config_file);
    let model = &synthesized["gw/model-a"];
    assert_eq!(model.api_key.as_deref(), Some("shared-gateway-key"));
    assert_eq!(model.headers["X-Trace"], "on");
}

#[tokio::test]
async fn discovery_keeps_configured_model_and_still_discovers_siblings() {
    use axum::{Json, Router, routing::get};
    use serde_json::json;

    // A provider whose live catalog does not contain the configured model id:
    // exactly the OpenRouter `:floor` case, where the routing suffix is not a
    // catalog entry.
    let app = Router::new().route(
        "/v1/models",
        get(|| async {
            Json(json!({
                "data": [{ "id": "deepseek/deepseek-v4.1-flash-1017" }]
            }))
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
            "[providers.openrouter-ds]\n\
             base_url = \"http://{addr}/v1\"\n\
             api_key = \"sk-or-test\"\n\
             autoDiscover = true\n\
             \n\
             [models.\"openrouter-ds/deepseek/deepseek-v4.1-flash-1017:floor\"]\n\
             name = \"DeepSeek Floor\"\n"
        ),
    )
    .unwrap();

    let discovered = discover_configured_gateway_models_from_path(&config_file).await;
    assert!(
        discovered.contains_key("openrouter-ds/deepseek/deepseek-v4.1-flash-1017"),
        "live catalog entries are still discovered"
    );
    let floor = &discovered["openrouter-ds/deepseek/deepseek-v4.1-flash-1017:floor"];
    assert_eq!(floor.base_url, format!("http://{addr}/v1"));
    assert_eq!(floor.name, "DeepSeek Floor");
}

#[test]
fn replacing_one_engines_models_keeps_the_others() {
    let model = |id: &str| DiscoveredModel {
        id: id.to_string(),
        name: id.to_string(),
        base_url: "cli://test".to_string(),
        api_key: None,
        headers: BTreeMap::new(),
        context_window_tokens: None,
        reasoning: false,
        reasoning_efforts: Vec::new(),
        vision: None,
    };
    let current: BTreeMap<_, _> = ["claude-code/old", "codex/default", "wirellm/main"]
        .into_iter()
        .map(|id| (id.to_string(), model(id)))
        .collect();
    let next = with_engine_models(&current, "claude-code", vec![model("claude-code/new")]);
    assert_eq!(
        next.keys().map(String::as_str).collect::<Vec<_>>(),
        ["claude-code/new", "codex/default", "wirellm/main"]
    );
}
