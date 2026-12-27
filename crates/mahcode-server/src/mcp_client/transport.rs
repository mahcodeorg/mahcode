use std::collections::BTreeMap;
use std::collections::HashSet;
use std::process::Stdio;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use mahcode_core::ScrubSensitiveEnv;
use serde_json::{Value, json};
use tokio::io::{AsyncBufRead, AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::process::{Child, Command};

use super::config::{McpServerConfig, ServerTransport};

static REQUEST_ID: AtomicU64 = AtomicU64::new(1);

const MAX_HTTP_RESPONSE_BYTES: usize = 8 * 1024 * 1024;
const MAX_STDIO_LINE_BYTES: usize = 8 * 1024 * 1024;
const MAX_TOOL_CATALOG_BYTES: usize = 8 * 1024 * 1024;
const MAX_TOOL_CATALOG_TOOLS: usize = 10_000;

pub(super) struct McpConnection(ConnectedTransport, ListChanged);

/// Set when a server announces `notifications/tools/list_changed`.
pub(super) type ListChanged = Arc<AtomicBool>;

const LIST_CHANGED: &str = "notifications/tools/list_changed";

enum ConnectedTransport {
    Stdio(Box<StdioClient>),
    Http(Box<HttpClient>),
}

impl McpConnection {
    pub(super) async fn connect(config: &McpServerConfig) -> Result<(Self, Vec<Value>), String> {
        let changed = ListChanged::default();
        let mut connection = Self(match &config.transport {
            ServerTransport::Stdio {
                command,
                args,
                env,
                cwd,
            } => ConnectedTransport::Stdio(Box::new(
                StdioClient::start(command, args, env, cwd.as_deref(), Arc::clone(&changed)).await?,
            )),
            ServerTransport::Http { url, headers } => ConnectedTransport::Http(Box::new(
                HttpClient::new(url, headers, Arc::clone(&changed))?,
            )),
            ServerTransport::Unsupported(reason) => return Err(reason.clone()),
        }, changed);
        connection.initialize().await?;
        let tools = connection.list_tools().await?;
        Ok((connection, tools))
    }

    async fn initialize(&mut self) -> Result<(), String> {
        let init = json!({
            "protocolVersion": "2025-11-25",
            "capabilities": {},
            "clientInfo": {"name": "mahcode", "version": env!("CARGO_PKG_VERSION")}
        });
        let result = self.request("initialize", init).await?;
        if let ConnectedTransport::Http(client) = &mut self.0 {
            let version = result
                .get("protocolVersion")
                .and_then(Value::as_str)
                .ok_or("MCP initialize response has no protocol version")?;
            client.protocol_version = Some(version.to_owned());
        }
        self.notify("notifications/initialized", json!({})).await
    }

    /// The flag raised by the server's `tools/list_changed` notifications.
    pub(super) fn list_changed(&self) -> ListChanged {
        Arc::clone(&self.1)
    }

    pub(super) async fn list_tools(&mut self) -> Result<Vec<Value>, String> {
        let mut all = Vec::new();
        let mut catalog_bytes = 0;
        let mut cursor: Option<String> = None;
        let mut seen_cursors = HashSet::new();
        loop {
            if seen_cursors.len() >= 100 {
                return Err("tools/list exceeded 100 pages".into());
            }
            let params = cursor
                .as_ref()
                .map(|c| json!({"cursor":c}))
                .unwrap_or_else(|| json!({}));
            let result = self.request("tools/list", params).await?;
            let page = result
                .get("tools")
                .and_then(Value::as_array)
                .ok_or("tools/list returned no tools array")?;
            append_tool_page(
                &mut all,
                &mut catalog_bytes,
                page,
                MAX_TOOL_CATALOG_BYTES,
                MAX_TOOL_CATALOG_TOOLS,
            )?;
            cursor = result
                .get("nextCursor")
                .and_then(Value::as_str)
                .map(str::to_owned);
            if cursor
                .as_ref()
                .is_some_and(|value| !seen_cursors.insert(value.clone()))
            {
                return Err("tools/list repeated a pagination cursor".into());
            }
            if cursor.is_none() {
                return Ok(all);
            }
        }
    }

    pub(super) async fn call_tool(
        &mut self,
        tool_name: &str,
        arguments: Value,
    ) -> Result<Value, String> {
        self.request(
            "tools/call",
            json!({"name":tool_name, "arguments":arguments}),
        )
        .await
    }

    async fn notify(&mut self, method: &str, params: Value) -> Result<(), String> {
        match &mut self.0 {
            ConnectedTransport::Stdio(client) => client.notify(method, params).await,
            ConnectedTransport::Http(client) => client.notify(method, params).await,
        }
    }

    async fn request(&mut self, method: &str, params: Value) -> Result<Value, String> {
        match &mut self.0 {
            ConnectedTransport::Stdio(client) => client.request(method, params).await,
            ConnectedTransport::Http(client) => client.request(method, params).await,
        }
    }
}

struct StdioClient {
    child: Child,
    tree_guard: crate::child_tree::ChildTreeGuard,
    input: tokio::process::ChildStdin,
    output: BufReader<tokio::process::ChildStdout>,
    changed: ListChanged,
}

impl StdioClient {
    async fn start(
        command: &str,
        args: &[String],
        env: &BTreeMap<String, String>,
        cwd: Option<&std::path::Path>,
        changed: ListChanged,
    ) -> Result<Self, String> {
        let mut process = Command::new(command);
        // Scrub inherited daemon secrets first; explicitly configured `env`
        // values below are applied afterwards and therefore still reach the
        // server.
        process
            .scrub_sensitive_env()
            .env(mahcode_core::env_scrub::TOOL_PROCESS_ENV, "1")
            .args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .kill_on_drop(true);
        process.envs(env);
        if let Some(cwd) = cwd {
            process.current_dir(cwd);
        }
        crate::child_tree::prepare(&mut process);
        let mut child = process
            .spawn()
            .map_err(|_| "failed to start stdio MCP server".to_string())?;
        let tree_guard = crate::child_tree::adopt(&mut child)
            .map_err(|_| "failed to start stdio MCP server".to_string())?;
        let input = child
            .stdin
            .take()
            .ok_or("stdio MCP server stdin unavailable")?;
        let output = child
            .stdout
            .take()
            .ok_or("stdio MCP server stdout unavailable")?;
        Ok(Self {
            child,
            tree_guard,
            input,
            output: BufReader::new(output),
            changed,
        })
    }

    async fn notify(&mut self, method: &str, params: Value) -> Result<(), String> {
        let request = json!({"jsonrpc":"2.0", "method":method, "params":params});
        let mut bytes =
            serde_json::to_vec(&request).map_err(|_| "failed to encode MCP notification")?;
        bytes.push(b'\n');
        self.input
            .write_all(&bytes)
            .await
            .map_err(|_| "failed to write MCP notification")?;
        self.input
            .flush()
            .await
            .map_err(|_| "failed to flush MCP notification".to_string())
    }

    async fn request(&mut self, method: &str, params: Value) -> Result<Value, String> {
        let id = REQUEST_ID.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let request = json!({"jsonrpc":"2.0", "id":id, "method":method, "params":params});
        let mut bytes = serde_json::to_vec(&request).map_err(|_| "failed to encode MCP request")?;
        bytes.push(b'\n');
        self.input
            .write_all(&bytes)
            .await
            .map_err(|_| "failed to write MCP request")?;
        self.input
            .flush()
            .await
            .map_err(|_| "failed to flush MCP request")?;
        let response = tokio::time::timeout(std::time::Duration::from_secs(20), async {
            loop {
                let Some(line) = read_bounded_line(&mut self.output, MAX_STDIO_LINE_BYTES)
                    .await
                    .map_err(|_| "failed to read MCP server output")?
                else {
                    return Err("stdio MCP server closed its output".to_string());
                };
                let line =
                    String::from_utf8(line).map_err(|_| "failed to read MCP server output")?;
                let Ok(value) = serde_json::from_str::<Value>(&line) else {
                    continue;
                };
                if value.get("method").and_then(Value::as_str) == Some(LIST_CHANGED) {
                    self.changed.store(true, Ordering::Relaxed);
                }
                if value.get("id").and_then(Value::as_u64) != Some(id) {
                    continue;
                }
                return parse_rpc_result(value);
            }
        })
        .await
        .map_err(|_| "stdio MCP server timed out".to_string())??;
        Ok(response)
    }
}

impl Drop for StdioClient {
    fn drop(&mut self) {
        self.tree_guard.kill();
        let _ = self.child.start_kill();
    }
}

fn append_tool_page(
    catalog: &mut Vec<Value>,
    catalog_bytes: &mut usize,
    page: &[Value],
    max_bytes: usize,
    max_tools: usize,
) -> Result<(), String> {
    if page.len() > max_tools.saturating_sub(catalog.len()) {
        return Err(format!("tools/list exceeded {max_tools} tools"));
    }
    let page_bytes = page.iter().try_fold(0_usize, |total, tool| {
        let bytes = serde_json::to_vec(tool)
            .map_err(|_| "failed to encode MCP tool definition")?
            .len();
        total
            .checked_add(bytes)
            .ok_or_else(|| "tools/list catalog exceeded configured byte limit".to_string())
    })?;
    if page_bytes > max_bytes.saturating_sub(*catalog_bytes) {
        return Err(format!("tools/list catalog exceeded {max_bytes} bytes"));
    }
    *catalog_bytes += page_bytes;
    catalog.extend(page.iter().cloned());
    Ok(())
}

async fn read_bounded_line<R>(reader: &mut R, max_bytes: usize) -> std::io::Result<Option<Vec<u8>>>
where
    R: AsyncBufRead + Unpin,
{
    let mut line = Vec::new();
    loop {
        let available = reader.fill_buf().await?;
        if available.is_empty() {
            return if line.is_empty() {
                Ok(None)
            } else {
                Ok(Some(line))
            };
        }
        let segment_len = available
            .iter()
            .position(|byte| *byte == b'\n')
            .map_or(available.len(), |index| index + 1);
        if segment_len > max_bytes.saturating_sub(line.len()) {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                "MCP response line exceeded configured limit",
            ));
        }
        let has_newline = available.get(segment_len - 1) == Some(&b'\n');
        line.extend_from_slice(&available[..segment_len]);
        reader.consume(segment_len);
        if has_newline {
            return Ok(Some(line));
        }
    }
}

