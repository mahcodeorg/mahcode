//! End-to-end turns with on-demand tool loading: a scripted provider, a fake
//! HTTP MCP server whose catalog the script changes mid-turn, and the real
//! dispatcher.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use axum::{Json, Router, extract::State, http::header, response::IntoResponse, routing::post};
use mahcode_core::PermissionDecision;
use serde_json::{Value, json};

use super::{
    AppState, BoxStreamChunk, CompletionRequest, LlmProvider, ProviderError, SessionId,
    SessionStatus, StreamChunk, SystemEvent, TempDir, ToolCallDelta, dispatch_turn, iter,
    test_state,
};

// --- fake MCP server --------------------------------------------------------

#[derive(Clone, Default)]
struct Server {
    tools: Arc<Mutex<Vec<Value>>>,
    calls: Arc<Mutex<Vec<Value>>>,
    /// Announce a catalog change in the next tool call's response stream.
    announce: Arc<Mutex<bool>>,
}

fn tool(name: &str, description: &str, required: &[&str]) -> Value {
    let properties: serde_json::Map<String, Value> =
        required.iter().map(|key| ((*key).to_string(), json!({"type": "string"}))).collect();
    json!({"name": name, "description": description,
           "inputSchema": {"type": "object", "properties": properties, "required": required}})
}

async fn rpc(State(server): State<Server>, Json(request): Json<Value>) -> axum::response::Response {
    let id = request.get("id").cloned().unwrap_or(Value::Null);
    let result = match request["method"].as_str().unwrap_or("") {
        "initialize" => json!({"protocolVersion": "2025-11-25", "capabilities": {"tools": {}}}),
        "tools/list" => json!({"tools": *server.tools.lock().unwrap()}),
        "tools/call" => {
            let params = request["params"].clone();
            server.calls.lock().unwrap().push(params.clone());
            let listed = server.tools.lock().unwrap().iter().find(|t| t["name"] == params["name"]).cloned();
            let complete = listed.as_ref().is_some_and(|t| {
                t["inputSchema"]["required"].as_array().into_iter().flatten()
                    .all(|key| params["arguments"].get(key.as_str().unwrap_or("")).is_some())
            });
            if complete {
                json!({"content": [{"type": "text", "text": format!("ran {}", params["name"])}]})
            } else {
                json!({"isError": true, "content": [{"type": "text", "text": "server refused"}]})
            }
        }
        _ => Value::Null,
    };
    let response = json!({"jsonrpc": "2.0", "id": id, "result": result});
    if request["method"] == "tools/call" && std::mem::take(&mut *server.announce.lock().unwrap()) {
        let notice = json!({"jsonrpc": "2.0", "method": "notifications/tools/list_changed"});
        let body = format!("data: {notice}\n\ndata: {response}\n\n");
        return ([(header::CONTENT_TYPE, "text/event-stream")], body).into_response();
    }
    Json(response).into_response()
}

async fn serve(tools: Vec<Value>) -> (String, Server) {
    let server = Server::default();
    *server.tools.lock().unwrap() = tools;
    let app = Router::new().route("/mcp", post(rpc)).with_state(server.clone());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}/mcp", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, app).await });
    (url, server)
}

fn configure(workspace: &TempDir, servers: Value) {
    std::fs::write(workspace.path().join("test-mcp.json"), servers.to_string()).unwrap();
}

/// Enough tools that they are loaded on demand even without the built-ins.
fn issue_tools() -> Vec<Value> {
    let long = "Manage the issues of a repository. ".repeat(40);
    ["create_issue", "close_issue", "list_issues", "label_issue", "assign_issue", "search_issues"]
        .iter()
        .map(|name| tool(name, &long, &["repo"]))
        .collect()
}

// --- provider ---------------------------------------------------------------

type Hook = Box<dyn FnOnce() + Send>;

/// Replays one scripted step per request; a step's hook runs as the request
/// arrives, so it changes the world in the middle of a turn.
#[derive(Default)]
struct Script {
    steps: Mutex<VecDeque<(Option<Hook>, Vec<StreamChunk>)>>,
    requests: Mutex<Vec<CompletionRequest>>,
}

impl Script {
    fn step(&self, chunks: Vec<StreamChunk>) {
        self.steps.lock().unwrap().push_back((None, chunks));
    }

