use std::sync::{Arc, Mutex};

use mahcode_core::SessionId;
use mahcode_core::tool::ToolContext;
use serde_json::json;

use super::{WatchdogAction, WatchdogActionQueue, watchdog_action_tools};

#[tokio::test]
async fn action_surface_explicitly_queues_deferred_interrupt_stop_and_compact() {
    let session_id = SessionId::new();
    let queue: WatchdogActionQueue = Arc::new(Mutex::new(Vec::new()));
    let tools = watchdog_action_tools(Arc::clone(&queue), 7);
    assert_eq!(tools.len(), 4);
    assert!(tools.iter().any(|tool| tool.name() == "send_message"
        && tool.description().contains("does not interrupt")));
    assert!(tools.iter().any(|tool| tool.name() == "steer_message"
        && tool.description().contains("Intentionally interrupt")));

    for (tool, args) in tools.iter().zip([
        json!({"message":"follow up"}),
        json!({"message":"stop and redirect"}),
        json!({}),
        json!({}),
    ]) {
        let context = ToolContext::new(session_id, mahcode_core::MessageId::new(), "/workspace".into());
        tool.execute(&context, "call", args).await.unwrap();
    }

    let actions = queue.lock().unwrap();
    assert_eq!(actions.len(), 4);
    assert!(actions.iter().all(|action| action.session_id == session_id && action.epoch == 7));
    assert_eq!(actions[0].action, WatchdogAction::SendMessage("follow up".into()));
    assert_eq!(actions[1].action, WatchdogAction::SteerMessage("stop and redirect".into()));
    assert_eq!(actions[2].action, WatchdogAction::StopSession);
    assert_eq!(actions[3].action, WatchdogAction::Compact);
}
