//! Agent-facing browser tools.
//!
//! Parameters match Claude in Chrome one-to-one; names carry a `browser_`
//! prefix so `find`/`navigate`/`computer` are not mistaken for workspace
//! tools. Most tools are thin relays executed by the extension; browser
//! listing and selection run in the daemon.

use std::sync::Arc;

use mahcode_core::ToolResult;
use mahcode_core::model::ImageAttachment;
use mahcode_core::tool::{AsyncTool, BoxFuture, ToolContext, ToolError};
use serde_json::{Value, json};

use crate::bridge::{BridgeError, BrowserBridge};
use crate::guard::Guarded;
use crate::mask::mask_secrets;
use crate::policy::BrowserPolicy;
use crate::protocol::BrowserResult;
use crate::save::{save_first_image, take_save_to};

mod schemas;
pub use schemas::{RELAY_TOOLS, RelaySpec};

/// A tool executed by the extension.
pub struct RelayTool {
    name: String,
    /// Tool name in the extension protocol (Claude-in-Chrome name).
    remote: &'static str,
    description: &'static str,
    schema: Value,
    bridge: Arc<BrowserBridge>,
    policy: Arc<BrowserPolicy>,
}

impl AsyncTool for RelayTool {
    fn name(&self) -> &str {
        &self.name
    }
    fn description(&self) -> &str {
        self.description
    }
    fn parameters_schema(&self) -> Value {
        self.schema.clone()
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
            let session = ctx.session_id.to_string();
            let guarded = Guarded {
                bridge: &self.bridge,
                policy: &self.policy,
                session: &session,
                cancel: Arc::clone(&ctx.cancellation_flag),
            };
            let arguments = params.clone();
            let mut params = params;
            let save_to = if self.remote == "computer" {
                take_save_to(&mut params)
            } else {
                None
            };
            let reply = guarded.run(self.remote, params).await;
            match reply {
                Ok(result) => {
                    let mut result = to_tool_result(call_id, result);
                    if let Some(path) = save_to {
                        save_first_image(ctx, call_id, &self.name, arguments, &path, &mut result)
                            .await?;
                    }
                    Ok(result)
                }
                Err(BridgeError::Cancelled) => Err(ToolError::Cancelled),
                Err(error) => Ok(error_result(call_id, error.to_string())),
            }
        })
    }
}

/// `browser_list`: connected browsers.
pub struct ListBrowsersTool(Arc<BrowserBridge>);
/// `browser_select`: pin this session to one browser.
pub struct SelectBrowserTool(Arc<BrowserBridge>);

impl AsyncTool for ListBrowsersTool {
    fn name(&self) -> &str {
        "browser_list"
    }
    fn description(&self) -> &str {
        "List the browsers connected through the mahcode extension (name, version, host pid, \
         browser_pid, user_data_dir). The newest one is used unless the session is pinned or \
         browser_select picked another."
    }
    fn parameters_schema(&self) -> Value {
        json!({"type": "object", "properties": {}})
    }
    fn execute<'a>(
        &'a self,
        ctx: &'a ToolContext,
        call_id: &'a str,
        _params: Value,
    ) -> BoxFuture<'a, Result<ToolResult, ToolError>> {
        Box::pin(async move {
            let browsers = self.0.browsers().await;
            if browsers.is_empty() {
                return Ok(error_result(call_id, BridgeError::NoBrowser.to_string()));
            }
            let session = ctx.session_id.to_string();
            let pin = self.0.pin_for(&session);
            let active = self.0.target(&session).await.ok();
            let mut lines: Vec<String> = browsers
                .iter()
                .map(|b| {
                    let is_active = active.as_ref().is_some_and(|a| a.info.pid == b.info.pid);
                    let is_pinned = pin.as_ref().is_some_and(|p| p.matches(&b.info));
                    let marker = match (is_active, is_pinned) {
                        (true, true) => " (active, pinned)",
                        (true, false) => " (active)",
                        (false, true) => " (pinned)",
                        (false, false) => "",
                    };
                    let mut extra = Vec::new();
                    if let Some(browser_pid) = b.info.browser_pid {
                        extra.push(format!("browser_pid {browser_pid}"));
                    }
                    if let Some(dir) = b.info.user_data_dir.as_deref() {
                        extra.push(format!("user_data_dir {dir}"));
                    }
                    let details = if extra.is_empty() {
                        String::new()
                    } else {
                        format!(" ({})", extra.join(", "))
                    };
                    format!(
                        "pid {}{details}: {} {}{marker}",
                        b.info.pid, b.info.name, b.info.version
                    )
                })
                .collect();
            if let Some(pin) = pin
                && active.is_none()
            {
                lines.push(format!(
                    "session pinned to ({}) — currently disconnected",
                    pin.describe()
                ));
            }
            Ok(text_result(call_id, lines.join("\n")))
        })
    }
}

