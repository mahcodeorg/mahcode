//! Policy enforcement around relayed tool calls: disabled tools, the domain
//! allow/deny lists (checked before relaying and again after actions that
//! can navigate), and `browser_batch`, which runs step by step here so every
//! step passes the same checks.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use serde_json::{Value, json};

use crate::bridge::{BridgeError, BrowserBridge};
use crate::policy::BrowserPolicy;
use crate::protocol::BrowserResult;
use crate::tools::{agent_name, remote_name};

/// Extension op returning `{"tabId", "url", "pendingUrl"}` of the tab a
/// tool would act on.
pub const TAB_URL_OP: &str = "tab_url";

/// One tool call with its policy context.
pub struct Guarded<'a> {
    pub bridge: &'a BrowserBridge,
    pub policy: &'a BrowserPolicy,
    pub session: &'a str,
    pub cancel: Arc<AtomicBool>,
}

/// Tools that never touch page content of an existing tab.
fn is_tab_management(remote: &str) -> bool {
    matches!(remote, "tabs_context_mcp" | "tabs_create_mcp" | "tabs_close_mcp")
}

/// Tools after which the tab may sit on a different (redirected) URL.
fn may_navigate(remote: &str) -> bool {
    matches!(
        remote,
        "navigate"
            | "computer"
            | "form_input"
            | "javascript_tool"
            | "direct_evaluate_frame"
            | "direct_frame_click"
            | "direct_frame_type"
            | "direct_frame_set_value"
    )
}

/// Direct ops that target a specific `frameId` and must satisfy frame-level domain policy.
fn is_frame_targeted_direct(remote: &str) -> bool {
    matches!(
        remote,
        "direct_evaluate_frame"
            | "direct_frame_click"
            | "direct_frame_type"
            | "direct_frame_set_value"
            | "direct_frame_upload"
            | "direct_wait_selector"
    )
}

fn refused(message: String) -> BrowserResult {
    BrowserResult { content: vec![json!({"type": "text", "text": message})], is_error: true }
}

/// Structured failure from a guarded direct-client tool step.
#[derive(Debug, thiserror::Error)]
pub enum GuardError {
    #[error("{0}")]
    Bridge(#[from] BridgeError),
    #[error("{0}")]
    ToolDisabled(String),
    #[error("{0}")]
    PolicyDenied(String),
    #[error("{0}")]
    UploadPathDenied(String),
}

/// The tab a tool acts on and where it is (or is about to be).
struct TabUrl {
    id: Option<i64>,
    urls: Vec<String>,
}

impl Guarded<'_> {
    /// Run `remote` (an extension tool name) under the policy.
    pub async fn run(&self, remote: &str, args: Value) -> Result<BrowserResult, BridgeError> {
        if remote == "browser_batch" && !self.policy.is_disabled(remote) {
            return self.batch(&args).await;
        }
        self.step(remote, args).await
    }

    /// Run a single non-batch extension tool for a direct API client, preserving
    /// structured policy vs bridge errors instead of flattening them into text.
    pub async fn run_direct(&self, remote: &str, args: Value) -> Result<BrowserResult, GuardError> {
        if remote == "browser_batch" {
            return Err(GuardError::ToolDisabled(
                "browser_batch is not callable as a single direct step; use /browser/batch".into(),
            ));
        }
        self.step_strict(remote, args).await
    }

    async fn step(&self, remote: &str, args: Value) -> Result<BrowserResult, BridgeError> {
        match self.step_strict(remote, args).await {
            Ok(result) => Ok(result),
            Err(
                GuardError::ToolDisabled(msg)
                | GuardError::PolicyDenied(msg)
                | GuardError::UploadPathDenied(msg),
            ) => Ok(refused(msg)),
            Err(GuardError::Bridge(err)) => Err(err),
        }
    }

