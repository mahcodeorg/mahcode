mod config;
mod self_ref;
mod status_cache;
mod transport;

use std::path::Path;
use std::sync::Arc;

use config::{discover_configs, project_is_trusted};
use mahcode_core::tool::{AsyncTool, BoxFuture, ToolContext, ToolError};
use mahcode_core::model::ImageAttachment;
use mahcode_core::{ToolDefinition, ToolResult};
use serde_json::{Value, json};
use tracing::{debug, warn};

pub use config::McpServerStatus;
pub use config::set_project_trusted;
pub use self_ref::{SELF_REFERENCE, listen_port, self_granted, set_listen_port};
pub use status_cache::{AUTO_MAX_AGE, McpStatusCache, NOT_STARTED, REFRESH_WINDOW, ReadMode};

const BLOCKED_UNTIL_TRUSTED: &str =
    "blocked until this project is trusted; run `mahcode mcp trust` from the project";

/// Configured MCP servers for a workspace from configuration parsing alone.
///
/// Never connects to a server or spawns a process: enabled servers report
/// [`NOT_STARTED`], disabled and untrusted project-local servers report the
/// same status that [`discover_tools`] would give them.
pub fn configured_statuses(workspace: &Path) -> Vec<McpServerStatus> {
    let (configs, statuses) = discover_configs(workspace);
    classify_configured(configs, statuses, project_is_trusted(workspace))
}

fn classify_configured(
    configs: Vec<config::McpServerConfig>,
    mut statuses: Vec<McpServerStatus>,
    project_trusted: bool,
) -> Vec<McpServerStatus> {
    for config in configs {
        let status = if config.project_local && !project_trusted {
            BLOCKED_UNTIL_TRUSTED
        } else if !config.enabled {
            "disabled"
        } else {
            NOT_STARTED
        };
        statuses.push(McpServerStatus {
            name: config.name,
            source: config.source,
            status: status.into(),
        });
    }
    statuses
}

/// Discover configured MCP servers and their tools for a workspace.
///
/// The returned tools are ready for insertion into a [`ToolRegistry`](mahcode_core::tool::ToolRegistry).
/// Per-server failures remain in `statuses`, with source and failure category
/// only; config values and authentication material are intentionally omitted.
pub async fn discover_tools(workspace: &Path) -> (Vec<Arc<dyn AsyncTool>>, Vec<McpServerStatus>) {
    let (configs, mut statuses) = discover_configs(workspace);
    let project_trusted = project_is_trusted(workspace);
    let mut tools = Vec::new();
    for mut config in configs {
        if config.project_local && !project_trusted {
            statuses.push(McpServerStatus {
                name: config.name,
                source: config.source,
                status: BLOCKED_UNTIL_TRUSTED.into(),
            });
            continue;
        }
        if let config::ServerTransport::Stdio { cwd, .. } = &mut config.transport
            && cwd.is_none()
        {
            *cwd = Some(workspace.to_path_buf());
        }
        if !config.enabled {
            statuses.push(McpServerStatus {
                name: config.name,
                source: config.source,
                status: "disabled".into(),
            });
            continue;
        }
        match transport::McpConnection::connect(&config).await {
            Ok((connection, definitions)) => {
                let connection = Arc::new(tokio::sync::Mutex::new(connection));
                let mut count = 0;
                for definition in definitions {
                    let Some(remote_name) = definition.get("name").and_then(Value::as_str) else {
                        continue;
                    };
                    let exposed_name = format!(
                        "mcp__{}__{}",
                        tool_name_segment(&config.name),
                        tool_name_segment(remote_name)
                    );
                    let description = definition
                        .get("description")
                        .and_then(Value::as_str)
                        .unwrap_or("");
                    let schema = definition
                        .get("inputSchema")
                        .cloned()
                        .unwrap_or_else(|| json!({"type":"object"}));
                    let tool = McpRemoteTool {
                        name: exposed_name,
                        description: format!(
                            "MCP server '{}' tool '{}': {}",
                            config.name, remote_name, description
                        ),
                        parameters: schema,
                        connection: Arc::clone(&connection),
                        remote_name: remote_name.to_owned(),
                    };
                    tools.push(Arc::new(tool) as Arc<dyn AsyncTool>);
                    count += 1;
                }
                statuses.push(McpServerStatus {
                    name: config.name,
                    source: config.source,
                    status: format!("connected; discovered {count} tools"),
                });
            }
            Err(error) => {
                warn!(server = %config.name, source = %config.source, error = %error, "MCP server discovery failed");
                statuses.push(McpServerStatus {
                    name: config.name,
                    source: config.source,
                    status: format!("unavailable: {error}"),
                });
            }
        }
    }
    for status in &statuses {
        debug!(server = %status.name, source = %status.source, status = %status.status, "MCP discovery status");
    }
    (tools, statuses)
}

/// Create a read-only tool exposing redacted per-server discovery results.
pub fn status_tool(statuses: Vec<McpServerStatus>) -> Arc<dyn AsyncTool> {
    Arc::new(McpStatusTool(statuses))
}

struct McpStatusTool(Vec<McpServerStatus>);

impl AsyncTool for McpStatusTool {
    fn name(&self) -> &str {
        "mcp_status"
    }
    fn description(&self) -> &str {
        "Show discovered MCP servers and their connection status. Config values and credentials are omitted."
    }
    fn parameters_schema(&self) -> Value {
        json!({"type":"object", "properties":{}, "additionalProperties":false})
    }