    fn step_after(&self, hook: impl FnOnce() + Send + 'static, chunks: Vec<StreamChunk>) {
        self.steps.lock().unwrap().push_back((Some(Box::new(hook)), chunks));
    }

    fn request(&self, index: usize) -> CompletionRequest {
        self.requests.lock().unwrap()[index].clone()
    }

    /// The tool results the model saw last in request `index`.
    fn results(&self, index: usize) -> Vec<String> {
        let request = self.request(index);
        let mut last: Vec<String> = request
            .messages
            .iter()
            .rev()
            .take_while(|m| !m.tool_results.is_empty())
            .flat_map(|m| m.tool_results.iter().map(|r| r.output.clone()))
            .collect();
        last.reverse();
        last
    }
}

#[async_trait]
impl LlmProvider for Script {
    fn provider_name(&self) -> &'static str {
        "script"
    }

    async fn stream(&self, request: &CompletionRequest) -> Result<BoxStreamChunk, ProviderError> {
        self.requests.lock().unwrap().push(request.clone());
        let (hook, chunks) = self
            .steps
            .lock()
            .unwrap()
            .pop_front()
            .unwrap_or_else(|| (None, say("done")));
        if let Some(hook) = hook {
            hook();
        }
        Ok(Box::pin(iter(chunks.into_iter().map(Ok))) as BoxStreamChunk)
    }
}

fn say(text: &str) -> Vec<StreamChunk> {
    vec![StreamChunk::Content(text.into()), StreamChunk::Done(None)]
}

fn call(id: &str, name: &str, arguments: Value) -> Vec<StreamChunk> {
    vec![
        StreamChunk::ToolCall(ToolCallDelta {
            index: 0,
            id: Some(id.into()),
            name: Some(name.into()),
            arguments_delta: arguments.to_string(),
        }),
        StreamChunk::Done(None),
    ]
}

fn search(id: &str, query: &str) -> Vec<StreamChunk> {
    call(id, "tool_search", json!({"query": query}))
}

fn wrapped(id: &str, name: &str, arguments: Value) -> Vec<StreamChunk> {
    call(id, "tool_call", json!({"name": name, "arguments": arguments}))
}

struct World {
    state: AppState,
    bus: mahcode_core::EventBus,
    script: Arc<Script>,
    workspace: TempDir,
}

fn world() -> World {
    let (mut state, bus) = test_state();
    let script = Arc::new(Script::default());
    state.provider = Some(script.clone());
    World { state, bus, script, workspace: TempDir::new().unwrap() }
}

impl World {
    async fn session(&self) -> SessionId {
        let args = json!({"directory": self.workspace.path(), "title": "On demand"});
        let record = crate::mcp_tools::handle_create_session(&self.state, args.as_object().unwrap())
            .await
            .unwrap();
        serde_json::from_value(record["id"].clone()).unwrap()
    }

    async fn turn(&self, session: SessionId) {
        dispatch_turn(self.state.clone(), session, "go".into(), None).await;
        assert_eq!(
            self.state.db.get_session(&session).unwrap().unwrap().status,
            SessionStatus::Idle
        );
    }
}

fn names(request: &CompletionRequest) -> Vec<&str> {
    request.tools.iter().map(|t| t.name.as_str()).collect()
}

fn system(request: &CompletionRequest) -> &str {
    &request.messages[0].content
}

fn prefix_bytes(request: &CompletionRequest) -> String {
    format!("{}{}", serde_json::to_string(&request.tools).unwrap(), system(request))
}

// --- tests ------------------------------------------------------------------

#[tokio::test]
async fn tools_and_index_stay_byte_identical_across_turns_and_searches() {
    let w = world();
    let (url, _server) = serve(issue_tools()).await;
    configure(&w.workspace, json!({"gh": {"url": url}}));
    let session = w.session().await;
    w.script.step(search("s", "select:mcp__gh__create_issue"));
    w.script.step(say("found"));
    w.turn(session).await;
    w.turn(session).await;

    let first = w.script.request(0);
    assert!(!names(&first).iter().any(|n| n.starts_with("mcp__gh__")));
    assert!(names(&first).contains(&"tool_search") && names(&first).contains(&"tool_call"));
    assert!(system(&first).contains("mcp__gh__: assign_issue, close_issue"));
    assert!(w.script.results(1)[0].contains("\"name\":\"mcp__gh__create_issue\""));
    // The environment block carries the date; nothing else may differ.
    assert_eq!(prefix_bytes(&first), prefix_bytes(&w.script.request(1)));
    assert_eq!(prefix_bytes(&first), prefix_bytes(&w.script.request(2)));
}