impl AsyncTool for SelectBrowserTool {
    fn name(&self) -> &str {
        "browser_select"
    }
    fn description(&self) -> &str {
        "Use the browser with this host pid or browser_pid (from browser_list) for the rest of \
         the session. Fails when the session was externally pinned to a specific browser."
    }
    fn parameters_schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {"pid": {"type": "integer", "description": "Host pid or browser_pid from browser_list."}},
            "required": ["pid"]
        })
    }
    fn execute<'a>(
        &'a self,
        ctx: &'a ToolContext,
        call_id: &'a str,
        params: Value,
    ) -> BoxFuture<'a, Result<ToolResult, ToolError>> {
        Box::pin(async move {
            let Some(pid) = params.get("pid").and_then(Value::as_u64) else {
                return Err(ToolError::InvalidArguments("pid must be an integer".into()));
            };
            let session = ctx.session_id.to_string();
            match self.0.select(&session, pid as u32).await {
                Ok(b) => Ok(text_result(
                    call_id,
                    format!(
                        "Using {} {} (pid {}).",
                        b.info.name, b.info.version, b.info.pid
                    ),
                )),
                Err(error) => Ok(error_result(call_id, error.to_string())),
            }
        })
    }
}

/// Extension name of a tool given as its Claude-in-Chrome name
/// (`javascript_tool`) or mahcode name with or without the `browser_`
/// prefix (`browser_javascript`, `javascript`).
pub fn remote_name(name: &str) -> Option<&'static str> {
    let bare = name.trim();
    let bare = bare
        .strip_prefix("browser_")
        .filter(|b| !b.is_empty())
        .unwrap_or(bare);
    RELAY_TOOLS
        .iter()
        .find(|spec| spec.name == bare || spec.remote == bare || spec.remote == name.trim())
        .map(|spec| spec.remote)
}

/// Agent-facing name (`browser_javascript`) of an extension tool.
pub fn agent_name(remote: &str) -> String {
    RELAY_TOOLS
        .iter()
        .find(|spec| spec.remote == remote)
        .map_or_else(
            || remote.to_owned(),
            |spec| format!("browser_{}", spec.name),
        )
}

