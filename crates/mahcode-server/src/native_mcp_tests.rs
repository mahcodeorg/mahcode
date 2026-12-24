use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;

use chrono::Utc;
use mahcode_core::tool::{AsyncTool, ToolContext, ToolError};
use mahcode_core::{MessageId, PermissionMode, Session, SessionId, ToolResult};
use serde_json::{Value, json};

use super::{PREFIX, status, tools};
use crate::automation_test_support::{PROJECT, harness};
use crate::db_bots::{BotRecord, DEFAULT_AUTO_COMPACT_TOKENS, DEFAULT_KEEP_RECENT_TURNS};

fn session(state: &crate::AppState) -> SessionId {
    let session = Session::new("Code", PROJECT, None);
    state.db.insert_session(&session).unwrap();
    session.id
}

fn bot(state: &crate::AppState) -> BotRecord {
    let now = Utc::now().timestamp_millis();
    let bot = BotRecord {
        id: uuid::Uuid::new_v4().to_string(),
        project_id: PROJECT.into(),
        session_id: session(state),
        name: "Lead".into(),
        description: String::new(),
        icon: "bot".into(),
        color: "purple".into(),
        instructions: String::new(),
        compactor_model: None,
        compactor_prompt: None,
        auto_compact_tokens: Some(DEFAULT_AUTO_COMPACT_TOKENS),
        auto_compact_on_idle: false,
        keep_recent_turns: DEFAULT_KEEP_RECENT_TURNS,
        context_enabled: true,
        quota_resume_enabled: false,
        kind: Default::default(),
        permissions: None,
        folder_created: false,
        created_at: now,
        updated_at: now,
    };
    state.db.insert_bot(&bot).unwrap();
    bot
}

fn ctx(id: SessionId, dir: &std::path::Path) -> ToolContext {
    ToolContext::new(id, MessageId::new(), dir.to_path_buf())
}

fn tool(state: &crate::AppState, name: &str) -> Arc<dyn AsyncTool> {
    let name = format!("{PREFIX}{name}");
    tools(state).into_iter().find(|t| t.name() == name).expect("built-in tool")
}

async fn run(state: &crate::AppState, ctx: &ToolContext, name: &str, args: Value) -> ToolResult {
    tool(state, name).execute(ctx, "c1", args).await.unwrap()
}

fn parsed(result: &ToolResult) -> Value {
    assert!(!result.is_error, "{}", result.output);
    serde_json::from_str(&result.output).unwrap()
}

#[test]
fn catalog_is_complete_without_the_operator_tools() {
    let h = harness();
    let names: Vec<String> = tools(&h.state).iter().map(|t| t.name().to_string()).collect();
    assert!(names.iter().all(|n| n.starts_with(PREFIX)));
    assert!(!names.iter().any(|n| n.contains("debug_") || n.ends_with("permission_prompt")));
    let catalog = crate::mcp::handle_tools_list(&h.state);
    let catalog = catalog["tools"].as_array().unwrap();
    assert_eq!(names.len() + 4, catalog.len(), "only debug_* and permission_prompt are left out");
    assert_eq!(status(&h.state).status, format!("connected; discovered {} tools", names.len()));
    let create = tool(&h.state, "create_automation").parameters_schema();
    assert!(!create["required"].as_array().unwrap().contains(&json!("project_id")));
}

#[test]
fn memory_tools_follow_the_memory_switch() {
    let h = harness();
    let has_memory = |state: &crate::AppState| tools(state).iter().any(|t| t.name().contains("memory_"));
    assert!(has_memory(&h.state));
    let mut settings = crate::memory_settings::ReflectionSettings::load(&h.state.db);
    settings.expose_to_agents = false;
    settings.save(&h.state.db).unwrap();
    assert!(!has_memory(&h.state));
}

#[tokio::test]
async fn bot_context_save_uses_the_calling_session() {
    let h = harness();
    let bot = bot(&h.state);
    let ctx = ctx(bot.session_id, h.dir.path());
    let saved = run(&h.state, &ctx, "bot_context_save", json!({"section": "key_facts", "text": "Port is 5000"})).await;
    assert!(!saved.is_error, "{}", saved.output);
    let view = parsed(&run(&h.state, &ctx, "bot_context_get", json!({})).await);
    assert!(view.to_string().contains("Port is 5000"));
}