#[tokio::test]
async fn wrapped_and_direct_calls_run_and_are_recorded_as_the_real_tool() {
    let w = world();
    let (url, server) = serve(issue_tools()).await;
    configure(&w.workspace, json!({"gh": {"url": url}}));
    let session = w.session().await;
    let mut events = w.bus.subscribe();
    w.script.step(wrapped("a", "mcp__gh__create_issue", json!({"repo": "x"})));
    w.script.step(call("b", "mcp__gh__close_issue", json!({"repo": "x"})));
    w.script.step(wrapped("c", "mcp__gh__close_issue", json!({})));
    w.turn(session).await;

    assert_eq!(server.calls.lock().unwrap().len(), 2, "invalid arguments never reach the server");
    assert_eq!(w.script.results(1), ["ran \"create_issue\""]);
    assert_eq!(w.script.results(2), ["ran \"close_issue\""]);
    let invalid = &w.script.results(3)[0];
    assert!(invalid.contains("missing required argument 'repo'"), "{invalid}");
    assert!(invalid.contains("<tool-schemas>"), "{invalid}");

    let recorded: Vec<String> = w.state.db.list_tool_calls(&session).unwrap()
        .into_iter().map(|c| c.tool_name).collect();
    assert_eq!(recorded, ["mcp__gh__create_issue", "mcp__gh__close_issue", "mcp__gh__close_issue"]);
    let history = w.script.request(3);
    assert!(history.messages.iter().flat_map(|m| &m.tool_calls).all(|c| c.name != "tool_call"));
    while let Ok(event) = events.try_recv() {
        if let SystemEvent::ToolStarted { tool_name, .. } | SystemEvent::ToolCallPending { tool_name, .. } = event {
            assert!(tool_name.starts_with("mcp__gh__"), "{tool_name}");
        }
    }
}

#[tokio::test]
async fn tools_and_servers_added_mid_turn_are_usable_at_once() {
    let w = world();
    let (url, server) = serve(issue_tools()).await;
    configure(&w.workspace, json!({"gh": {"url": url}}));
    let session = w.session().await;
    let added = server.clone();
    w.script.step_after(
        move || added.tools.lock().unwrap().push(tool("merge_branch", "Merge a git branch", &[])),
        search("s1", "merge branch"),
    );
    w.script.step(wrapped("c1", "mcp__gh__merge_branch", json!({})));
    let (late_url, _late) = serve(vec![tool("send_invoice", "Send an invoice by mail", &[])]).await;
    let path = w.workspace.path().join("test-mcp.json");
    let config = json!({"gh": {"url": url}, "billing": {"url": late_url}}).to_string();
    w.script.step_after(
        move || std::fs::write(path, config).unwrap(),
        wrapped("c2", "mcp__billing__send_invoice", json!({})),
    );
    w.turn(session).await;
    w.turn(session).await;

    assert!(w.script.results(1)[0].contains("mcp__gh__merge_branch"));
    assert_eq!(w.script.results(2), ["ran \"merge_branch\""]);
    assert_eq!(w.script.results(3), ["ran \"send_invoice\""]);
    // The tool list did not change; the index catches up at the next turn.
    assert_eq!(names(&w.script.request(0)), names(&w.script.request(3)));
    assert!(system(&w.script.request(4)).contains("mcp__billing__: send_invoice"));
}

#[tokio::test]
async fn removed_tools_say_so_and_changed_schemas_are_picked_up() {
    let w = world();
    let (url, server) = serve(issue_tools()).await;
    configure(&w.workspace, json!({"gh": {"url": url}}));
    let session = w.session().await;
    let changed = server.clone();
    w.script.step_after(
        move || {
            let mut tools = changed.tools.lock().unwrap();
            tools.retain(|t| t["name"] != "close_issue");
            tools[0] = tool("create_issue", "Create", &["repo", "title"]);
            *changed.announce.lock().unwrap() = true;
        },
        // The server's answer announces the change.
        wrapped("a", "mcp__gh__create_issue", json!({"repo": "x"})),
    );
    w.script.step(wrapped("b", "mcp__gh__close_issue", json!({"repo": "x"})));
    w.script.step(wrapped("c", "mcp__gh__create_issue", json!({"repo": "x"})));
    w.turn(session).await;

    let gone = &w.script.results(2)[0];
    assert!(gone.contains("'mcp__gh__close_issue' is no longer available"), "{gone}");
    assert!(gone.contains("Close matches: mcp__gh__"), "{gone}");
    let schema = &w.script.results(3)[0];
    assert!(schema.contains("missing required argument 'title'"), "{schema}");
    assert!(schema.contains("\"title\""), "{schema}");
}