/// Look up a direct-callable `browser_*` relay tool by its exact agent-facing
/// name (e.g. `browser_read_page`, `browser_javascript`).
///
/// Excludes `browser_batch` (no nested batch), `browser_select`, `browser_list`,
/// and bare/internal extension op names such as `tab_url`.
/// Direct-API-only operations: never exposed in `RELAY_TOOLS`, `remote_name`,
/// or `browser_tools` so model turns cannot discover or invoke them.
static DIRECT_ONLY_TOOLS: &[RelaySpec] = &[
    RelaySpec {
        name: "list_frames",
        remote: "direct_list_frames",
        description: "List frames in a session tab.",
        schema: || json!({"type": "object", "properties": {"tabId": {"type": "integer"}}, "required": ["tabId"]}),
    },
    RelaySpec {
        name: "evaluate_frame",
        remote: "direct_evaluate_frame",
        description: "Evaluate JavaScript in a session tab frame (with CDP fallback when page CSP blocks eval).",
        schema: || json!({"type": "object", "properties": {
            "tabId": {"type": "integer"},
            "frameId": {"type": "integer"},
            "expression": {"type": "string"}
        }, "required": ["tabId", "frameId", "expression"]}),
    },
    RelaySpec {
        name: "frame_click",
        remote: "direct_frame_click",
        description: "Scroll an element inside a frame (piercing open shadow roots) into view and click it via CDP.",
        schema: || json!({"type": "object", "properties": {
            "tabId": {"type": "integer"},
            "frameId": {"type": "integer"},
            "selector": {"type": "string"},
            "button": {"type": "string", "enum": ["left", "right", "middle"]},
            "clickCount": {"type": "integer"},
            "modifiers": {"type": "string"}
        }, "required": ["tabId", "frameId", "selector"]}),
    },
    RelaySpec {
        name: "frame_type",
        remote: "direct_frame_type",
        description: "Optionally focus a selector in a frame, then insert text via CDP Input.insertText and/or press keys (Enter, Tab, ArrowDown).",
        schema: || json!({"type": "object", "properties": {
            "tabId": {"type": "integer"},
            "frameId": {"type": "integer"},
            "selector": {"type": "string"},
            "text": {"type": "string"},
            "keys": {},
            "clear": {"type": "boolean"}
        }, "required": ["tabId", "frameId"]}),
    },
    RelaySpec {
        name: "frame_set_value",
        remote: "direct_frame_set_value",
        description: "Set a React-controlled input, textarea, select, checkbox, or radio value in a frame via native prototype setters and input/change events.",
        schema: || json!({"type": "object", "properties": {
            "tabId": {"type": "integer"},
            "frameId": {"type": "integer"},
            "selector": {"type": "string"},
            "value": {}
        }, "required": ["tabId", "frameId", "selector", "value"]}),
    },
    RelaySpec {
        name: "frame_upload",
        remote: "direct_frame_upload",
        description: "Attach allowlisted local files (under browser.direct_upload_dirs) to an <input type=file> in a frame via CDP DOM.setFileInputFiles.",
        schema: || json!({"type": "object", "properties": {
            "tabId": {"type": "integer"},
            "frameId": {"type": "integer"},
            "selector": {"type": "string"},
            "paths": {"type": "array", "items": {"type": "string"}}
        }, "required": ["tabId", "frameId", "selector", "paths"]}),
    },
    RelaySpec {
        name: "wait_navigation",
        remote: "direct_wait_navigation",
        description: "Wait for a tab navigation/load to complete (optional urlPattern substring).",
        schema: || json!({"type": "object", "properties": {
            "tabId": {"type": "integer"},
            "urlPattern": {"type": "string"},
            "timeout_ms": {"type": "integer"}
        }, "required": ["tabId"]}),
    },
    RelaySpec {
        name: "wait_network_idle",
        remote: "direct_wait_network_idle",
        description: "Wait until a tab has no in-flight network requests for idle_ms milliseconds.",
        schema: || json!({"type": "object", "properties": {
            "tabId": {"type": "integer"},
            "idle_ms": {"type": "integer"},
            "timeout_ms": {"type": "integer"}
        }, "required": ["tabId"]}),
    },
    RelaySpec {
        name: "wait_selector",
        remote: "direct_wait_selector",
        description: "Wait for a selector (piercing open shadow roots) to appear in a frame.",
        schema: || json!({"type": "object", "properties": {
            "tabId": {"type": "integer"},
            "frameId": {"type": "integer"},
            "selector": {"type": "string"},
            "visible": {"type": "boolean"},
            "timeout_ms": {"type": "integer"},
            "poll_ms": {"type": "integer"}
        }, "required": ["tabId", "frameId", "selector"]}),
    },
];