struct HttpClient {
    client: reqwest::Client,
    url: String,
    headers: reqwest::header::HeaderMap,
    session_id: Option<String>,
    protocol_version: Option<String>,
    changed: ListChanged,
}

impl HttpClient {
    fn new(
        url: &str,
        configured_headers: &BTreeMap<String, String>,
        changed: ListChanged,
    ) -> Result<Self, String> {
        let mut headers = reqwest::header::HeaderMap::new();
        headers.insert(
            reqwest::header::ACCEPT,
            "application/json, text/event-stream"
                .parse()
                .expect("constant header"),
        );
        for (name, value) in configured_headers {
            let name = reqwest::header::HeaderName::from_bytes(name.as_bytes())
                .map_err(|_| "invalid MCP HTTP header name")?;
            let value = reqwest::header::HeaderValue::from_str(value)
                .map_err(|_| "invalid MCP HTTP header value")?;
            headers.insert(name, value);
        }
        let client = reqwest::Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .timeout(std::time::Duration::from_secs(30))
            .build()
            .map_err(|_| "failed to initialize MCP HTTP client")?;
        Ok(Self {
            client,
            url: url.to_owned(),
            headers,
            session_id: None,
            protocol_version: None,
            changed,
        })
    }

    async fn notify(&mut self, method: &str, params: Value) -> Result<(), String> {
        let request = json!({"jsonrpc":"2.0", "method":method, "params":params});
        self.post(request).await.map(|_| ())
    }