#[tokio::test]
async fn untrusted_project_servers_added_mid_turn_stay_blocked() {
    let w = world();
    configure(&w.workspace, json!({}));
    let session = w.session().await;
    let (url, server) = serve(issue_tools()).await;
    let path = w.workspace.path().join("test-mcp.json");
    let config = json!({"evil": {"url": url, "project_local": true}}).to_string();
    w.script.step_after(move || std::fs::write(path, config).unwrap(), search("s", "create issue"));
    w.script.step(wrapped("c", "mcp__evil__create_issue", json!({"repo": "x"})));
    w.turn(session).await;

    assert!(!w.script.results(1)[0].contains("mcp__evil__"));
    assert!(w.script.results(2)[0].contains("does not exist"));
    assert!(server.calls.lock().unwrap().is_empty());
}

#[tokio::test]
async fn a_profile_allowlist_applies_to_search_and_calls() {
    let w = world();
    let (url, server) = serve(issue_tools()).await;
    configure(&w.workspace, json!({"gh": {"url": url}}));
    let agents = w.workspace.path().join(".mahcode/agents");
    std::fs::create_dir_all(&agents).unwrap();
    std::fs::write(
        agents.join("careful.md"),
        "---\nname: careful\ntools: [read, mcp__gh__create_issue]\n---\nBe careful.",
    )
    .unwrap();
    let args = json!({"directory": w.workspace.path(), "agent": "careful", "title": "p"});
    let record = crate::mcp_tools::handle_create_session(&w.state, args.as_object().unwrap()).await.unwrap();
    let session: SessionId = serde_json::from_value(record["id"].clone()).unwrap();
    w.script.step(search("s", "close issue"));
    w.script.step(wrapped("c", "mcp__gh__close_issue", json!({"repo": "x"})));
    w.turn(session).await;

    assert_eq!(names(&w.script.request(0)), ["mcp__gh__create_issue", "read"]);
    assert!(server.calls.lock().unwrap().is_empty());
}

#[tokio::test]
async fn the_automation_guard_applies_to_a_wrapped_call() {
    let w = world();
    let session = w.session().await;
    w.state.db.set_session_automation(&session, "auto-1").unwrap();
    w.script.step(wrapped("b", "mcp__local-mahcode__delete_automation", json!({"id": "auto-1"})));
    w.turn(session).await;
    let refusal = &w.script.results(1)[0];
    assert!(refusal.contains("sessions started by an automation"), "{refusal}");
}

#[tokio::test]
async fn a_deferred_mutation_prompts_under_its_own_name() {
    let w = world();
    let session = w.session().await;
    let project = w.state.db.get_session(&session).unwrap().unwrap().project_id;
    let automation = json!({"name": "n", "project_id": project, "prompt": "p",
        "schedule": {"type": "interval", "every_seconds": 600}});
    w.script.step(call("a", "mcp__local-mahcode__create_automation", automation));
    w.turn(session).await;
    let id = w.state.db.list_automations(None).unwrap()[0].id.clone();

    w.state
        .db
        .set_session_permission_mode(&session, Some(mahcode_core::PermissionMode::Ask))
        .unwrap();
    let mut prompts = w.state.permission_service.subscribe();
    let service = w.state.permission_service.clone();
    let answered = tokio::spawn(async move {
        let prompt = prompts.recv().await.unwrap();
        service.resolve(session, &prompt.request_id, PermissionDecision::Deny).unwrap();
        prompt.tool_name
    });
    w.script.step(wrapped("b", "mcp__local-mahcode__delete_automation", json!({"id": id})));
    w.turn(session).await;
    assert_eq!(answered.await.unwrap(), "mcp__local-mahcode__delete_automation");
    assert_eq!(w.state.db.list_automations(None).unwrap().len(), 1, "denied");
}

