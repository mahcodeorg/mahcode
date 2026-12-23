use std::collections::BTreeSet;
use std::path::Path;
use std::sync::Arc;

use serde_json::json;

use super::{
    AppState, ScriptedProvider, SessionId, SessionStatus, StreamChunk, SystemEvent, TempDir,
    ToolCallDelta, dispatch_turn, test_state,
};

const PROFILE: &str = "dispatch-tool-policy";

fn workspace(frontmatter: Option<&str>) -> TempDir {
    let workspace = TempDir::new().unwrap();
    if let Some(frontmatter) = frontmatter {
        let agents = workspace.path().join(".mahcode/agents");
        std::fs::create_dir_all(&agents).unwrap();
        std::fs::write(
            agents.join(format!("{PROFILE}.md")),
            format!("---\nname: {PROFILE}\n{frontmatter}---\nScore the posting."),
        )
        .unwrap();
    }
    workspace
}

async fn session(state: &AppState, workspace: &Path) -> SessionId {
    let args =
        json!({ "directory": workspace, "agent": PROFILE, "title": "Tool policy regression" });
    let record = crate::mcp_tools::handle_create_session(state, args.as_object().unwrap())
        .await
        .unwrap();
    serde_json::from_value(record["id"].clone()).unwrap()
}

fn text_response() -> Vec<StreamChunk> {
    vec![
        StreamChunk::Content("Score: 7".into()),
        StreamChunk::Done(None),
    ]
}

fn advertised_tools(provider: &ScriptedProvider) -> BTreeSet<String> {
    provider.requests()[0]
        .tools
        .iter()
        .map(|tool| tool.name.clone())
        .collect()
}

/// Advertised tools plus the ones listed for on-demand loading.
fn reachable_tools(provider: &ScriptedProvider) -> BTreeSet<String> {
    let mut tools = advertised_tools(provider);
    let requests = provider.requests();
    let system = &requests[0].messages[0].content;
    if let Some((_, index)) = system.split_once("# More tools\n") {
        for line in index.lines().skip(1).map_while(|line| line.split_once(": ")) {
            let prefix = if line.0 == "built-in" { "" } else { line.0 };
            tools.extend(line.1.split(", ").map(|name| format!("{prefix}{name}")));
        }
    }
    tools
}

async fn dispatch_and_collect_tools(frontmatter: Option<&str>) -> BTreeSet<String> {
    let workspace = workspace(frontmatter);
    let (mut state, _) = test_state();
    let session_id = session(&state, workspace.path()).await;
    let provider = Arc::new(ScriptedProvider::new(vec![text_response()]));
    state.provider = Some(provider.clone());

    dispatch_turn(state, session_id, "Score this posting".into(), None).await;

    reachable_tools(&provider)
}

#[tokio::test]
async fn top_level_empty_allowlist_disables_all_tools() {
    assert!(
        dispatch_and_collect_tools(Some("tools: []\n"))
            .await
            .is_empty()
    );
}

#[tokio::test]
async fn top_level_allowlist_exposes_only_read() {
    assert_eq!(
        dispatch_and_collect_tools(Some("tools: [read]\n")).await,
        BTreeSet::from(["read".into()]),
    );
}

#[tokio::test]
async fn top_level_missing_profile_or_tools_key_preserves_default_tools() {
    let defaults = dispatch_and_collect_tools(None).await;
    assert!(defaults.contains("shell"));
    assert!(defaults.contains("spawn_agent"));
    assert_eq!(dispatch_and_collect_tools(Some("")).await, defaults);
}