    async fn request(&mut self, method: &str, params: Value) -> Result<Value, String> {
        let id = REQUEST_ID.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let request = json!({"jsonrpc":"2.0", "id":id, "method":method, "params":params});
        let response = self.post(request).await?;
        parse_rpc_result(response)
    }

    async fn post(&mut self, request: Value) -> Result<Value, String> {
        let request_id = request.get("id").cloned();
        let mut builder = self
            .client
            .post(&self.url)
            .headers(self.headers.clone())
            .json(&request);
        if let Some(id) = &self.session_id {
            builder = builder.header("Mcp-Session-Id", id);
        }
        if let Some(version) = &self.protocol_version {
            builder = builder.header("MCP-Protocol-Version", version);
        }
        let response = builder
            .send()
            .await
            .map_err(|_| "MCP HTTP request failed".to_string())?;
        if let Some(id) = response
            .headers()
            .get("Mcp-Session-Id")
            .and_then(|h| h.to_str().ok())
        {
            self.session_id = Some(id.to_owned());
        }
        let status = response.status();
        if status == reqwest::StatusCode::ACCEPTED {
            return Ok(Value::Null);
        }
        if !status.is_success() {
            return Err(format!("MCP HTTP server returned status {status}"));
        }
        let content_type = response
            .headers()
            .get(reqwest::header::CONTENT_TYPE)
            .and_then(|h| h.to_str().ok())
            .unwrap_or("")
            .to_ascii_lowercase();
        let body = read_bounded_response(response).await?;
        if body.is_empty() {
            return Ok(Value::Null);
        }
        if content_type.contains("text/event-stream") {
            if body.contains(LIST_CHANGED) {
                self.changed.store(true, Ordering::Relaxed);
            }
            parse_sse_response(&body, request_id.as_ref())
        } else {
            serde_json::from_str(&body).map_err(|_| "invalid JSON from MCP HTTP server".to_string())
        }
    }
}