    async fn step_strict(&self, remote: &str, args: Value) -> Result<BrowserResult, GuardError> {
        if self.policy.is_disabled(remote) {
            return Err(GuardError::ToolDisabled(format!(
                "{} is disabled by browser.disabled_tools",
                agent_name(remote)
            )));
        }
        let mut args = args;
        if remote == "direct_frame_upload" {
            let raw_paths: Vec<String> = args
                .get("paths")
                .and_then(Value::as_array)
                .map(|items| {
                    items
                        .iter()
                        .filter_map(Value::as_str)
                        .map(str::to_owned)
                        .collect()
                })
                .unwrap_or_default();
            let canonical = self
                .policy
                .check_direct_upload_paths(&raw_paths)
                .map_err(GuardError::UploadPathDenied)?;
            args["paths"] = json!(canonical);
        }
        let domains = &self.policy.domains;
        if !domains.is_active() || is_tab_management(remote) {
            return Ok(self.call(remote, args).await?);
        }
        let tab_arg = args.get("tabId").cloned();
        let mut tab_id = tab_arg.as_ref().and_then(Value::as_i64);
        if remote == "navigate" {
            let url = args.get("url").and_then(Value::as_str).unwrap_or_default();
            if !matches!(url, "back" | "forward")
                && let Err(message) = domains.check(url)
            {
                return Err(GuardError::PolicyDenied(message));
            }
        } else {
            match self.tab_url(tab_arg.clone()).await? {
                Ok(Some(tab)) => {
                    if let Err(message) = self.check_tab(&tab) {
                        return Err(GuardError::PolicyDenied(message));
                    }
                    tab_id = tab.id;
                }
                // No group / unknown tab: the tool reports that itself.
                Ok(None) => {}
                Err(message) => return Err(GuardError::PolicyDenied(message)),
            }
        }
        if is_frame_targeted_direct(remote) && args.get("frameId").is_some_and(|v| !v.is_null()) {
            let frames = self.call("direct_list_frames", json!({"tabId": tab_id})).await?;
            let text = frames.content.iter().find_map(|item| item.get("text").and_then(Value::as_str));
            let frames: Vec<Value> = text.and_then(|text| serde_json::from_str(text).ok())
                .ok_or_else(|| GuardError::PolicyDenied("Could not validate frame URL against domain policy".into()))?;
            if let Some(frame) = frames.iter().find(|frame| frame.get("frameId") == args.get("frameId")) {
                let url = frame.get("url").and_then(Value::as_str).unwrap_or("");
                domains.check(url).map_err(GuardError::PolicyDenied)?;
                let document_id = frame.get("documentId").and_then(Value::as_str)
                    .ok_or_else(|| GuardError::PolicyDenied("Frame has no document identity".into()))?;
                args["expectedDocumentId"] = json!(document_id);
            }
        }
        let result = self.call(remote, args).await?;
        if !may_navigate(remote) {
            return Ok(result);
        }
        let after = self.tab_url(tab_id.map(Value::from)).await?;
        if let Ok(Some(tab)) = after
            && let Err(message) = self.check_tab(&tab)
        {
            let blank = json!({"url": "about:blank", "tabId": tab.id});
            if let Err(error) = self.call("navigate", blank).await {
                tracing::warn!(%error, "could not blank a tab that left the allowed domains");
            }
            return Err(GuardError::PolicyDenied(message));
        }
        Ok(result)
    }

    fn check_tab(&self, tab: &TabUrl) -> Result<(), String> {
        tab.urls.iter().try_for_each(|url| self.policy.domains.check(url))
    }

    /// Where the tool's tab is. `Ok(Ok(None))`: no such tab. `Ok(Err(_))`:
    /// the extension cannot tell (too old), so the call is refused.
    async fn tab_url(&self, tab_id: Option<Value>) -> Result<Result<Option<TabUrl>, String>, BridgeError> {
        let args = match tab_id {
            Some(id) if !id.is_null() => json!({"tabId": id}),
            _ => json!({}),
        };
        let result = match self.call(TAB_URL_OP, args).await {
            Ok(result) => result,
            Err(BridgeError::Extension(error)) => {
                return Ok(Err(format!(
                    "browser.allow_domains/deny_domains need the current mahcode extension \
                     (run `mahcode browser install` and reload it): {error}"
                )));
            }
            Err(error) => return Err(error),
        };
        if result.is_error {
            return Ok(Ok(None));
        }
        let text = result.content.iter().find_map(|c| c.get("text").and_then(Value::as_str));
        let Some(info) = text.and_then(|t| serde_json::from_str::<Value>(t).ok()) else {
            return Ok(Err("the extension returned no tab URL".into()));
        };
        let urls = ["url", "pendingUrl"]
            .iter()
            .filter_map(|k| info.get(*k).and_then(Value::as_str))
            .filter(|u| !u.is_empty())
            .map(str::to_owned)
            .collect();
        Ok(Ok(Some(TabUrl { id: info.get("tabId").and_then(Value::as_i64), urls })))
    }

    async fn call(&self, remote: &str, args: Value) -> Result<BrowserResult, BridgeError> {
        self.bridge.call(self.session, remote, args, Arc::clone(&self.cancel)).await
    }

    /// Same output shape as the extension's own batch: `[n] name:` headers,
    /// stop at the first error.
    async fn batch(&self, args: &Value) -> Result<BrowserResult, BridgeError> {
        let actions = args.get("actions").and_then(Value::as_array).cloned().unwrap_or_default();
        if actions.is_empty() {
            return Ok(BrowserResult { content: vec![json!({"type": "text", "text": "No actions given."})], is_error: false });
        }
        let total = actions.len();
        let mut content = Vec::new();
        for (i, action) in actions.into_iter().enumerate() {
            if self.cancel.load(Ordering::Relaxed) {
                return Err(BridgeError::Cancelled);
            }
            let name = action.get("name").and_then(Value::as_str).unwrap_or_default().to_owned();
            let input = action.get("input").cloned().filter(Value::is_object).unwrap_or_else(|| json!({}));
            let reply = match remote_name(&name) {
                None => Ok(refused(format!("unknown browser tool: {name}"))),
                Some("browser_batch") => Ok(refused("browser_batch cannot be nested".into())),
                Some(remote) => self.step(remote, input).await,
            };
            let reply = match reply {
                Ok(reply) => reply,
                Err(BridgeError::Cancelled) => return Err(BridgeError::Cancelled),
                Err(error) => refused(error.to_string()),
            };
            content.push(json!({"type": "text", "text": format!("[{}] {name}:", i + 1)}));
            content.extend(reply.content);
            if reply.is_error {
                content.push(json!({"type": "text", "text": format!("Stopped at step {} of {total}.", i + 1)}));
                return Ok(BrowserResult { content, is_error: true });
            }
        }
        Ok(BrowserResult { content, is_error: false })
    }
}
