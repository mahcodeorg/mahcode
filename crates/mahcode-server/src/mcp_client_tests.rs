use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use axum::{
    Json, Router,
    extract::State,
    http::{HeaderMap, HeaderName, HeaderValue, StatusCode},
    response::{IntoResponse, Response},
    routing::post,
};
use mahcode_core::tool::{AsyncTool, ToolContext};
use serde_json::{Value, json};

use super::config::{McpServerConfig, ServerTransport};
use super::transport::McpConnection;

#[derive(Clone, Default)]
struct HttpFixture(Arc<Mutex<Vec<RecordedRequest>>>);

type RecordedRequest = (Value, bool, Option<String>);

async fn http_fixture(
    State(state): State<HttpFixture>,
    headers: HeaderMap,
    Json(request): Json<Value>,
) -> Response {
    let has_session = headers.contains_key("Mcp-Session-Id");
    let protocol_version = headers
        .get("MCP-Protocol-Version")
        .and_then(|value| value.to_str().ok())
        .map(str::to_owned);
    state
        .0
        .lock()
        .unwrap()
        .push((request.clone(), has_session, protocol_version));
    let id = request.get("id").cloned().unwrap_or(Value::Null);
    let method = request.get("method").and_then(Value::as_str).unwrap_or("");
    let result = match method {
        "initialize" => {
            json!({"protocolVersion":"2025-11-25", "capabilities":{"tools":{}}, "serverInfo":{"name":"fixture","version":"1"}})
        }
        "tools/list" => {
            json!({"tools":[{"name":"echo","description":"fixture echo","inputSchema":{"type":"object","properties":{"value":{"type":"string"}}}}]})
        }
        "tools/call" if request.pointer("/params/name").and_then(Value::as_str) == Some("bad") => {
            return Json(
                json!({"jsonrpc":"2.0","id":id,"error":{"code":-32000,"message":"fixture failure"}}),
            ).into_response();
        }
        "tools/call" => json!({"content":[{"type":"text","text":"http result"}]}),
        _ => {
            return Json(
                json!({"jsonrpc":"2.0","id":id,"error":{"code":-32601,"message":"missing"}}),
            )
            .into_response();
        }
    };
    let mut response = Json(json!({"jsonrpc":"2.0","id":id,"result":result})).into_response();
    response.headers_mut().insert(
        HeaderName::from_static("mcp-session-id"),
        HeaderValue::from_static("fixture-session"),
    );
    response
}

async fn http_fixture_delete(State(state): State<HttpFixture>, headers: HeaderMap) -> StatusCode {
    state.0.lock().unwrap().push((
        json!({"method":"DELETE"}),
        headers.contains_key("Mcp-Session-Id"),
        None,
    ));
    StatusCode::ACCEPTED
}

async fn start_http_fixture() -> (String, HttpFixture, tokio::task::JoinHandle<()>) {
    let state = HttpFixture::default();
    let app = Router::new()
        .route("/mcp", post(http_fixture).delete(http_fixture_delete))
        .with_state(state.clone());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}/mcp", listener.local_addr().unwrap());
    let server = tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });
    (url, state, server)
}

#[tokio::test]
async fn streamable_http_initializes_lists_calls_and_preserves_rpc_errors() {
    let (url, requests, server) = start_http_fixture().await;
    let config = McpServerConfig {
        family: "test".into(),
        name: "fixture".into(),
        source: "test".into(),
        project_local: false,
        enabled: true,
        transport: ServerTransport::Http {
            url,
            headers: BTreeMap::new(),
        },
    };
    let (mut connection, definitions) = McpConnection::connect(&config).await.unwrap();
    assert_eq!(definitions[0]["name"], "echo");
    let result = connection
        .call_tool("echo", json!({"value":"ok"}))
        .await
        .unwrap();
    assert_eq!(
        result.pointer("/content/0/text").and_then(Value::as_str),
        Some("http result")
    );
    let error = connection.call_tool("bad", json!({})).await.unwrap_err();
    assert!(error.contains("JSON-RPC error"));
    let recorded = requests.0.lock().unwrap().clone();
    let methods = recorded
        .iter()
        .filter_map(|(r, _, _)| r.get("method").and_then(Value::as_str))
        .collect::<Vec<_>>();
    assert_eq!(methods.iter().filter(|m| **m == "initialize").count(), 1);
    assert!(methods.contains(&"tools/list"));
    assert!(methods.contains(&"tools/call"));
    assert!(
        recorded
            .iter()
            .skip(1)
            .all(|(_, has_session, _)| *has_session)
    );
    assert!(
        recorded
            .iter()
            .skip(1)
            .all(|(_, _, version)| { version.as_deref() == Some("2025-11-25") })
    );
    drop(connection);
    tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    assert!(
        requests
            .0
            .lock()
            .unwrap()
            .iter()
            .any(|(request, has_session, _)| request["method"] == "DELETE" && *has_session)
    );
    server.abort();
}