async fn read_bounded_response(mut response: reqwest::Response) -> Result<String, String> {
    let mut body = Vec::new();
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|_| "failed to read MCP HTTP response")?
    {
        if chunk.len() > MAX_HTTP_RESPONSE_BYTES.saturating_sub(body.len()) {
            return Err("MCP HTTP response exceeded 8 MiB".into());
        }
        body.extend_from_slice(&chunk);
    }
    String::from_utf8(body).map_err(|_| "MCP HTTP response was not valid UTF-8".into())
}

impl Drop for HttpClient {
    fn drop(&mut self) {
        let Some(session_id) = self.session_id.take() else {
            return;
        };
        let client = self.client.clone();
        let url = self.url.clone();
        let headers = self.headers.clone();
        if let Ok(runtime) = tokio::runtime::Handle::try_current() {
            runtime.spawn(async move {
                let _ = client
                    .delete(url)
                    .headers(headers)
                    .header("Mcp-Session-Id", session_id)
                    .send()
                    .await;
            });
        }
    }
}

pub(super) fn parse_sse_response(body: &str, request_id: Option<&Value>) -> Result<Value, String> {
    let normalized = body.replace("\r\n", "\n");
    let mut candidates = Vec::new();
    for event in normalized.split("\n\n") {
        let data = event
            .lines()
            .filter_map(|line| line.strip_prefix("data:"))
            .map(str::trim_start)
            .collect::<Vec<_>>()
            .join("\n");
        if data.is_empty() || data == "[DONE]" {
            continue;
        }
        let value = serde_json::from_str::<Value>(&data)
            .map_err(|_| "invalid JSON in MCP event stream".to_string())?;
        if request_id.is_some_and(|id| value.get("id") == Some(id)) {
            return Ok(value);
        }
        candidates.push(value);
    }
    if request_id.is_none() {
        return candidates
            .into_iter()
            .next()
            .ok_or_else(|| "MCP event stream contained no data".into());
    }
    Err("MCP event stream contained no response for the request".into())
}

fn parse_rpc_result(response: Value) -> Result<Value, String> {
    if let Some(error) = response.get("error") {
        let code = error.get("code").and_then(Value::as_i64).unwrap_or(0);
        return Err(format!("MCP JSON-RPC error {code}"));
    }
    response
        .get("result")
        .cloned()
        .ok_or_else(|| "MCP JSON-RPC response has no result".into())
}

#[cfg(test)]
#[path = "transport_tests.rs"]
mod transport_tests;