#[tokio::test]
async fn top_level_empty_allowlist_rejects_unadvertised_tool_calls() {
    let workspace = workspace(Some("tools: []\n"));
    let (mut state, _) = test_state();
    let session_id = session(&state, workspace.path()).await;
    let provider = Arc::new(ScriptedProvider::new(vec![
        vec![
            StreamChunk::ToolCall(ToolCallDelta {
                index: 0,
                id: Some("blocked-write".into()),
                name: Some("write".into()),
                arguments_delta: r#"{"path":"unexpected.txt","content":"Unexpected"}"#.into(),
            }),
            StreamChunk::ToolCall(ToolCallDelta {
                index: 1,
                id: Some("blocked-question".into()),
                name: Some("question".into()),
                arguments_delta: r#"{"question":"Continue?","options":["Yes","No"]}"#.into(),
            }),
            StreamChunk::Done(None),
        ],
        text_response(),
    ]));
    state.provider = Some(provider.clone());

    dispatch_turn(state.clone(), session_id, "Score this posting".into(), None).await;

    assert!(!workspace.path().join("unexpected.txt").exists());
    assert!(
        state
            .db
            .pending_question_call(&session_id)
            .unwrap()
            .is_none()
    );
    let calls = state.db.list_tool_calls(&session_id).unwrap();
    assert_eq!(calls.len(), 2);
    assert!(calls.iter().all(|call| call.is_error));
    let requests = provider.requests();
    assert_eq!(requests.len(), 2);
    assert!(requests.iter().all(|request| request.tools.is_empty()));
}

#[tokio::test]
async fn top_level_invalid_allowlist_fails_closed() {
    let workspace = workspace(Some("tools: [unregistered-tool]\n"));
    let (mut state, bus) = test_state();
    let mut events = bus.subscribe();
    let session_id = session(&state, workspace.path()).await;
    let provider = Arc::new(ScriptedProvider::new(vec![text_response()]));
    state.provider = Some(provider.clone());

    dispatch_turn(state.clone(), session_id, "Score this posting".into(), None).await;

    assert_eq!(
        state.db.get_session(&session_id).unwrap().unwrap().status,
        SessionStatus::Faulted
    );
    assert!(provider.requests().is_empty());
    assert!(
        !state
            .active_cancellations
            .read()
            .unwrap()
            .contains_key(&session_id)
    );
    assert!(std::iter::from_fn(|| events.try_recv().ok()).any(|event| {
        matches!(event, SystemEvent::ErrorOccurred { message, .. } if message.contains("unregistered-tool"))
    }));
}

#[tokio::test]
async fn mahcode_tools_are_built_in_without_any_mcp_config() {
    let tools = dispatch_and_collect_tools(None).await;
    for name in ["create_session", "send_message", "bot_context_save", "create_automation", "memory_remember"] {
        assert!(tools.contains(&format!("mcp__local-mahcode__{name}")), "{name}");
    }
    assert!(tools.contains("memory"), "list and forget stay native");
    assert!(!tools.contains("automations"));
    assert!(!tools.iter().any(|t| t.contains("debug_") || t.contains("permission_prompt")));
}

#[tokio::test]
async fn profiles_naming_retired_tools_keep_working() {
    let tools = dispatch_and_collect_tools(Some("tools: [automations, memory]\n")).await;
    assert!(tools.contains("mcp__local-mahcode__create_automation"));
    assert!(tools.contains("mcp__local-mahcode__memory_search"));
    assert!(tools.contains("memory"));
    assert!(!tools.contains("mcp__local-mahcode__create_session"));
}

#[tokio::test]
async fn subagent_sessions_gain_no_built_in_tools() {
    let workspace = workspace(None);
    let (mut state, _) = test_state();
    let parent = session(&state, workspace.path()).await;
    let record = state.db.get_session(&parent).unwrap().unwrap();
    let child = mahcode_core::Session::new("Code", &record.project_id, Some(parent));
    state.db.insert_session(&child).unwrap();
    let provider = Arc::new(ScriptedProvider::new(vec![text_response()]));
    state.provider = Some(provider.clone());

    dispatch_turn(state, child.id, "Work".into(), None).await;

    let tools = reachable_tools(&provider);
    assert!(!tools.iter().any(|t| t.starts_with("mcp__local-mahcode__")), "{tools:?}");
    assert!(tools.contains("memory"), "as before");
}
