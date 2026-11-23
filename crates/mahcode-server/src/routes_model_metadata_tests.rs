//! Focused coverage for model context-window metadata in the models API.

use super::*;

#[tokio::test]
async fn models_endpoint_exposes_configured_context_window_tokens() {
    let models = [(
        "custom/model".to_string(),
        crate::routes::ConfiguredModel {
            name: Some("Custom model".to_string()),
            context_window_tokens: Some(250_000),
            vision: None,
        },
    )]
    .into();
    let harness = harness_with_models(models).await;
    let body = response_json(&harness.router, Method::GET, "/api/models", None).await;
    let model = body
        .as_array()
        .unwrap()
        .iter()
        .find(|model| model["id"] == "custom/model")
        .expect("configured model is listed");
    assert_eq!(model["contextWindowTokens"], 250_000);
    assert_eq!(
        harness.state.model_context_window("custom/model"),
        Some(250_000)
    );
}

#[tokio::test]
async fn models_endpoint_uses_only_known_provider_context_fallbacks() {
    let models = [
        (
            "custom/another-free-model".to_string(),
            crate::routes::ConfiguredModel {
                name: None,
                context_window_tokens: None,
                vision: None,
            },
        ),
        (
            "opencode-free/beam-free".to_string(),
            crate::routes::ConfiguredModel {
                name: None,
                context_window_tokens: None,
                vision: None,
            },
        ),
        (
            "opencode-free/new-unknown-free".to_string(),
            crate::routes::ConfiguredModel {
                name: None,
                context_window_tokens: None,
                vision: None,
            },
        ),
    ]
    .into();
    let harness = harness_with_models(models).await;
    let body = response_json(&harness.router, Method::GET, "/api/models", None).await;
    let find_model = |id: &str| {
        body.as_array()
            .unwrap()
            .iter()
            .find(|model| model["id"] == id)
            .unwrap()
    };

    assert!(find_model("custom/another-free-model")["contextWindowTokens"].is_null());
    assert_eq!(
        find_model("opencode-free/beam-free")["contextWindowTokens"],
        1_048_576
    );
    assert!(find_model("opencode-free/new-unknown-free")["contextWindowTokens"].is_null());
    assert_eq!(
        harness
            .state
            .model_context_window("custom/another-free-model"),
        None
    );
}

#[test]
fn model_context_window_metadata_serializes_as_camel_case() {
    let model = ModelInfo {
        id: "opencode/example".into(),
        provider: "opencode".into(),
        name: "Example".into(),
        status: "discovered".into(),
        is_active: false,
        context_window_tokens: Some(128_000),
        reasoning: true,
        reasoning_efforts: vec!["low".into(), "high".into()],
        vision: false,
        secondary: false,
    };
    let value = serde_json::to_value(model).unwrap();
    assert_eq!(value["contextWindowTokens"], 128_000);
    assert_eq!(value["reasoning"], true);
    assert_eq!(value["reasoningEfforts"], serde_json::json!(["low", "high"]));
}

#[tokio::test]
async fn model_is_available_matches_base_when_effort_suffix_present() {
    let models = [(
        "opencode-go/deepseek-v4.1-flash".to_string(),
        crate::routes::ConfiguredModel {
            name: Some("DeepSeek V4.1 Flash".to_string()),
            context_window_tokens: Some(200_000),
            vision: None,
        },
    )]
    .into();
    let harness = harness_with_models(models).await;

    assert!(harness.state.model_is_available("opencode-go/deepseek-v4.1-flash"));
    assert!(harness.state.model_is_available("opencode-go/deepseek-v4.1-flash#high"));
    assert!(harness.state.model_is_available("opencode-go/deepseek-v4.1-flash:medium"));
    assert!(harness.state.model_is_available("opencode-go/deepseek-v4.1-flash-medium"));
    assert!(harness.state.model_is_available("opencode-go/deepseek-v4.1-flash-high"));
    assert!(harness.state.model_is_available("opencode-go/deepseek-v4.1-flash-max"));
    assert!(!harness.state.model_is_available("opencode-go/nonexistent#high"));
    assert!(!harness.state.model_is_available("opencode-go/nonexistent-medium"));
}

#[test]
fn test_parse_model_and_effort_helper() {
    let (base, effort) = crate::dispatch_provider::parse_model_and_effort("opencode-go/deepseek-v4.1-flash#high");
    assert_eq!(base, "opencode-go/deepseek-v4.1-flash");
    assert_eq!(effort.as_deref(), Some("high"));

    let (base_colon, effort_colon) = crate::dispatch_provider::parse_model_and_effort("provider/model:low");
    assert_eq!(base_colon, "provider/model");
    assert_eq!(effort_colon.as_deref(), Some("low"));

    let (base_dash, effort_dash) = crate::dispatch_provider::parse_model_and_effort("antigravity/gemini-3.8-flash-max");
    assert_eq!(base_dash, "antigravity/gemini-3.8-flash");
    assert_eq!(effort_dash.as_deref(), Some("max"));

    let (base_plain, effort_plain) = crate::dispatch_provider::parse_model_and_effort("simple/model");
    assert_eq!(base_plain, "simple/model");
    assert_eq!(effort_plain, None);
}

#[tokio::test]
async fn models_endpoint_resolves_vision_from_override_then_heuristic() {
    let configured = |vision| crate::routes::ConfiguredModel {
        name: None,
        context_window_tokens: None,
        vision,
    };
    let models = [
        ("wirellm/main".to_string(), configured(Some(true))),
        ("anthropic/claude-sonnet-5-5".to_string(), configured(Some(false))),
        ("custom/text-model".to_string(), configured(None)),
    ]
    .into();
    let harness = harness_with_models(models).await;
    let body = response_json(&harness.router, Method::GET, "/api/models", None).await;
    let vision = |id: &str| {
        body.as_array()
            .unwrap()
            .iter()
            .find(|model| model["id"] == id)
            .unwrap_or_else(|| panic!("{id} is listed"))["vision"]
            .clone()
    };
    assert_eq!(vision("wirellm/main"), true);
    assert_eq!(vision("anthropic/claude-sonnet-5-5"), false);
    assert_eq!(vision("custom/text-model"), false);
    assert!(harness.state.model_supports_images("wirellm/main#high"));
    assert!(!harness.state.model_supports_images("anthropic/claude-sonnet-5-5"));
}
