//! The browser tools of a locked bot: public web pages only, and uploads only
//! from its folder.
//!
//! The tab is checked before and after every step. Running page script and
//! batches is left out: both can move the tab between the checks.

// Built without browser control, only the tests use the gate.
#![cfg_attr(not(all(unix, feature = "browser")), allow(dead_code))]

use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use mahcode_core::ToolResult;
use mahcode_core::tool::{AsyncTool, BoxFuture, ToolContext, ToolError};
use serde_json::Value;

use super::tools::Lock;
use super::web::check_url;

/// Where the session's tab is (or is heading). `Ok(empty)`: no such tab.
pub(crate) trait Tabs: Send + Sync {
    fn urls<'a>(
        &'a self,
        ctx: &'a ToolContext,
        tab: Option<Value>,
    ) -> BoxFuture<'a, Result<Vec<String>, String>>;

    fn blank<'a>(&'a self, ctx: &'a ToolContext, tab: Option<Value>) -> BoxFuture<'a, ()>;
}

/// Tools a locked bot does not get at all.
pub(crate) fn withheld(name: &str) -> bool {
    matches!(name, "browser_javascript" | "browser_batch")
}

/// Tools that look at no page.
fn pageless(name: &str) -> bool {
    matches!(
        name,
        "browser_list" | "browser_select" | "browser_tabs_context" | "browser_tabs_create"
            | "browser_tabs_close"
    )
}

/// A blank or new tab, or a public web page.
pub(crate) async fn page_allowed(url: &str) -> Result<(), String> {
    if matches!(url, "" | "about:blank" | "chrome://newtab/") {
        return Ok(());
    }
    check_url(url).await.map(|_| ())
}

/// What `navigate` is asked to open, spelled out so that the browser opens
/// exactly what was checked.
pub(crate) async fn navigation(raw: &str) -> Result<String, String> {
    if matches!(raw, "back" | "forward") {
        return Ok(raw.to_string());
    }
    let full = if raw.contains("://") { raw.to_string() } else { format!("https://{raw}") };
    check_url(&full).await.map(|(url, _)| url.to_string())
}

/// Copy the files to upload out of the folder, so that the browser reads
/// copies nothing of the bot can swap.
pub(crate) fn stage_uploads(
    folder: &Path,
    staging: &Path,
    paths: &[String],
) -> Result<Vec<String>, PathBuf> {
    let _ = remove_old(staging);
    let mut staged = Vec::new();
    for raw in paths {
        let real = super::paths::confine(folder, raw)?;
        let bytes = read_inside(folder, &real).ok_or_else(|| real.clone())?;
        let dir = staging.join(uuid::Uuid::new_v4().to_string());
        let name = real.file_name().ok_or_else(|| real.clone())?;
        let copy = dir.join(name);
        if std::fs::create_dir_all(&dir).and_then(|()| std::fs::write(&copy, bytes)).is_err() {
            return Err(real);
        }
        staged.push(copy.to_string_lossy().into_owned());
    }
    Ok(staged)
}

/// The bytes of a regular file that, once open, still is inside `folder`.
fn read_inside(folder: &Path, path: &Path) -> Option<Vec<u8>> {
    const LIMIT: u64 = 50 * 1024 * 1024;
    let meta = std::fs::symlink_metadata(path).ok()?;
    if !meta.is_file() || meta.len() > LIMIT {
        return None;
    }
    let mut file = std::fs::File::open(path).ok()?;
    if !opened_inside(&file, &folder.canonicalize().ok()?) {
        return None;
    }
    let mut bytes = Vec::new();
    (&mut file).take(LIMIT).read_to_end(&mut bytes).ok()?;
    Some(bytes)
}

#[cfg(target_os = "linux")]
fn opened_inside(file: &std::fs::File, folder: &Path) -> bool {
    use std::os::fd::AsRawFd;
    std::fs::read_link(format!("/proc/self/fd/{}", file.as_raw_fd()))
        .is_ok_and(|real| real.starts_with(folder))
}

#[cfg(not(target_os = "linux"))]
fn opened_inside(_file: &std::fs::File, _folder: &Path) -> bool {
    true
}

fn remove_old(staging: &Path) -> std::io::Result<()> {
    for entry in std::fs::read_dir(staging)? {
        let entry = entry?;
        let age = entry.metadata()?.modified()?.elapsed().unwrap_or_default();
        if age > std::time::Duration::from_secs(24 * 3600) {
            let _ = std::fs::remove_dir_all(entry.path());
        }
    }
    Ok(())
}

pub(crate) struct LockedBrowserTool {
    pub inner: Arc<dyn AsyncTool>,
    pub tabs: Arc<dyn Tabs>,
    pub staging: PathBuf,
    pub lock: Lock,
}

