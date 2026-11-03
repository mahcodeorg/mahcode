//! Focused coverage for model context-window metadata in the models API.

use super::*;

#[tokio::test]
async fn models_endpoint_exposes_configured_context_window_tokens() {
    let models = [(
        "custom/model".to_string(),
        crate::routes::ConfiguredModel {
            name: Some("Custom model".to_string()),
            context_window_tokens: Some(250_000),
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
            },
        ),
        (
            "antigravity/gemini-4-argon-high".to_string(),
            crate::routes::ConfiguredModel {
                name: None,
                context_window_tokens: None,
            },
        ),
        (
            "opencode/new-unknown-free".to_string(),
            crate::routes::ConfiguredModel {
                name: None,
                context_window_tokens: None,
            },
        ),
        (
            "antigravity/claude-unknown".to_string(),
            crate::routes::ConfiguredModel {
                name: None,
                context_window_tokens: None,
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
        find_model("antigravity/gemini-4-argon-high")["contextWindowTokens"],
        1_000_000
    );
    assert!(find_model("opencode/new-unknown-free")["contextWindowTokens"].is_null());
    assert!(find_model("antigravity/claude-unknown")["contextWindowTokens"].is_null());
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
    };
    let value = serde_json::to_value(model).unwrap();
    assert_eq!(value["contextWindowTokens"], 128_000);
}