#[tokio::test]
async fn create_session_is_attributed_to_the_caller() {
    let h = harness();
    let caller = session(&h.state);
    let ctx = ctx(caller, h.dir.path());
    let created = parsed(&run(&h.state, &ctx, "create_session", json!({"parent_session_id": caller.to_string(), "prompt": "Do it"})).await);
    let id: SessionId = serde_json::from_value(created["id"].clone()).unwrap();
    let record = h.state.db.get_session(&id).unwrap().unwrap();
    assert_eq!(record.owner_session_id, Some(caller));
    assert_eq!(record.project_id, PROJECT, "an attached session targets its owner's project");
    let message: MessageId = serde_json::from_value(created["message_id"].clone()).unwrap();
    let mut origin = None;
    for _ in 0..200 {
        origin = h.state.db.get_message_origin(message).unwrap();
        if origin.is_some() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert_eq!(origin, Some(caller));

    let loose = parsed(&run(&h.state, &ctx, "create_session", json!({})).await);
    assert_eq!(loose["project_id"], PROJECT, "defaults to the caller's project");
}

#[tokio::test]
async fn created_sessions_keep_the_callers_restrictions() {
    let h = harness();
    let caller = session(&h.state);
    h.state.db.set_session_automation(&caller, "auto-1").unwrap();
    let ctx = ctx(caller, h.dir.path()).with_permission_mode(PermissionMode::Ask);
    let created = parsed(&run(&h.state, &ctx, "create_session", json!({})).await);
    let id: SessionId = serde_json::from_value(created["id"].clone()).unwrap();
    let record = h.state.db.get_session(&id).unwrap().unwrap();
    assert_eq!(record.automation_id.as_deref(), Some("auto-1"));
    assert_eq!(record.permission_mode, Some(PermissionMode::Ask));
}

#[tokio::test]
async fn memory_is_scoped_to_the_caller_and_closed_to_automation_sessions() {
    let h = harness();
    let id = session(&h.state);
    let ctx = ctx(id, h.dir.path());
    let saved = parsed(&run(&h.state, &ctx, "memory_remember", json!({"content": "Uses tabs"})).await);
    assert_eq!(saved["memory"]["project_id"], PROJECT);
    h.state.db.set_session_automation(&id, "auto-1").unwrap();
    let error = tool(&h.state, "memory_remember").execute(&ctx, "c2", json!({"content": "x"})).await.unwrap_err();
    assert!(error.to_string().contains("automation"));
}

#[tokio::test]
async fn cancellation_stops_a_waiting_call_and_calls_do_not_block_each_other() {
    let h = harness();
    let caller = session(&h.state);
    let target = session(&h.state);
    let lock = h.state.db.turn_lock(target);
    let _busy = lock.lock().await;
    let ctx = ctx(caller, h.dir.path());
    let waiting = tokio::spawn({
        let (state, ctx) = (h.state.clone(), ctx.clone());
        async move {
            let args = json!({"session_id": target.to_string(), "timeout_seconds": 600});
            tool(&state, "wait_for_session").execute(&ctx, "c1", args).await
        }
    });
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert!(!waiting.is_finished(), "the target is busy, so the call waits");
    let other = self::ctx(caller, h.dir.path());
    parsed(&run(&h.state, &other, "list_projects", json!({})).await);
    ctx.cancellation_flag.store(true, Ordering::Relaxed);
    let result = tokio::time::timeout(Duration::from_secs(5), waiting).await.expect("stops").unwrap();
    assert_eq!(result.unwrap_err(), ToolError::Cancelled);
}

#[test]
fn shortened_wording_matches_the_shared_catalog_and_leaves_it_alone() {
    let h = harness();
    let catalog = crate::mcp::handle_tools_list(&h.state);
    let entry = |name: &str| {
        catalog["tools"].as_array().unwrap().iter().find(|t| t["name"] == name).unwrap().clone()
    };
    for (name, property, text) in super::brief::BRIEF {
        let shared = entry(name);
        if property.is_empty() {
            assert_ne!(shared["description"], json!(text), "external engines keep the full text");
        } else {
            assert!(shared["inputSchema"]["properties"].get(property).is_some(), "{name}.{property}");
        }
    }
    for name in ["create_session", "send_message", "create_automation"] {
        let shared = entry(name)["inputSchema"]["properties"].clone();
        let native = tool(&h.state, name).parameters_schema()["properties"].clone();
        for (key, property) in shared.as_object().unwrap() {
            assert_eq!(native[key]["type"], property["type"], "{name}.{key}");
            assert_eq!(native[key]["enum"], property["enum"], "{name}.{key}");
        }
    }
}
