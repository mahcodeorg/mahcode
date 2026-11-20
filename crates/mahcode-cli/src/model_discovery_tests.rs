//! Unit tests for model discovery and provider refresh in the CLI.

use super::*;
use mahcode_tui::modals::ModelSummary;
use std::time::Duration;

#[test]
fn apply_session_model_selects_matching_saved_or_default() {
    let mut app = App::new();
    app.available_models = vec![
        ModelSummary {
            id: "opencode/test-1".to_string(),
            provider: "opencode".to_string(),
            name: "Model 1".to_string(),
            context_window_tokens: None,
        },
        ModelSummary {
            id: "opencode/test-2".to_string(),
            provider: "opencode".to_string(),
            name: "Model 2".to_string(),
            context_window_tokens: None,
        },
    ];

    apply_session_model(&mut app, Some("opencode/test-1"), Some("opencode/test-2"));
    assert_eq!(app.active_model.as_deref(), Some("opencode/test-1"));

    // Stale saved model falls back to default
    apply_session_model(
        &mut app,
        Some("opencode/nonexistent"),
        Some("opencode/test-2"),
    );
    assert_eq!(app.active_model.as_deref(), Some("opencode/test-2"));

    // Stale default leaves active model empty
    apply_session_model(&mut app, None, Some("opencode/nonexistent"));
    assert_eq!(app.active_model, None);

    app.available_models.push(ModelSummary {
        id: "claude-code/opus".into(),
        provider: "claude-code".into(),
        name: "Opus".into(),
        context_window_tokens: None,
    });
    apply_session_model(&mut app, Some("claude-code/opus#high"), None);
    assert_eq!(app.active_model.as_deref(), Some("claude-code/opus#high"));
}

#[tokio::test]
async fn dispatch_provider_refresh_no_op_when_not_pending() {
    let mut app = App::new();
    app.pending_provider_refresh = false;

    let client = reqwest::Client::new();
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();

    dispatch_provider_refresh(&mut app, &client, "http://127.0.0.1:9999", &tx);

    assert!(!app.pending_provider_refresh);
    assert!(rx.try_recv().is_err());
}

#[tokio::test]
async fn dispatch_provider_refresh_clears_flag_and_dispatches() {
    let mut app = App::new();
    app.pending_provider_refresh = true;

    let client = reqwest::Client::new();
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();

    // Use a port where no daemon is running so it returns an Err result quickly
    dispatch_provider_refresh(&mut app, &client, "http://127.0.0.1:65534", &tx);

    assert!(!app.pending_provider_refresh);
    let result = tokio::time::timeout(Duration::from_millis(500), rx.recv()).await;
    assert!(result.is_ok(), "task sends result to tx");
    let payload = result.unwrap();
    assert!(matches!(payload, Some(Err(_))), "connection error returned");
}

#[test]
fn apply_startup_model_catalog_re_evaluates_saved_model_silently() {
    let mut app = App::new();
    app.available_models = vec![ModelSummary {
        id: "antigravity/gemini-3-pro".to_string(),
        provider: "antigravity".to_string(),
        name: "Gemini 3 Pro".to_string(),
        context_window_tokens: None,
    }];
    app.favorite_models = vec!["antigravity/gemini-3-pro".to_string()];

    // Before discovery finishes, the saved opencode-go model isn't in available_models yet,
    // so startup falls back to favorite (antigravity).
    apply_session_model(&mut app, Some("opencode-go/glm-5.3-flash#high"), None);
    assert_eq!(
        app.active_model.as_deref(),
        Some("antigravity/gemini-3-pro")
    );
    assert_eq!(app.input.model_label, "antigravity / Gemini 3 Pro");

    // Once background discovery completes, available_models is updated silently and
    // active_model + input.model_label re-evaluate to the saved model.
    let refreshed = vec![
        ModelSummary {
            id: "antigravity/gemini-3-pro".to_string(),
            provider: "antigravity".to_string(),
            name: "Gemini 3 Pro".to_string(),
            context_window_tokens: None,
        },
        ModelSummary {
            id: "opencode-go/glm-5.3-flash".to_string(),
            provider: "opencode-go".to_string(),
            name: "GLM 5.3 Flash".to_string(),
            context_window_tokens: None,
        },
    ];
    apply_startup_model_catalog(
        &mut app,
        refreshed,
        None,
        None,
        Some("opencode-go/glm-5.3-flash#high"),
        false,
    );

    assert_eq!(app.available_models.len(), 2);
    assert_eq!(
        app.active_model.as_deref(),
        Some("opencode-go/glm-5.3-flash#high")
    );
    assert_eq!(app.input.model_label, "opencode-go / GLM 5.3 Flash");
    assert!(app.transcript.items().is_empty());
}

#[test]
fn apply_startup_model_catalog_preserves_overridden_model_and_updates_label() {
    let mut app = App::new();
    app.active_model = Some("openai/gpt-5.4".to_string());
    app.input.model_label = "OpenAI / gpt-5.4".to_string();

    let refreshed = vec![ModelSummary {
        id: "openai/gpt-5.4".to_string(),
        provider: "openai".to_string(),
        name: "GPT-5.4".to_string(),
        context_window_tokens: None,
    }];
    apply_startup_model_catalog(
        &mut app,
        refreshed,
        None,
        None,
        Some("antigravity/gemini-3-pro"),
        true,
    );

    assert_eq!(app.active_model.as_deref(), Some("openai/gpt-5.4"));
    assert_eq!(app.input.model_label, "OpenAI / GPT-5.4");
    assert!(app.transcript.items().is_empty());
}
