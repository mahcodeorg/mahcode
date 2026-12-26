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
            "id": "free-model-unregistered",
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

#[test]
fn discovered_model_enriches_from_registry_when_available() {
    let _registry = crate::model_registry::TEST_REGISTRY_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let test_json = r#"{
        "p": {
            "id": "p",
            "models": {
                "dynamic-reasoner": {
                    "id": "dynamic-reasoner",
                    "name": "Dynamic Reasoner Pro",
                    "reasoning": true,
                    "reasoning_options": [{ "type": "effort", "values": ["low", "high"] }],
                    "limit": { "context": 300000 }
                }
            }
        }
    }"#;
    let reg = crate::model_registry::ModelRegistry::from_json_str(test_json).unwrap();
    crate::model_registry::set_global_registry_for_test(reg);

    assert_eq!(
        friendly_name_for_model("dynamic-reasoner"),
        "Dynamic Reasoner Pro"
    );
    assert_eq!(context_window_for_model("dynamic-reasoner"), Some(300_000));
}

#[test]
fn openai_model_list_deserializes_with_capabilities_and_limit() {
    let raw = serde_json::json!({
        "data": [{
            "id": "endpoint-reasoner",
            "name": "Endpoint Reasoner 14B",
            "capabilities": {
                "reasoning": true,
                "reasoning_efforts": ["low", "medium", "high"]
            },
            "limit": {
                "context": 200000
            }
        }]
    });
    let list: OpenAiModelList = serde_json::from_value(raw).unwrap();
    assert_eq!(list.data.len(), 1);
    let entry = &list.data[0];
    assert_eq!(entry.id, "endpoint-reasoner");
    assert_eq!(entry.name.as_deref(), Some("Endpoint Reasoner 14B"));
    assert_eq!(
        entry.capabilities.as_ref().unwrap().reasoning_efforts,
        vec!["low", "medium", "high"]
    );
    assert_eq!(entry.limit.as_ref().unwrap().context, Some(200_000));
}

#[test]
fn openai_model_list_deserializes_opencode_structured_reasoning_capabilities() {
    let raw = serde_json::json!({
        "data": [{
            "id": "glm-5.3-flash",
            "name": "GLM-5.3-Flash",
            "capabilities": {
                "tools": { "supported": true },
                "reasoning": {
                    "supported": true,
                    "effort": ["low", "high", "max"]
                }
            },
            "limit": {
                "context": 1000000
            }
        }]
    });
    let list: OpenAiModelList = serde_json::from_value(raw).unwrap();
    assert_eq!(list.data.len(), 1);
    let entry = &list.data[0];
    assert_eq!(entry.id, "glm-5.3-flash");
    assert!(entry.capabilities.is_some());
    let caps = entry.capabilities.as_ref().unwrap();
    let is_structured = matches!(caps.reasoning, Some(ReasoningField::Structured(_)));
    assert!(is_structured);
}

fn catalog_with_modalities(input: serde_json::Value) -> ModelCatalog {
    serde_json::from_value(serde_json::json!({
        "data": [{
            "id": "free-vision-model",
            "name": "Free vision model",
            "type": "chat",
            "cost": {"text": {"input": {"price": 0.0}, "output": {"price": 0.0}}},
            "api": {"chat-completions": {"base_url": OPENCODE_CHAT_BASE_URL}},
            "modalities": {"input": input, "output": ["text"]}
        }]
    }))
    .unwrap()
}

#[test]
fn discovered_model_reads_image_input_modality() {
    let models = discovered_models(catalog_with_modalities(serde_json::json!(["text", "image"])));
    assert_eq!(models[0].vision, Some(true));
    let models = discovered_models(catalog_with_modalities(serde_json::json!(["text"])));
    assert_eq!(models[0].vision, Some(false));
}

#[test]
fn registry_reads_image_input_modality() {
    let registry = crate::model_registry::ModelRegistry::from_json_str(
        r#"{"p": {"models": {
            "seeing": {"modalities": {"input": ["text", "image", "pdf"]}},
            "blind": {"modalities": {"input": ["text"]}},
            "silent": {}
        }}}"#,
    )
    .unwrap();
    assert_eq!(registry.lookup("p/seeing").unwrap().vision, Some(true));
    assert_eq!(registry.lookup("blind").unwrap().vision, Some(false));
    assert_eq!(registry.lookup("silent").unwrap().vision, None);
}

#[test]
fn the_default_model_is_listed_before_any_discovery() {
    let builtin = builtin_kilo_models(None, None);
    let ids: Vec<&str> = builtin.iter().map(|m| m.id.as_str()).collect();
    assert!(ids.contains(&KILO_DEFAULT_MODEL_ID));
    assert!(!ids.iter().any(|id| id.contains("nemotron-3-ultra")));
}