impl LockedBrowserTool {
    fn refuse(&self, detail: &str, why: &str) -> ToolError {
        self.lock.log.record(self.inner.name(), detail);
        ToolError::ExecutionFailed(format!("Refused, because this bot is locked: {why}."))
    }

    /// The tab's address, if it is one the bot may not see.
    async fn outside(&self, ctx: &ToolContext, tab: Option<Value>) -> Result<(), ToolError> {
        let urls = self.tabs.urls(ctx, tab).await.map_err(|why| {
            ToolError::ExecutionFailed(format!("Refused: the tab's address is unknown ({why})."))
        })?;
        for url in urls {
            if let Err(why) = page_allowed(&url).await {
                return Err(self.refuse(&url, &why));
            }
        }
        Ok(())
    }
}

impl AsyncTool for LockedBrowserTool {
    fn name(&self) -> &str {
        self.inner.name()
    }

    fn description(&self) -> &str {
        self.inner.description()
    }

    fn parameters_schema(&self) -> Value {
        self.inner.parameters_schema()
    }

    fn execute<'a>(
        &'a self,
        ctx: &'a ToolContext,
        call_id: &'a str,
        mut params: Value,
    ) -> BoxFuture<'a, Result<ToolResult, ToolError>> {
        Box::pin(async move {
            let name = self.inner.name();
            let tab = params.get("tabId").cloned().filter(|v| !v.is_null());
            if name == "browser_navigate" {
                let asked = params.get("url").and_then(Value::as_str).unwrap_or_default();
                match navigation(asked).await {
                    Ok(url) => params["url"] = url.into(),
                    Err(why) => return Err(self.refuse(asked, &why)),
                }
            } else if !pageless(name) {
                self.outside(ctx, tab.clone()).await?;
            }
            if name == "browser_file_upload" {
                let paths: Vec<String> = params
                    .get("paths")
                    .and_then(Value::as_array)
                    .map(|p| p.iter().filter_map(|v| v.as_str().map(String::from)).collect())
                    .unwrap_or_default();
                let staged = stage_uploads(&self.lock.folder, &self.staging, &paths)
                    .map_err(|at| {
                        self.refuse(&at.display().to_string(), "only files in its folder can be uploaded")
                    })?;
                params["paths"] = staged.into();
            }
            // A screenshot saved to disk stays in the folder.
            if let Some(path) = params.get("save_to").and_then(Value::as_str) {
                let real = self.lock.inside(name, path)?;
                params["save_to"] = real.into();
            }
            let mut ctx = ctx.clone();
            ctx.workspace_dir = self.lock.folder.clone();
            ctx.permission_service = None;
            let result = self.inner.execute(&ctx, call_id, params).await?;
            if !pageless(name)
                && let Err(error) = self.outside(&ctx, tab.clone()).await
            {
                // The step led somewhere it may not be: drop what came back.
                self.tabs.blank(&ctx, tab).await;
                return Err(error);
            }
            Ok(result)
        })
    }
}

/// The tabs as the extension reports them.
#[cfg(all(unix, feature = "browser"))]
pub(crate) struct BridgeTabs(pub Arc<mahcode_browser::bridge::BrowserBridge>);

#[cfg(all(unix, feature = "browser"))]
impl Tabs for BridgeTabs {
    fn urls<'a>(
        &'a self,
        ctx: &'a ToolContext,
        tab: Option<Value>,
    ) -> BoxFuture<'a, Result<Vec<String>, String>> {
        Box::pin(async move {
            let args = tab.map_or_else(|| serde_json::json!({}), |id| serde_json::json!({"tabId": id}));
            let cancel = Arc::clone(&ctx.cancellation_flag);
            let reply = self
                .0
                .call(&ctx.session_id.to_string(), mahcode_browser::guard::TAB_URL_OP, args, cancel)
                .await
                .map_err(|e| e.to_string())?;
            if reply.is_error {
                return Ok(Vec::new());
            }
            let info: Value = reply
                .content
                .iter()
                .find_map(|c| c.get("text").and_then(Value::as_str))
                .and_then(|text| serde_json::from_str(text).ok())
                .ok_or("the extension returned no tab address; update the extension")?;
            Ok(["url", "pendingUrl"]
                .iter()
                .filter_map(|key| info.get(*key).and_then(Value::as_str))
                .map(str::to_string)
                .collect())
        })
    }

    fn blank<'a>(&'a self, ctx: &'a ToolContext, tab: Option<Value>) -> BoxFuture<'a, ()> {
        Box::pin(async move {
            let mut args = serde_json::json!({"url": "about:blank"});
            if let Some(id) = tab {
                args["tabId"] = id;
            }
            let cancel = Arc::clone(&ctx.cancellation_flag);
            if let Err(error) =
                self.0.call(&ctx.session_id.to_string(), "navigate", args, cancel).await
            {
                tracing::warn!(%error, "could not blank a refused tab");
            }
        })
    }
}
