use super::*;

use std::time::Duration;

use tempfile::TempDir;

#[tokio::test]
async fn foreground_spawn_event_carries_the_effective_child_model() {
    let registry = build_registry();
    let parent_provider = MockProvider::new();
    let child_provider = MockProvider::new();
    child_provider.queue_turn(ScriptedTurn {
        content: vec!["routed through child provider".into()],
        ..Default::default()
    });
    let event_bus = EventBus::default();
    let dir = TempDir::new().unwrap();
    let tool = build_routed_tool(
        registry,
        &parent_provider,
        &child_provider,
        &event_bus,
        dir.path().to_path_buf(),
    );
    let mut events = event_bus.subscribe();

    let result = tool
        .execute(
            &test_ctx(),
            "routed-foreground",
            json!({
                "agent": "rust-coder",
                "model": "chatgpt/account-model",
                "task": "use the selected provider",
                "mode": "foreground"
            }),
        )
        .await
        .unwrap();

    assert_eq!(result.output, "routed through child provider");
    assert!(matches!(
        events.recv().await.unwrap(),
        SystemEvent::SubagentSpawned {
            model_id: Some(model_id),
            ..
        } if model_id == "chatgpt/account-model"
    ));
    assert!(parent_provider.requests().is_empty());
    assert_eq!(child_provider.requests()[0].model, "account-model");
}

#[tokio::test]
async fn background_spawn_event_carries_model_while_child_completes() {
    let registry = build_registry();
    let parent_provider = MockProvider::new();
    let child_provider = MockProvider::new();
    child_provider.queue_turn(ScriptedTurn {
        content: vec!["background routed result".into()],
        ..Default::default()
    });
    let event_bus = EventBus::default();
    let dir = TempDir::new().unwrap();
    let tool = build_routed_tool(
        registry,
        &parent_provider,
        &child_provider,
        &event_bus,
        dir.path().to_path_buf(),
    );
    let mut events = event_bus.subscribe();

    let result = tool
        .execute(
            &test_ctx(),
            "routed-background",
            json!({
                "agent": "rust-coder",
                "model": "chatgpt/account-model",
                "task": "use the selected provider",
                "mode": "background"
            }),
        )
        .await
        .unwrap();
    assert!(!result.is_error);

    let mut spawned = false;
    let mut completed = false;
    for _ in 0..50 {
        let event = tokio::time::timeout(Duration::from_millis(100), events.recv())
            .await
            .unwrap()
            .unwrap();
        match event {
            SystemEvent::SubagentSpawned { model_id, .. } => {
                assert_eq!(model_id.as_deref(), Some("chatgpt/account-model"));
                spawned = true;
            }
            SystemEvent::SubagentCompleted { success, .. } => {
                assert!(success);
                completed = true;
                break;
            }
            _ => {}
        }
    }

    assert!(
        spawned,
        "background child should publish its selected model"
    );
    assert!(completed, "background child should complete");
    assert!(parent_provider.requests().is_empty());
    assert_eq!(child_provider.requests()[0].model, "account-model");
}