pub fn direct_tool_spec(name: &str) -> Option<&'static RelaySpec> {
    let bare = name.strip_prefix("browser_")?;
    RELAY_TOOLS
        .iter()
        .chain(DIRECT_ONLY_TOOLS.iter())
        .find(|spec| spec.name == bare && spec.remote != "browser_batch")
}

/// Whether `name` is a known browser tool that is explicitly forbidden on the
/// direct browser API (e.g. browser selection/listing or nested batch).
pub fn is_forbidden_direct_tool(name: &str) -> bool {
    matches!(name, "browser_select" | "browser_list" | "browser_batch")
}

/// Every browser tool over `bridge` that `policy` does not disable.
pub fn browser_tools(
    bridge: Arc<BrowserBridge>,
    policy: Arc<BrowserPolicy>,
) -> Vec<Arc<dyn AsyncTool>> {
    let mut tools: Vec<Arc<dyn AsyncTool>> = RELAY_TOOLS
        .iter()
        .filter(|spec| !policy.is_disabled(spec.remote))
        .map(|spec| {
            Arc::new(RelayTool {
                name: format!("browser_{}", spec.name),
                remote: spec.remote,
                description: spec.description,
                schema: (spec.schema)(),
                bridge: Arc::clone(&bridge),
                policy: Arc::clone(&policy),
            }) as Arc<dyn AsyncTool>
        })
        .collect();
    tools.push(Arc::new(ListBrowsersTool(Arc::clone(&bridge))));
    tools.push(Arc::new(SelectBrowserTool(bridge)));
    tools
}

/// Add the browser tools to `registry` when browser control is set up.
pub fn register(registry: &mut mahcode_core::tool::ToolRegistry) {
    register_with_bridge(registry, BrowserBridge::global());
}

/// Add the browser tools over `bridge` when `bridge.socket_dir()` exists.
pub fn register_with_bridge(
    registry: &mut mahcode_core::tool::ToolRegistry,
    bridge: Arc<BrowserBridge>,
) {
    if !bridge.socket_dir().is_dir() {
        return;
    }
    for tool in browser_tools(bridge, crate::policy::policy()) {
        registry.register(tool);
    }
}

/// Browser tools are offered once `mahcode browser install` (or a host) has
/// created the socket directory, so machines without the extension do not
/// pay their schema tokens.
pub fn browser_tools_enabled(config_dir: &std::path::Path) -> bool {
    crate::protocol::socket_dir(config_dir).is_dir()
}

/// MCP-shaped extension output → [`ToolResult`]; text is masked with
/// [`mask_secrets`].
pub fn to_tool_result(call_id: &str, result: BrowserResult) -> ToolResult {
    let mut text = Vec::new();
    let mut images = Vec::new();
    for item in result.content {
        match item.get("type").and_then(Value::as_str) {
            Some("image") => {
                let (Some(data), Some(mime)) = (
                    item.get("data").and_then(Value::as_str),
                    item.get("mimeType").and_then(Value::as_str),
                ) else {
                    continue;
                };
                images.push(ImageAttachment {
                    media_type: mime.to_owned(),
                    data: data.to_owned(),
                });
            }
            _ => {
                if let Some(t) = item.get("text").and_then(Value::as_str) {
                    text.push(mask_secrets(t).into_owned());
                }
            }
        }
    }
    ToolResult {
        call_id: call_id.to_owned(),
        output: text.join("\n"),
        is_error: result.is_error,
        images,
    }
}

fn text_result(call_id: &str, output: String) -> ToolResult {
    ToolResult {
        call_id: call_id.to_owned(),
        output,
        is_error: false,
        images: Vec::new(),
    }
}

fn error_result(call_id: &str, output: String) -> ToolResult {
    ToolResult {
        call_id: call_id.to_owned(),
        output,
        is_error: true,
        images: Vec::new(),
    }
}
