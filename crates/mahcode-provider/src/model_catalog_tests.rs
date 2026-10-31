use super::*;

#[test]
fn discovered_model_keeps_provider_context_limit() {
    let catalog: ModelCatalog = serde_json::from_value(serde_json::json!({
        "data": [{
            "id": "free-model",
            "name": "Free model",
            "type": "chat",
            "cost": {"text": {"input": {"price": 0.0}, "output": {"price": 0.0}}},
            "limit": {"context": 128000},
            "api": {"chat-completions": {"base_url": OPENCODE_CHAT_BASE_URL}}
        }]
    }))
    .unwrap();

    let models = discovered_models(catalog);
    assert_eq!(models.len(), 1);
    assert_eq!(models[0].context_window_tokens, Some(128_000));
}

#[test]
fn discovered_model_context_limit_is_optional() {
    let catalog: ModelCatalog = serde_json::from_value(serde_json::json!({
        "data": [{
            "id": "free-model",
            "name": "Free model",
            "type": "chat",
            "cost": {"text": {"input": {"price": 0.0}, "output": {"price": 0.0}}},
            "api": {"chat-completions": {"base_url": OPENCODE_CHAT_BASE_URL}}
        }]
    }))
    .unwrap();

    let models = discovered_models(catalog);
    assert_eq!(models.len(), 1);
    assert_eq!(models[0].context_window_tokens, None);
}
