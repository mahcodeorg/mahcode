use std::process::Stdio;
use std::sync::atomic::{AtomicU64, Ordering};

use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::process::{Child, ChildStdin, ChildStdout, Command};

use mahcode_core::ScrubSensitiveEnv;

use super::installer::configure_library_path;

static REQUEST_ID: AtomicU64 = AtomicU64::new(1);
const MAX_RPC_LINE: usize = 16 * 1024 * 1024;
const REQUIRED_TOOLS: [&str; 4] = ["web_search", "web_fetch", "web_crawl", "web_screenshot"];

pub(super) struct DonsetchClient {
    child: Child,
    tree_guard: crate::child_tree::ChildTreeGuard,
    input: ChildStdin,
    output: BufReader<ChildStdout>,
}

pub(super) struct ClientCallError {
    pub(super) message: String,
    pub(super) retire_connection: bool,
}

impl DonsetchClient {
    pub(super) async fn start(binary: &std::path::Path) -> Result<Self, String> {
        let mut command = Command::new(binary);
        command
            .scrub_sensitive_env()
            .arg("mcp")
            .env("DONSETCH_BROWSER_BACKEND", "headless")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .kill_on_drop(true);
        configure_library_path(&mut command, binary);
        crate::child_tree::prepare(&mut command);
        let mut child = command
            .spawn()
            .map_err(|_| "could not start managed DonSeTch process".to_string())?;
        let tree_guard = crate::child_tree::adopt(&mut child)
            .map_err(|_| "could not start managed DonSeTch process".to_string())?;
        let input = child.stdin.take().ok_or("DonSeTch stdin unavailable")?;
        let output = child.stdout.take().ok_or("DonSeTch stdout unavailable")?;
        let mut client = Self {
            child,
            tree_guard,
            input,
            output: BufReader::new(output),
        };
        let init = json!({
            "protocolVersion":"2025-03-26",
            "capabilities":{},
            "clientInfo":{"name":"mahcode-web-provider","version":env!("CARGO_PKG_VERSION")}
        });
        let response = client.request("initialize", init, 20).await?;
        if response.get("protocolVersion").and_then(Value::as_str) != Some("2025-03-26") {
            return Err("DonSeTch did not negotiate MCP protocol 2025-03-26".into());
        }
        client
            .notify("notifications/initialized", json!({}))
            .await?;
        let listed = client.request("tools/list", json!({}), 20).await?;
        let tools = listed
            .get("tools")
            .and_then(Value::as_array)
            .ok_or("DonSeTch tools/list response had no tools array")?;
        for required in REQUIRED_TOOLS {
            if !tools
                .iter()
                .any(|tool| tool.get("name").and_then(Value::as_str) == Some(required))
            {
                return Err(format!("DonSeTch is missing required tool {required}"));
            }
        }
        Ok(client)
    }

    pub(super) async fn call(
        &mut self,
        name: &str,
        arguments: Value,
        deadline_seconds: u64,
    ) -> Result<Value, ClientCallError> {
        if !REQUIRED_TOOLS.contains(&name) {
            return Err(ClientCallError {
                message: "unsupported private DonSeTch operation".into(),
                retire_connection: false,
            });
        }
        let result = self
            .request(
                "tools/call",
                json!({"name":name,"arguments":arguments}),
                deadline_seconds,
            )
            .await
            .map_err(|message| ClientCallError {
                message,
                retire_connection: true,
            })?;
        if result.get("isError").and_then(Value::as_bool) == Some(true) {
            return Err(ClientCallError {
                message: "DonSeTch web operation failed".into(),
                retire_connection: false,
            });
        }
        Ok(result)
    }

    async fn notify(&mut self, method: &str, params: Value) -> Result<(), String> {
        let mut bytes =
            serde_json::to_vec(&json!({"jsonrpc":"2.0","method":method,"params":params}))
                .map_err(|_| "could not encode DonSeTch notification")?;
        bytes.push(b'\n');
        self.input
            .write_all(&bytes)
            .await
            .map_err(|_| "failed to write DonSeTch notification")?;
        self.input
            .flush()
            .await
            .map_err(|_| "failed to flush DonSeTch notification".into())
    }

    async fn request(
        &mut self,
        method: &str,
        params: Value,
        deadline_seconds: u64,
    ) -> Result<Value, String> {
        let id = REQUEST_ID.fetch_add(1, Ordering::Relaxed);
        let mut bytes =
            serde_json::to_vec(&json!({"jsonrpc":"2.0","id":id,"method":method,"params":params}))
                .map_err(|_| "could not encode DonSeTch request")?;
        bytes.push(b'\n');
        self.input
            .write_all(&bytes)
            .await
            .map_err(|_| "failed to write DonSeTch request")?;
        self.input
            .flush()
            .await
            .map_err(|_| "failed to flush DonSeTch request")?;
        let response =
            tokio::time::timeout(std::time::Duration::from_secs(deadline_seconds), async {
                loop {
                    let line = self.read_bounded_line().await?;
                    let value: Value = match serde_json::from_str(&line) {
                        Ok(v) => v,
                        Err(_) => continue,
                    };
                    if value.get("id").and_then(Value::as_u64) != Some(id) {
                        continue;
                    }
                    if let Some(error) = value.get("error") {
                        return Err(format!(
                            "DonSeTch MCP request failed: {}",
                            error.get("code").unwrap_or(&Value::Null)
                        ));
                    }
                    return value
                        .get("result")
                        .cloned()
                        .ok_or_else(|| "DonSeTch response omitted result".into());
                }
            })
            .await
            .map_err(|_| "DonSeTch MCP request timed out".to_string())??;
        Ok(response)
    }

    async fn read_bounded_line(&mut self) -> Result<String, String> {
        let mut line = Vec::new();
        loop {
            let (chunk, consumed, finished) = {
                let available = self
                    .output
                    .fill_buf()
                    .await
                    .map_err(|_| "failed to read DonSeTch response")?;
                if available.is_empty() {
                    return Err("DonSeTch closed its output".into());
                }
                let end = available.iter().position(|byte| *byte == b'\n');
                let consumed = end.map_or(available.len(), |index| index + 1);
                (available[..consumed].to_vec(), consumed, end.is_some())
            };
            if line.len().saturating_add(chunk.len()) > MAX_RPC_LINE {
                return Err("DonSeTch response exceeded size limit".into());
            }
            line.extend_from_slice(&chunk);
            self.output.consume(consumed);
            if finished {
                return String::from_utf8(line)
                    .map_err(|_| "DonSeTch response was not UTF-8".into());
            }
        }
    }
}

impl Drop for DonsetchClient {
    fn drop(&mut self) {
        self.tree_guard.kill();
        let _ = self.child.start_kill();
    }
}