    fn execute<'a>(
        &'a self,
        _ctx: &'a ToolContext,
        call_id: &'a str,
        _params: Value,
    ) -> BoxFuture<'a, Result<ToolResult, ToolError>> {
        Box::pin(async move {
            let output = if self.0.is_empty() {
                "No MCP servers were configured in the supported Codex, OpenCode, or Claude Code locations.".to_owned()
            } else {
                self.0
                    .iter()
                    .map(|server| format!("{} [{}]: {}", server.name, server.source, server.status))
                    .collect::<Vec<_>>()
                    .join("\n")
            };
            Ok(ToolResult {
                call_id: call_id.to_owned(),
                output,
                is_error: false,
                images: Vec::new(),
            })
        })
    }
}

struct McpRemoteTool {
    name: String,
    description: String,
    parameters: Value,
    connection: Arc<tokio::sync::Mutex<transport::McpConnection>>,
    remote_name: String,
}

impl AsyncTool for McpRemoteTool {
    fn name(&self) -> &str {
        &self.name
    }
    fn description(&self) -> &str {
        &self.description
    }
    fn parameters_schema(&self) -> Value {
        self.parameters.clone()
    }
    fn definition(&self) -> ToolDefinition {
        ToolDefinition {
            name: self.name.clone(),
            description: self.description.clone(),
            parameters: self.parameters.clone(),
        }
    }

    fn execute<'a>(
        &'a self,
        ctx: &'a ToolContext,
        call_id: &'a str,
        params: Value,
    ) -> BoxFuture<'a, Result<ToolResult, ToolError>> {
        Box::pin(async move {
            if ctx.is_cancelled() {
                return Err(ToolError::Cancelled);
            }
            let output = self
                .connection
                .lock()
                .await
                .call_tool(&self.remote_name, params)
                .await
                .map_err(ToolError::ExecutionFailed)?;
            let is_error = output
                .get("isError")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let body = tool_output(&output);
            Ok(ToolResult {
                call_id: call_id.to_owned(),
                output: body,
                is_error,
                images: tool_images(&output),
            })
        })
    }
}

fn tool_name_segment(value: &str) -> String {
    let mut escaped = String::new();
    for byte in value.bytes() {
        if byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'-' {
            escaped.push(byte as char);
        } else {
            escaped.push_str(&format!("_{byte:02x}"));
        }
    }
    if escaped.is_empty() {
        "unnamed".into()
    } else {
        escaped
    }
}

pub(crate) fn tool_output(result: &Value) -> String {
    if let Some(structured) = result.get("structuredContent") {
        return serde_json::to_string_pretty(structured).unwrap_or_else(|_| structured.to_string());
    }
    let Some(content) = result.get("content").and_then(Value::as_array) else {
        return result.to_string();
    };
    content
        .iter()
        .map(|item| {
            if let Some(text) = item.get("text").and_then(Value::as_str) {
                text.to_owned()
            } else if item.get("type").and_then(Value::as_str) == Some("image") {
                format!(
                    "[image {} attached]",
                    item.get("mimeType").and_then(Value::as_str).unwrap_or("image")
                )
            } else if let Some(resource) = item.get("resource") {
                serde_json::to_string(resource).unwrap_or_else(|_| resource.to_string())
            } else {
                format!(
                    "[MCP content: {}]",
                    item.get("type")
                        .and_then(Value::as_str)
                        .unwrap_or("unknown")
                )
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// MCP `image` content items (`{"type":"image","data","mimeType"}`).
pub(crate) fn tool_images(result: &Value) -> Vec<ImageAttachment> {
    let Some(content) = result.get("content").and_then(Value::as_array) else {
        return Vec::new();
    };
    content
        .iter()
        .filter(|item| item.get("type").and_then(Value::as_str) == Some("image"))
        .filter_map(|item| {
            Some(ImageAttachment {
                media_type: item.get("mimeType").and_then(Value::as_str)?.to_owned(),
                data: item.get("data").and_then(Value::as_str)?.to_owned(),
            })
        })
        .collect()
}

#[cfg(test)]
#[path = "../mcp_client_tests.rs"]
mod tests;
#[cfg(test)]
#[path = "status_cache_tests.rs"]
mod status_cache_tests;

#[cfg(test)]
mod helper_tests {
    use super::{tool_images, tool_name_segment, tool_output};
    use serde_json::json;

    #[test]
    fn tool_name_segments_escape_delimiters_without_collisions() {
        assert_eq!(tool_name_segment("filesystem"), "filesystem");
        assert_eq!(tool_name_segment("a-b"), "a-b");
        assert_eq!(tool_name_segment("okx_stage_trade"), "okx_stage_trade");
        assert_eq!(tool_name_segment("a/b"), "a_2fb");
        assert_eq!(tool_name_segment("a.b"), "a_2eb");
    }

    #[test]
    fn extracts_text_from_standard_mcp_result() {
        assert_eq!(
            tool_output(&json!({"content":[{"type":"text","text":"done"}]})),
            "done"
        );
    }

    #[test]
    fn keeps_image_content_as_attachments() {
        let result = json!({"content":[
            {"type":"text","text":"shot"},
            {"type":"image","data":"QUJD","mimeType":"image/png"}
        ]});
        assert_eq!(tool_output(&result), "shot\n[image image/png attached]");
        let images = tool_images(&result);
        assert_eq!(images.len(), 1);
        assert_eq!(images[0].media_type, "image/png");
        assert_eq!(images[0].data, "QUJD");
    }
}
