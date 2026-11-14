use serde_json::{Value, json};

use crate::automation_test_support::{PROJECT, harness};
use crate::mcp::{JsonRpcRequest, handle_mcp_request};

async fn tool(state: &crate::AppState, name: &str, arguments: Value) -> Result<Value, (i64, String)> {
    let response = handle_mcp_request(state, JsonRpcRequest {
        jsonrpc: "2.0".into(),
        id: Some(json!(1)),
        method: "tools/call".into(),
        params: Some(json!({ "name": name, "arguments": arguments })),
    })
    .await;
    if let Some(error) = response.error {
        return Err((error.code, error.message));
    }
    let result = response.result.expect("response carries a result");
    if result.get("isError").and_then(Value::as_bool) == Some(true) {
        let msg = result
            .get("content")
            .and_then(Value::as_array)
            .and_then(|arr| arr.first())
            .and_then(|item| item.get("text"))
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        return Err((crate::mcp::ERR_INVALID_PARAMS, msg));
    }
    Ok(result
        .get("structuredContent")
        .cloned()
        .unwrap_or_else(|| result.clone()))
}

#[tokio::test]
async fn tools_are_listed_with_schedule_examples() {
    let h = harness();
    let response = handle_mcp_request(&h.state, JsonRpcRequest {
        jsonrpc: "2.0".into(), id: Some(json!(1)), method: "tools/list".into(), params: None,
    })
    .await;
    let tools = response.result.unwrap()["tools"].as_array().unwrap().clone();
    for name in ["list_automations", "get_automation", "create_automation", "update_automation", "delete_automation", "run_automation", "preview_schedule"] {
        assert!(tools.iter().any(|t| t["name"] == name), "{name}");
    }
    let create = tools.iter().find(|t| t["name"] == "create_automation").unwrap();
    let description = create["description"].as_str().unwrap();
    assert!(description.contains("*/30 9-16 * * 1-5") && description.contains("\"once\""));
}

#[tokio::test]
async fn create_update_list_get_delete() {
    let h = harness();
    let s = &h.state;
    let created = tool(s, "create_automation", json!({
        "name": "Weekly", "project_id": PROJECT, "prompt": "Review",
        "schedule": {"type": "cron", "expr": "0 8 * * MON", "timezone": "UTC"}
    })).await.unwrap();
    let id = created["id"].as_str().unwrap().to_string();
    assert_eq!(created["schedule_description"], "At 08:00, every Monday (UTC)");

    let updated = tool(s, "update_automation", json!({"id": id, "overlap": "allow", "catch_up": "run_once"})).await.unwrap();
    assert_eq!((updated["overlap"].clone(), updated["catch_up"].clone()), (json!("allow"), json!("run_once")));

    let list = tool(s, "list_automations", json!({"project_id": PROJECT})).await.unwrap();
    assert_eq!(list["automations"].as_array().unwrap().len(), 1);
    let got = tool(s, "get_automation", json!({"id": id})).await.unwrap();
    assert!(got["recent_runs"].as_array().unwrap().is_empty());

    let preview = tool(s, "preview_schedule", json!({"schedule": {"type": "interval", "every_seconds": 900}})).await.unwrap();
    assert_eq!(preview["description"], "Every 15 minutes");

    let deleted = tool(s, "delete_automation", json!({"id": id})).await.unwrap();
    assert_eq!(deleted["deleted"], true);
    let (_, message) = tool(s, "get_automation", json!({"id": id})).await.unwrap_err();
    assert!(message.starts_with("not_found"));
}

#[tokio::test]
async fn invalid_input_is_reported_with_code() {
    let h = harness();
    let (code, message) = tool(&h.state, "create_automation", json!({
        "name": "x", "project_id": PROJECT, "prompt": "p", "ttl_seconds": 600,
        "schedule": {"type": "interval", "every_seconds": 3600}
    })).await.unwrap_err();
    assert_eq!(code, crate::mcp::ERR_INVALID_PARAMS);
    assert!(message.contains("unknown field `ttl_seconds`"), "{message}");
    let (_, message) = tool(&h.state, "create_automation", json!({
        "name": "x", "project_id": PROJECT, "prompt": "p", "schedule": {"type": "interval", "every_seconds": 30}
    })).await.unwrap_err();
    assert!(message.starts_with("invalid_schedule"), "{message}");
}
