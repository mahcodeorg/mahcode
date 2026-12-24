//! Which sessions are restricted and what they are offered.

use std::sync::Arc;

use axum::Router;
use mahcode_core::tool::{ToolContext, ToolRegistry};
use mahcode_core::{MessageId, PermissionMode, SessionId};
use serde_json::{Map, Value, json};
use tempfile::TempDir;

use crate::AppState;

use super::routes_tests::{fixture, personal_bot};
use super::{guard, native, policy_for};

async fn setup(permissions: Value) -> (AppState, Router, TempDir, SessionId, String) {
    let (state, router, dir) = fixture();
    let folder = dir.path().join("home");
    std::fs::create_dir(&folder).unwrap();
    let bot = personal_bot(&router, &folder, json!({ "permissions": permissions })).await;
    let session = bot["session_id"].as_str().unwrap().parse().unwrap();
    let id = bot["id"].as_str().unwrap().to_string();
    (state, router, dir, session, id)
}

fn args(value: Value) -> Map<String, Value> {
    value.as_object().cloned().unwrap_or_default()
}

fn offered(state: &AppState, session: SessionId) -> Vec<String> {
    let list = crate::bot_catalog::tools_list_for(state, Some(session));
    list["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["name"].as_str().unwrap().to_string())
        .collect()
}

#[tokio::test]
async fn mahcode_tools_follow_the_switches() {
    let (state, _router, _dir, session, _) = setup(json!({ "schedules": true })).await;
    let names = offered(&state, session);
    assert!(names.contains(&"create_automation".to_string()));
    for name in ["create_session", "memory_search", "debug_inject_message"] {
        assert!(!names.contains(&name.to_string()), "{name}");
        assert!(guard::check(&state, Some(session), name, &mut Map::new()).is_err(), "{name}");
    }
    // Telegram is not a switch: hidden and refused until someone is paired.
    assert!(!names.contains(&"send_telegram".to_string()));
    let message = args(json!({ "text": "hi" }));
    assert!(crate::telegram::tool::call(&state, &message, Some(session)).await.is_err());
    // Unknown names are refused.
    assert!(guard::check(&state, Some(session), "brand_new_tool", &mut Map::new()).is_err());
    // An unrestricted caller is untouched.
    assert!(guard::check(&state, Some(SessionId::new()), "create_session", &mut Map::new()).is_ok());
}

#[tokio::test]
async fn schedules_and_memories_are_narrowed_to_its_own() {
    let (state, _router, _dir, session, id) =
        setup(json!({ "schedules": true, "memory": true })).await;
    let mut a = args(json!({ "project_id": "other", "name": "x" }));
    guard::check(&state, Some(session), "create_automation", &mut a).unwrap();
    assert_eq!(a["target_bot_id"], id.as_str());
    assert_ne!(a["project_id"], "other");
    assert!(guard::check(&state, Some(session), "run_automation", &mut args(json!({ "id": "no" }))).is_err());

    let mut a = args(json!({ "content": "likes tea", "scope": "global", "directory": "/" }));
    guard::check(&state, Some(session), "memory_remember", &mut a).unwrap();
    assert_eq!(a["scope"], "project");
    assert_eq!(a["session_id"], session.to_string());
    assert!(!a.contains_key("directory"));

    let mut a = args(json!({ "bot_id": "someone-else" }));
    guard::check(&state, Some(session), "bot_context_get", &mut a).unwrap();
    assert_eq!(a["bot_id"], id.as_str());
}

#[tokio::test]
async fn sessions_it_starts_stay_restricted() {
    let (state, _router, dir, session, id) = setup(json!({ "files": true, "mahcode": true })).await;
    let outside = json!({ "directory": dir.path() });
    assert!(guard::check(&state, Some(session), "create_session", &mut args(outside)).is_err());
    let mut a = Map::new();
    guard::check(&state, Some(session), "create_session", &mut a).unwrap();
    assert!(a["directory"].as_str().unwrap().ends_with("home"));
    assert!(
        guard::check(&state, Some(session), "create_session", &mut args(json!({ "model": "codex/x" })))
            .is_err(),
        "codex cannot switch commands off"
    );

    let created = crate::mcp_send_message::create_session_configured(&state, &a, Some(session), |_| Ok(()))
        .await
        .unwrap();
    let child: SessionId = created["id"].as_str().unwrap().parse().unwrap();
    let policy = policy_for(&state.db, child).expect("restricted");
    assert_eq!(policy.bot_id, id);
    assert!(!policy.permissions.commands);

    // Once the bot is gone, its sessions can do nothing at all.
    state.db.delete_bot(&id).unwrap();
    let orphan = policy_for(&state.db, child);
    assert!(orphan.is_none_or(|p| p.permissions == Default::default()));
}

fn registry() -> ToolRegistry {
    let mut tools = ToolRegistry::new();
    tools.register(Arc::new(mahcode_tools::read::ReadTool));
    tools.register(Arc::new(mahcode_tools::write::WriteTool));
    tools.register(Arc::new(mahcode_tools::shell::ShellTool));
    tools.register(Arc::new(mahcode_tools::question::QuestionTool));
    for tool in mahcode_tools::process_tools() {
        tools.register(tool);
    }
    tools
}

fn names(tools: &ToolRegistry) -> Vec<String> {
    let mut names: Vec<String> = tools.list().iter().map(|t| t.name().to_string()).collect();
    names.sort();
    names
}

#[tokio::test]
async fn native_tools_are_filtered_and_files_stay_in_the_folder() {
    let (state, _router, dir, session, _) = setup(json!({ "files": true })).await;
    let policy = policy_for(&state.db, session).unwrap();
    let mut tools = registry();
    native::restrict(&mut tools, &policy);
    assert_eq!(names(&tools), ["question", "read", "write"]);

    std::fs::write(dir.path().join("secret"), "outside").unwrap();
    std::fs::write(policy.folder.join("mine"), "inside").unwrap();
    let mut ctx = ToolContext::new(session, MessageId::new(), policy.folder.clone());
    ctx.permission_mode = PermissionMode::FullAccess;
    let read = tools.get("read").unwrap();
    let inside = read.execute(&ctx, "1", json!({ "path": "mine" })).await.unwrap();
    assert!(inside.output.contains("inside"), "{}", inside.output);
    for path in ["../secret".to_string(), dir.path().join("secret").display().to_string()] {
        let error = read.execute(&ctx, "2", json!({ "path": path })).await.unwrap_err();
        assert!(error.to_string().contains("switched off"), "{error}");
    }
}

#[tokio::test]
async fn its_memory_search_leaves_shared_memories_out() {
    let (state, _router, _dir, session, _) = setup(json!({ "memory": true })).await;
    crate::memory_tool::remember_memory(
        &state,
        "owner drinks coffee",
        crate::db_memories::MemoryKind::Other,
        crate::db_memories::MemoryScope::Global,
        None,
    )
    .unwrap();
    let call = |name: &'static str, a: Value| crate::mcp::call_tool(&state, name, args(a), session);
    call("memory_remember", json!({ "content": "kid drinks cocoa" })).await.unwrap();
    let found = call("memory_search", json!({ "query": "drinks" })).await.unwrap().to_string();
    assert!(found.contains("cocoa") && !found.contains("coffee"), "{found}");
}
