//! Tests for Project Bot, workspace, project, session-lifecycle, and extended
//! search/automation MCP tools.

use chrono::Utc;
use mahcode_core::{Message, MessageId, Role, Session, SessionId, SessionStatus, ToolCall};
use serde_json::{Value, json};

use crate::automation_test_support::{PROJECT, harness};
use crate::db::ToolCallRecord;
use crate::db_bots::{BotRecord, DEFAULT_AUTO_COMPACT_TOKENS, DEFAULT_KEEP_RECENT_TURNS};
use crate::db_workspaces::{NewWorkspace, WorkspaceKind, WorkspacePatch, WorkspaceSetupState};
use crate::mcp::{JsonRpcRequest, handle_mcp_request, handle_mcp_request_scoped};

async fn call_tool(
    state: &crate::AppState,
    name: &str,
    arguments: Value,
    caller: Option<SessionId>,
) -> Result<Value, String> {
    let response = handle_mcp_request_scoped(
        state,
        JsonRpcRequest {
            jsonrpc: "2.0".into(),
            id: Some(json!(1)),
            method: "tools/call".into(),
            params: Some(json!({ "name": name, "arguments": arguments })),
        },
        caller,
        None,
    )
    .await;
    if let Some(err) = response.error {
        return Err(err.message);
    }
    let result = response.result.expect("tool result");
    let is_error = result.get("isError").and_then(Value::as_bool).unwrap_or(false);
    if is_error {
        let msg = result
            .get("content")
            .and_then(Value::as_array)
            .and_then(|arr| arr.first())
            .and_then(|item| item.get("text"))
            .and_then(Value::as_str)
            .unwrap_or("tool error")
            .to_string();
        return Err(msg);
    }
    Ok(result
        .get("structuredContent")
        .cloned()
        .unwrap_or(result))
}

fn insert_test_session(
    state: &crate::AppState,
    id: SessionId,
    project_id: &str,
    workspace_id: Option<&str>,
    title: &str,
    status: SessionStatus,
) {
    let now = Utc::now();
    state
        .db
        .insert_session(&Session {
            id,
            project_id: project_id.into(),
            parent_session_id: None,
            agent: "Code".into(),
            title: Some(title.into()),
            status,
            messages: Vec::new(),
            created_at: now,
            updated_at: now,
        })
        .unwrap();
    if let Some(ws_id) = workspace_id {
        state.db.assign_session_to_workspace(&id, ws_id).unwrap();
    }
}