#[tokio::test]
async fn stdio_initializes_lists_and_calls_without_shell_interpretation() {
    let executable = std::env::current_exe().unwrap();
    let config = McpServerConfig {
        family: "test".into(),
        name: "stdio-fixture".into(),
        source: "test".into(),
        project_local: false,
        enabled: true,
        transport: ServerTransport::Stdio {
            command: executable.to_string_lossy().into_owned(),
            args: vec![
                "--exact".into(),
                "mcp_client::tests::stdio_fixture_process".into(),
                "--nocapture".into(),
            ],
            env: BTreeMap::from([("MAHCODE_MCP_FIXTURE".into(), "1".into())]),
            cwd: None,
        },
    };
    let (mut connection, definitions) = McpConnection::connect(&config).await.unwrap();
    assert_eq!(definitions[0]["name"], "echo");
    let result = connection.call_tool("echo", json!({})).await.unwrap();
    assert_eq!(
        result.pointer("/content/0/text").and_then(Value::as_str),
        Some("stdio result")
    );
    let error = connection.call_tool("bad", json!({})).await.unwrap_err();
    assert!(error.contains("JSON-RPC error"));
}

#[test]
fn stdio_fixture_process() {
    if std::env::var_os("MAHCODE_MCP_FIXTURE").is_none() {
        return;
    }
    use std::io::{BufRead, Write};
    let stdin = std::io::stdin();
    let mut stdout = std::io::stdout().lock();
    for line in stdin.lock().lines().map_while(Result::ok) {
        let Ok(request) = serde_json::from_str::<Value>(&line) else {
            continue;
        };
        let Some(id) = request.get("id") else {
            continue;
        };
        let method = request.get("method").and_then(Value::as_str).unwrap_or("");
        let result = match method {
            "initialize" => {
                json!({"protocolVersion":"2025-11-25","capabilities":{"tools":{}},"serverInfo":{"name":"fixture","version":"1"}})
            }
            "tools/list" => json!({"tools":[{"name":"echo","inputSchema":{"type":"object"}}]}),
            "tools/call"
                if request.pointer("/params/name").and_then(Value::as_str) == Some("bad") =>
            {
                let response = json!({"jsonrpc":"2.0","id":id,"error":{"code":-32000,"message":"fixture failure"}});
                writeln!(stdout, "{response}").unwrap();
                stdout.flush().unwrap();
                continue;
            }
            "tools/call" => json!({"content":[{"type":"text","text":"stdio result"}]}),
            _ => continue,
        };
        let response = json!({"jsonrpc":"2.0","id":id,"result":result});
        writeln!(stdout, "{response}").unwrap();
        stdout.flush().unwrap();
    }
}

#[tokio::test]
async fn discovered_remote_tools_are_wrapped_as_agent_tools() {
    let (url, _requests, server) = start_http_fixture().await;
    let config = McpServerConfig {
        family: "test".into(),
        name: "fixture".into(),
        source: "test".into(),
        project_local: false,
        enabled: true,
        transport: ServerTransport::Http {
            url,
            headers: BTreeMap::new(),
        },
    };
    let (connection, definitions) = McpConnection::connect(&config).await.unwrap();
    assert_eq!(definitions[0]["name"], "echo");
    let tool = super::McpRemoteTool {
        name: "mcp__test__fixture__echo".into(),
        description: "fixture".into(),
        parameters: definitions[0]["inputSchema"].clone(),
        connection: Arc::new(tokio::sync::Mutex::new(connection)),
        remote_name: "echo".into(),
    };
    let ctx = ToolContext::new(
        mahcode_core::SessionId(uuid::Uuid::new_v4()),
        mahcode_core::MessageId(uuid::Uuid::new_v4()),
        std::env::current_dir().unwrap(),
    );
    let result = tool.execute(&ctx, "call-id", json!({})).await.unwrap();
    assert_eq!(result.call_id, "call-id");
    assert_eq!(result.output, "http result");
    server.abort();
}

#[test]
fn event_stream_selects_the_matching_json_rpc_response() {
    let expected_id = json!(42);
    let body = concat!(
        "event: notification\r\n",
        "data: {\"jsonrpc\":\"2.0\",\"method\":\"notifications/tools/list_changed\"}\r\n\r\n",
        "event: message\r\n",
        "data: {\"jsonrpc\":\"2.0\",\"id\":42,\"result\":{\"tools\":[]}}\r\n\r\n"
    );
    let parsed = super::transport::parse_sse_response(body, Some(&expected_id)).unwrap();
    assert_eq!(parsed["id"], expected_id);
    assert_eq!(parsed["result"]["tools"], json!([]));
}