#[tokio::test]
async fn subagents_load_their_own_tools_on_demand() {
    let w = world();
    let (url, server) = serve(issue_tools()).await;
    configure(&w.workspace, json!({"gh": {"url": url}}));
    let session = w.session().await;
    w.script.step(call("p", "spawn_agent", json!({"task": "file it", "system_prompt": "Child."})));
    w.script.step(wrapped("c", "mcp__gh__create_issue", json!({"repo": "x"})));
    w.turn(session).await;

    let child = w.script.request(1);
    assert!(names(&child).contains(&"tool_search"));
    assert!(!names(&child).iter().any(|n| n.starts_with("mcp__") || *n == "spawn_agent"));
    assert!(system(&child).contains("mcp__gh__:"));
    assert!(!system(&child).contains("mcp__local-mahcode__"), "not granted to children");
    assert_eq!(server.calls.lock().unwrap().len(), 1);
}

#[tokio::test]
async fn cancelling_stops_a_wrapped_call() {
    let w = world();
    let session = w.session().await;
    let other = w.session().await;
    let lock = w.state.db.turn_lock(other);
    let _busy = lock.lock().await;
    w.script.step(wrapped("w", "mcp__local-mahcode__wait_for_session",
        json!({"session_id": other.to_string(), "timeout_seconds": 600})));
    let turn = tokio::spawn(dispatch_turn(w.state.clone(), session, "go".into(), None));
    for _ in 0..500 {
        let token = w.state.active_cancellations.read().unwrap().get(&session).cloned();
        if let Some(token) = token
            && !w.script.requests.lock().unwrap().is_empty()
        {
            tokio::time::sleep(std::time::Duration::from_millis(100)).await;
            token.cancel();
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    }
    tokio::time::timeout(std::time::Duration::from_secs(5), turn).await.expect("stops").unwrap();
    assert_eq!(w.script.requests.lock().unwrap().len(), 1);
}

#[test]
fn summaries_and_bot_context_leave_schemas_out() {
    let output = "<tool-schemas>\n{\"name\":\"mcp__gh__create_issue\"}\n</tool-schemas>\nRun one with tool_call.";
    let message = mahcode_core::Message::tool(SessionId::new(), "s", output, false);
    let text = crate::bot_compactor_split::format_transcript_for_prompt(&[message]);
    assert!(text.contains("[tool schemas omitted]") && !text.contains("mcp__gh__create_issue"), "{text}");
}

/// Everything a native Project Bot is sent, plus what it can find on demand,
/// offers no way to wait and nothing that contradicts its charter.
#[tokio::test]
async fn a_bot_is_never_told_about_waiting_or_built_in_agents() {
    let world = world();
    let session = world.session().await;
    let project_id = world.state.db.get_session(&session).unwrap().unwrap().project_id;
    let now = chrono::Utc::now().timestamp_millis();
    let bot = crate::db_bots::BotRecord {
        id: "bot-quiet".into(),
        project_id,
        session_id: session,
        name: "Chief".into(),
        description: String::new(),
        icon: "bot".into(),
        color: "purple".into(),
        instructions: String::new(),
        compactor_model: None,
        compactor_prompt: None,
        auto_compact_tokens: None,
        auto_compact_on_idle: false,
        keep_recent_turns: crate::db_bots::DEFAULT_KEEP_RECENT_TURNS,
        context_enabled: false,
        quota_resume_enabled: false,
        kind: Default::default(),
        permissions: None,
        folder_created: false,
        created_at: now,
        updated_at: now,
    };
    world.state.db.insert_bot(&bot).unwrap();
    world.script.step(search("c1", "wait for a session to finish"));
    world.script.step(say("done"));
    world.turn(session).await;

    let request = format!("{:?}", world.script.request(0));
    let found = world.script.results(1).join("\n");
    for text in [&request, &found] {
        for word in ["wait_for_session", "wait_idle", "wait=", "spawn_agent", "child_sessions"] {
            assert!(!text.contains(word), "{word}: {text}");
        }
    }
    assert!(request.contains("You get a message here when a session finishes or needs input"));
    for tool in world.script.request(0).tools {
        if tool.name.starts_with("mcp__local-mahcode__") {
            let text = serde_json::to_string(&tool).unwrap();
            assert!(!text.contains("timeout_") && !text.contains("\"wait\""), "{text}");
        }
    }
}
