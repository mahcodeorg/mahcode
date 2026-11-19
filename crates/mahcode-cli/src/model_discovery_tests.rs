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