fn seed_bot(state: &crate::AppState, bot_id: &str, name: &str) -> BotRecord {
    let sid = SessionId::new();
    insert_test_session(state, sid, PROJECT, None, name, SessionStatus::Idle);
    let now = Utc::now().timestamp_millis();
    let bot = BotRecord {
        id: bot_id.into(),
        project_id: PROJECT.into(),
        session_id: sid,
        name: name.into(),
        description: String::new(),
        icon: "bot".into(),
        color: "purple".into(),
        instructions: "Coordinate project work.".into(),
        compactor_model: None,
        compactor_prompt: None,
        auto_compact_tokens: Some(DEFAULT_AUTO_COMPACT_TOKENS),
        auto_compact_on_idle: false,
        keep_recent_turns: DEFAULT_KEEP_RECENT_TURNS,
        context_enabled: false,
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

#[tokio::test]
async fn bot_tools_are_registered_in_tools_list() {
    let h = harness();
    let response = handle_mcp_request(
        &h.state,
        JsonRpcRequest {
            jsonrpc: "2.0".into(),
            id: Some(json!(1)),
            method: "tools/list".into(),
            params: None,
        },
    )
    .await;
    let tools = response.result.unwrap()["tools"].as_array().unwrap().clone();
    for expected in [
        "list_projects",
        "list_workspaces",
        "create_workspace",
        "delete_workspace",
        "stop_session",
        "delete_session",
        "list_bots",
        "bot_get",
        "bot_update",
    ] {
        assert!(tools.iter().any(|t| t["name"] == expected), "missing {expected}");
    }
}

#[tokio::test]
async fn list_projects_and_list_workspaces() {
    let h = harness();
    let state = &h.state;
    let active = state
        .db
        .insert_workspace(&NewWorkspace {
            project_id: PROJECT,
            path: "/tmp/ws-active",
            kind: WorkspaceKind::Managed,
            name: "feat-1",
            display_name: None,
            base_ref: Some("main"),
            parent_workspace_id: None,
            created_by_session_id: None,
            note: "active ws",
            setup_state: WorkspaceSetupState::Ok,
            sort_order: None,
        })
        .unwrap();
    let archived = state
        .db
        .insert_workspace(&NewWorkspace {
            project_id: PROJECT,
            path: "/tmp/ws-archived",
            kind: WorkspaceKind::Managed,
            name: "old-branch",
            display_name: None,
            base_ref: Some("main"),
            parent_workspace_id: None,
            created_by_session_id: None,
            note: "done",
            setup_state: WorkspaceSetupState::Ok,
            sort_order: None,
        })
        .unwrap();
    state
        .db
        .update_workspace(
            &archived.id,
            &WorkspacePatch {
                archived_at: Some(Some("2026-01-01T00:00:00.000Z")),
                ..Default::default()
            },
        )
        .unwrap();

    let s_run = SessionId::new();
    insert_test_session(
        state,
        s_run,
        PROJECT,
        Some(&active.id),
        "Running task",
        SessionStatus::Running,
    );

    let projects = call_tool(state, "list_projects", json!({}), None).await.unwrap();
    assert_eq!(projects["count"], 1);
    let p = &projects["projects"][0];
    assert_eq!(p["id"], PROJECT);
    assert_eq!(p["active_session_count"], 1);
    assert!(p["workspace_count"].as_u64().unwrap() >= 1);

    let ws_default = call_tool(
        state,
        "list_workspaces",
        json!({ "project_id": PROJECT }),
        None,
    )
    .await
    .unwrap();
    let names: Vec<&str> = ws_default["workspaces"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|w| w["name"].as_str())
        .collect();
    assert!(names.contains(&"feat-1"));
    assert!(!names.contains(&"old-branch"));

    let ws_all = call_tool(
        state,
        "list_workspaces",
        json!({ "project_id": PROJECT, "include_archived": true }),
        None,
    )
    .await
    .unwrap();
    let all_names: Vec<&str> = ws_all["workspaces"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|w| w["name"].as_str())
        .collect();
    assert!(all_names.contains(&"old-branch"));
}

#[tokio::test]
async fn search_sessions_filters_project_workspace_and_attaches_attention() {
    let h = harness();
    let state = &h.state;
    let ws1 = state
        .db
        .insert_workspace(&NewWorkspace {
            project_id: PROJECT,
            path: "/tmp/ws-s1",
            kind: WorkspaceKind::Managed,
            name: "ws-one",
            display_name: None,
            base_ref: Some("main"),
            parent_workspace_id: None,
            created_by_session_id: None,
            note: "",
            setup_state: WorkspaceSetupState::Ok,
            sort_order: None,
        })
        .unwrap();

    let s1 = SessionId::new();
    let s2 = SessionId::new();
    insert_test_session(state, s1, PROJECT, Some(&ws1.id), "Alpha", SessionStatus::Idle);
    insert_test_session(state, s2, PROJECT, None, "Beta", SessionStatus::Idle);

    // Pending question tool call on s1 => attention = "question".
    let msg_id = MessageId::new();
    state
        .db
        .insert_message(&Message {
            id: msg_id,
            session_id: s1,
            role: Role::Assistant,
            content: String::new(),
            tool_calls: vec![ToolCall {
                id: "q-1".into(),
                name: "question".into(),
                arguments: json!({ "question": "Continue?" }),
            }],
            tool_results: Vec::new(),
            thinking: None,
            token_usage: None,
            created_at: Utc::now(),
        })
        .unwrap();
    state
        .db
        .insert_tool_call(&ToolCallRecord {
            id: "q-1".into(),
            session_id: s1,
            message_id: Some(msg_id),
            tool_name: "question".into(),
            arguments: json!({ "question": "Continue?" }),
            result: None,
            is_error: false,
            duration_ms: None,
            created_at: Utc::now(),
        })
        .unwrap();

    let res = call_tool(
        state,
        "search_sessions",
        json!({ "project_id": PROJECT, "workspace_id": ws1.id }),
        None,
    )
    .await
    .unwrap();
    assert_eq!(res["count"], 1);
    let hit = &res["sessions"][0];
    assert_eq!(hit["id"], s1.to_string());
    assert_eq!(hit["workspace_id"], ws1.id);
    assert_eq!(hit["attention"], "question");
}

#[tokio::test]
async fn stop_session_and_delete_session_guards() {
    let h = harness();
    let state = &h.state;
    let idle = SessionId::new();
    let running = SessionId::new();
    insert_test_session(state, idle, PROJECT, None, "Idle one", SessionStatus::Idle);
    insert_test_session(state, running, PROJECT, None, "Busy one", SessionStatus::Running);

    let err = call_tool(state, "delete_session", json!({ "session_id": running }), None)
        .await
        .unwrap_err();
    assert!(err.contains("running"), "{err}");

    let stopped = call_tool(state, "stop_session", json!({ "session_id": running }), None)
        .await
        .unwrap();
    assert_eq!(stopped["session_id"], running.to_string());
    assert!(state.db.has_stop_latch(&running).unwrap());

    let deleted = call_tool(state, "delete_session", json!({ "session_id": idle }), None)
        .await
        .unwrap();
    assert_eq!(deleted["deleted"], true);
    assert!(state.db.get_session(&idle).unwrap().is_none());
}

#[tokio::test]
async fn bot_get_update_and_automations_target_bot_id() {
    let h = harness();
    let state = &h.state;
    let bot = seed_bot(state, "bot-mcp-1", "Captain");

    // Defaults to caller session's bot when bot_id is omitted.
    let got = call_tool(state, "bot_get", json!({}), Some(bot.session_id))
        .await
        .unwrap();
    assert_eq!(got["id"], "bot-mcp-1");
    assert_eq!(got["name"], "Captain");

    let updated = call_tool(
        state,
        "bot_update",
        json!({
            "name": "Admiral",
            "description": "  Ships builds\n and   changelogs ",
            "instructions": "Ship weekly summaries.",
            "auto_compact_tokens": 150000,
            "keep_recent_turns": 8,
        }),
        Some(bot.session_id),
    )
    .await
    .unwrap();
    assert_eq!(updated["name"], "Admiral");
    assert_eq!(updated["description"], "Ships builds and changelogs");
    for (tool, args) in [("bot_get", json!({ "bot_id": "bot-mcp-1" })), ("list_bots", json!({}))] {
        let out = call_tool(state, tool, args, None).await.unwrap();
        let row = if tool == "list_bots" { &out["bots"][0] } else { &out };
        assert_eq!(row["description"], "Ships builds and changelogs", "{tool}");
    }
    let too_long = call_tool(
        state,
        "bot_update",
        json!({ "bot_id": "bot-mcp-1", "description": "x".repeat(161) }),
        None,
    )
    .await
    .unwrap_err();
    assert!(too_long.contains("description"), "{too_long}");
    let cleared = call_tool(
        state,
        "bot_update",
        json!({ "bot_id": "bot-mcp-1", "description": "" }),
        None,
    )
    .await
    .unwrap();
    assert_eq!(cleared["description"], "");
    assert_eq!(updated["instructions"], "Ship weekly summaries.");
    assert_eq!(updated["auto_compact_tokens"], 150000);
    assert_eq!(updated["keep_recent_turns"], 8);
    assert_eq!(
        state.db.get_session(&bot.session_id).unwrap().unwrap().title.as_deref(),
        Some("Admiral")
    );

    let bad = call_tool(
        state,
        "bot_update",
        json!({ "bot_id": "bot-mcp-1", "keep_recent_turns": 99 }),
        None,
    )
    .await
    .unwrap_err();
    assert!(bad.contains("keep_recent_turns"), "{bad}");

    // Automations with target_bot_id.
    let created = call_tool(
        state,
        "create_automation",
        json!({
            "name": "Morning Ping",
            "project_id": PROJECT,
            "prompt": "Check worker status",
            "target_bot_id": "bot-mcp-1",
            "schedule": { "type": "interval", "every_seconds": 3600 },
        }),
        None,
    )
    .await
    .unwrap();
    assert_eq!(created["target_bot_id"], "bot-mcp-1");

    let listed = call_tool(
        state,
        "list_automations",
        json!({ "target_bot_id": "bot-mcp-1" }),
        None,
    )
    .await
    .unwrap();
    assert_eq!(listed["automations"].as_array().unwrap().len(), 1);
}

#[tokio::test]
async fn search_sessions_exposes_bot_id_and_filters_bots() {
    let h = harness();
    let state = &h.state;
    let bot = seed_bot(state, "bot-filter-1", "Project Bot");
    let regular = SessionId::new();
    insert_test_session(state, regular, PROJECT, None, "Regular Session", SessionStatus::Idle);

    // Default: both returned, bot_id populated for bot and null for regular.
    let all = call_tool(state, "search_sessions", json!({}), None)
        .await
        .unwrap();
    let all_sessions = all["sessions"].as_array().unwrap();
    assert_eq!(all_sessions.len(), 2);
    let bot_row = all_sessions
        .iter()
        .find(|s| s["id"] == bot.session_id.to_string())
        .expect("bot session present");
    assert_eq!(bot_row["bot_id"], "bot-filter-1");
    let regular_row = all_sessions
        .iter()
        .find(|s| s["id"] == regular.to_string())
        .expect("regular session present");
    assert!(regular_row.as_object().unwrap().contains_key("bot_id"));
    assert_eq!(regular_row["bot_id"], Value::Null);

    // bots_only: true returns only bot sessions.
    let bots_only = call_tool(state, "search_sessions", json!({ "bots_only": true }), None)
        .await
        .unwrap();
    assert_eq!(bots_only["count"], 1);
    assert_eq!(bots_only["sessions"][0]["id"], bot.session_id.to_string());
    assert_eq!(bots_only["sessions"][0]["bot_id"], "bot-filter-1");

    // include_bots: false excludes bot sessions.
    let no_bots = call_tool(state, "search_sessions", json!({ "include_bots": false }), None)
        .await
        .unwrap();
    assert_eq!(no_bots["count"], 1);
    assert_eq!(no_bots["sessions"][0]["id"], regular.to_string());
    assert_eq!(no_bots["sessions"][0]["bot_id"], Value::Null);

    // Contradictory filters return empty set.
    let empty = call_tool(
        state,
        "search_sessions",
        json!({ "bots_only": true, "include_bots": false }),
        None,
    )
    .await
    .unwrap();
    assert_eq!(empty["count"], 0);
    assert!(empty["sessions"].as_array().unwrap().is_empty());
}

#[tokio::test]
async fn list_bots_returns_all_or_filters_by_project_id() {
    let h = harness();
    let state = &h.state;
    let _bot1 = seed_bot(state, "bot-p1", "Alpha Bot");

    let other_project = "proj-2";
    state
        .db
        .insert_project(&crate::db::ProjectRecord {
            id: other_project.into(),
            path: "/tmp/proj-2".into(),
            name: "proj-2".into(),
            created_at: Utc::now(),
        })
        .unwrap();
    let sid2 = SessionId::new();
    insert_test_session(state, sid2, other_project, None, "Beta Bot", SessionStatus::Idle);
    let now = Utc::now().timestamp_millis();
    state
        .db
        .insert_bot(&BotRecord {
            id: "bot-p2".into(),
            project_id: other_project.into(),
            session_id: sid2,
            name: "Beta Bot".into(),
            description: String::new(),
            icon: "bot".into(),
            color: "blue".into(),
            instructions: "Second project bot.".into(),
            compactor_model: None,
            compactor_prompt: None,
            auto_compact_tokens: Some(DEFAULT_AUTO_COMPACT_TOKENS),
            auto_compact_on_idle: false,
            keep_recent_turns: DEFAULT_KEEP_RECENT_TURNS,
            context_enabled: false,
        quota_resume_enabled: false,
        kind: Default::default(),
        permissions: None,
        folder_created: false,
            created_at: now,
            updated_at: now,
        })
        .unwrap();

    let all = call_tool(state, "list_bots", json!({}), None)
        .await
        .unwrap();
    assert_eq!(all["count"], 2);
    let all_ids: Vec<&str> = all["bots"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|b| b["id"].as_str())
        .collect();
    assert!(all_ids.contains(&"bot-p1"));
    assert!(all_ids.contains(&"bot-p2"));

    let filtered = call_tool(state, "list_bots", json!({ "project_id": other_project }), None)
        .await
        .unwrap();
    assert_eq!(filtered["count"], 1);
    assert_eq!(filtered["bots"][0]["id"], "bot-p2");
    assert_eq!(filtered["bots"][0]["project_id"], other_project);
}

#[tokio::test]
async fn avatar_animate_validates_icon_and_animation_and_broadcasts_event() {
    let h = harness();
    let state = &h.state;
    let bot_2d = seed_bot(state, "bot-2d", "Two Dee");
    let bot_3d = seed_bot(state, "bot-3d", "Three Dee");
    state
        .db
        .update_bot(
            &bot_3d.id,
            &crate::db_bots::BotPatch {
                icon: Some("3d:miku".into()),
                ..Default::default()
            },
        )
        .unwrap();

    // Invalid animation lists valid names.
    let err = call_tool(
        state,
        "avatar_animate",
        json!({ "animation": "backflip" }),
        Some(bot_3d.session_id),
    )
    .await
    .unwrap_err();
    assert!(err.contains("jump") && err.contains("angry"), "{err}");

    // 2D bot is rejected.
    let err = call_tool(
        state,
        "avatar_animate",
        json!({ "animation": "jump" }),
        Some(bot_2d.session_id),
    )
    .await
    .unwrap_err();
    assert!(err.contains("3D avatar"), "{err}");

    // Valid call broadcasts SystemEvent::BotAvatarAnimate and returns ok payload.
    let mut rx = state.event_bus.subscribe();
    let out = call_tool(
        state,
        "avatar_animate",
        json!({ "animation": "clapping", "loop": true }),
        Some(bot_3d.session_id),
    )
    .await
    .unwrap();
    assert_eq!(
        out,
        json!({
            "ok": true,
            "bot_id": "bot-3d",
            "animation": "clapping",
            "loop": true,
        })
    );

    let event = rx.try_recv().expect("expected BotAvatarAnimate event");
    assert_eq!(
        event,
        mahcode_core::SystemEvent::BotAvatarAnimate {
            bot_id: "bot-3d".into(),
            animation: "clapping".into(),
            r#loop: true,
        }
    );
    let wire = serde_json::to_value(&event).unwrap();
    assert_eq!(
        wire,
        json!({
            "type": "bot_avatar_animate",
            "bot_id": "bot-3d",
            "animation": "clapping",
            "loop": true,
        })
    );

    // Explicit bot_id with default loop=false.
    let out2 = call_tool(
        state,
        "avatar_animate",
        json!({ "bot_id": "bot-3d", "animation": "look_around" }),
        None,
    )
    .await
    .unwrap();
    assert_eq!(out2["loop"], false);
    assert_eq!(out2["animation"], "look_around");
}

#[path = "mcp_bot_directory_tests.rs"]
mod directory;
