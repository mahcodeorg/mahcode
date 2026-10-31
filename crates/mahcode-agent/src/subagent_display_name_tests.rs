//! Public contract tests for parent-assigned subagent display names.

use std::time::Duration;

use super::*;
use mahcode_core::SystemEvent;
use serde_json::json;

#[test]
fn subagent_schema_requests_a_task_specific_display_name() {
    let (tool, _provider, _event_bus, _dir) = build_provider_and_tool(build_registry());
    let schema = tool.parameters_schema();
    assert_eq!(schema["properties"]["display_name"]["type"], "string");
    let description = schema["properties"]["display_name"]["description"]
        .as_str()
        .unwrap();
    assert!(description.contains("parent agent should provide one for each spawned child"));
    assert!(description.contains("canonical profile name"));
}

#[tokio::test]
async fn parent_display_name_is_propagated_to_spawn_event() {
    let (tool, provider, event_bus, _dir) = build_provider_and_tool(build_registry());
    provider.queue_turn(ScriptedTurn {
        content: vec!["done".into()],
        ..Default::default()
    });
    let mut events = event_bus.subscribe();

    tool.execute(
        &test_ctx(),
        "display-name-event",
        json!({
            "name": "rust-coder",
            "display_name": "Todo List Builder",
            "prompt": "Create a todo list",
            "mode": "background"
        }),
    )
    .await
    .unwrap();

    let event = tokio::time::timeout(Duration::from_secs(1), events.recv())
        .await
        .expect("spawn event arrives promptly")
        .expect("event bus remains open");
    assert!(matches!(
        event,
        SystemEvent::SubagentSpawned { agent, .. } if agent == "Todo List Builder"
    ));
}

#[tokio::test]
async fn parent_display_name_is_propagated_for_foreground_spawns_too() {
    let (tool, provider, event_bus, _dir) = build_provider_and_tool(build_registry());
    provider.queue_turn(ScriptedTurn {
        content: vec!["done".into()],
        ..Default::default()
    });
    let mut events = event_bus.subscribe();

    tool.execute(
        &test_ctx(),
        "foreground-display-name-event",
        json!({
            "name": "rust-coder",
            "display_name": "Todo List Builder",
            "prompt": "Create a todo list",
            "mode": "foreground"
        }),
    )
    .await
    .unwrap();

    let event = tokio::time::timeout(Duration::from_secs(1), events.recv())
        .await
        .expect("spawn event arrives promptly")
        .expect("event bus remains open");
    assert!(matches!(
        event,
        SystemEvent::SubagentSpawned { agent, .. } if agent == "Todo List Builder"
    ));
}

#[tokio::test]
async fn blank_parent_display_name_falls_back_to_profile_name_in_spawn_event() {
    let (tool, provider, event_bus, _dir) = build_provider_and_tool(build_registry());
    provider.queue_turn(ScriptedTurn {
        content: vec!["done".into()],
        ..Default::default()
    });
    let mut events = event_bus.subscribe();

    tool.execute(
        &test_ctx(),
        "blank-display-name-event",
        json!({
            "name": "rust-coder",
            "display_name": "  \n ",
            "prompt": "Do the task",
            "mode": "background"
        }),
    )
    .await
    .unwrap();

    let event = tokio::time::timeout(Duration::from_secs(1), events.recv())
        .await
        .expect("spawn event arrives promptly")
        .expect("event bus remains open");
    assert!(matches!(
        event,
        SystemEvent::SubagentSpawned { agent, .. } if agent == "rust-coder"
    ));
}
