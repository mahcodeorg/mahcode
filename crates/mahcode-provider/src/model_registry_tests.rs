use super::*;

const SAMPLE_REGISTRY_JSON: &str = r#"{
    "test-provider": {
        "id": "test-provider",
        "models": {
            "vendor/reasoner-pro": {
                "id": "vendor/reasoner-pro",
                "name": "Reasoner Pro Ultra",
                "reasoning": true,
                "reasoning_options": [
                    { "type": "effort", "values": ["low", "medium", "high", "xhigh", "max"] }
                ],
                "limit": { "context": 500000 },
                "canonical_model_id": "vendor/reasoner-pro"
            },
            "simple-chat": {
                "id": "simple-chat",
                "name": "Simple Chat 7B",
                "reasoning": false,
                "reasoning_options": [],
                "limit": { "context": 128000 }
            }
        }
    },
    "other-provider": {
        "id": "other-provider",
        "models": {
            "vendor/reasoner-pro": {
                "id": "vendor/reasoner-pro",
                "name": "Reasoner Pro Ultra",
                "reasoning": true,
                "reasoning_options": [
                    { "type": "effort", "values": ["high", "max"] }
                ],
                "limit": { "context": 500000 },
                "canonical_model_id": "vendor/reasoner-pro"
            }
        }
    }
}"#;

#[test]
fn test_parse_and_lookup_exact_model() {
    let registry = ModelRegistry::from_json_str(SAMPLE_REGISTRY_JSON).expect("valid JSON");

    let meta = registry.lookup("vendor/reasoner-pro").expect("must find model");
    assert!(meta.reasoning);
    assert_eq!(
        meta.reasoning_efforts,
        vec!["low", "medium", "high", "xhigh", "max"]
    );
    assert_eq!(meta.context_window_tokens, Some(500000));
    assert_eq!(meta.display_name.as_deref(), Some("Reasoner Pro Ultra"));
}

#[test]
fn test_lookup_with_provider_prefix_and_effort_suffix() {
    let registry = ModelRegistry::from_json_str(SAMPLE_REGISTRY_JSON).expect("valid JSON");

    // Suffix #high
    let meta_hash = registry
        .lookup("opencode-go/reasoner-pro#high")
        .expect("must resolve from provider/slug#effort");
    assert!(meta_hash.reasoning);
    assert_eq!(meta_hash.context_window_tokens, Some(500000));

    // Suffix :medium
    let meta_colon = registry
        .lookup("other-gateway/vendor/reasoner-pro:medium")
        .expect("must resolve from colon effort");
    assert!(meta_colon.reasoning);

    // Suffix -high
    let meta_dash = registry
        .lookup("reasoner-pro-high")
        .expect("must resolve from dash effort");
    assert!(meta_dash.reasoning);
}

#[test]
fn test_lookup_non_reasoning_model() {
    let registry = ModelRegistry::from_json_str(SAMPLE_REGISTRY_JSON).expect("valid JSON");

    let meta = registry.lookup("test-provider/simple-chat").expect("must find simple-chat");
    assert!(!meta.reasoning);
    assert!(meta.reasoning_efforts.is_empty());
    assert_eq!(meta.context_window_tokens, Some(128000));
    assert_eq!(meta.display_name.as_deref(), Some("Simple Chat 7B"));
}

#[test]
fn test_candidate_keys_generation() {
    let keys = candidate_lookup_keys("opencode-go/deepseek-v4.1-flash#high");
    assert!(keys.contains(&"opencode-go/deepseek-v4.1-flash#high".to_string()));
    assert!(keys.contains(&"opencode-go/deepseek-v4.1-flash".to_string()));
    assert!(keys.contains(&"deepseek-v4.1-flash#high".to_string()));
    assert!(keys.contains(&"deepseek-v4.1-flash".to_string()));
}

#[test]
fn test_global_lookup_with_test_registry() {
    let _registry = crate::model_registry::TEST_REGISTRY_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let registry = ModelRegistry::from_json_str(SAMPLE_REGISTRY_JSON).expect("valid JSON");
    set_global_registry_for_test(registry);

    let meta = lookup_model_metadata("reasoner-pro#max");
    assert!(meta.is_some());
    let meta = meta.unwrap();
    assert!(meta.reasoning);
    assert!(meta.reasoning_efforts.contains(&"max".to_string()));
}
