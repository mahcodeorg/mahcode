//! The file and command tools of a locked bot.

use std::path::PathBuf;
use std::sync::Arc;

use mahcode_core::ToolResult;
use mahcode_core::tool::{AsyncTool, BoxFuture, ToolContext, ToolError};
use serde_json::Value;

use super::blocks::BlockLog;
use super::{landlock, paths, sandbox};

/// What every locked tool needs to know.
#[derive(Clone)]
pub(crate) struct Lock {
    pub folder: PathBuf,
    pub log: BlockLog,
    /// The turn answers another bot: no instruction or settings files.
    pub bot_turn: bool,
}

impl Lock {
    /// Refuse when the folder itself cannot hold a lock.
    pub(crate) fn usable(&self, tool: &str) -> Result<(), ToolError> {
        match self.log.protected().refusal(&self.folder) {
            None => Ok(()),
            Some(why) => {
                self.log.record(tool, why);
                Err(ToolError::ExecutionFailed(format!(
                    "This bot is locked, but {why}. The owner has to choose another folder or unlock it."
                )))
            }
        }
    }

    /// Refuse files that later turns, with more rights, read as instructions
    /// or start programs from.
    fn not_settings(&self, tool: &str, real: &str) -> Result<(), ToolError> {
        const NAMES: [&str; 6] =
            ["agents.md", "claude.md", "gemini.md", "mcp.json", "opencode.json", "opencode.jsonc"];
        let folder = self.folder.canonicalize().unwrap_or_else(|_| self.folder.clone());
        let path = std::path::Path::new(real);
        let settings = path.strip_prefix(&folder).unwrap_or(path).components().any(|part| {
            let part = part.as_os_str().to_string_lossy().to_ascii_lowercase();
            part.starts_with('.') || NAMES.contains(&part.as_str())
        });
        if !settings {
            return Ok(());
        }
        self.log.record(tool, real);
        Err(ToolError::ExecutionFailed(
            "Hidden, settings and instruction files can't be changed while answering another bot.".into(),
        ))
    }

    /// The real place of `path`, refused when outside the folder.
    pub(crate) fn inside(&self, tool: &str, path: &str) -> Result<String, ToolError> {
        match paths::confine(&self.folder, path) {
            Ok(real) => Ok(real.to_string_lossy().into_owned()),
            Err(led_to) => {
                let led_to = led_to.display().to_string();
                self.log.record(tool, &led_to);
                Err(ToolError::ExecutionFailed(format!(
                    "{led_to} is outside this bot's folder: the bot is locked to it (\"Files elsewhere on the computer\" is switched off)."
                )))
            }
        }
    }
}

/// `read`, `write`, `edit`, `patch`, `glob`, `grep`.
pub(crate) struct LockedFileTool {
    pub inner: Arc<dyn AsyncTool>,
    pub lock: Lock,
}

impl AsyncTool for LockedFileTool {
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
            self.lock.usable(self.name())?;
            // The tool gets the path that was judged, not the one asked for.
            if let Some(path) = params.get("path").and_then(Value::as_str) {
                // `.env` stays protected by the tool itself under either name.
                let real = self.lock.inside(self.name(), path)?;
                if self.lock.bot_turn && matches!(self.name(), "write" | "edit" | "patch") {
                    self.lock.not_settings(self.name(), &real)?;
                }
                if std::path::Path::new(path).file_name().is_none_or(|n| n != ".env") {
                    params["path"] = real.into();
                }
            }
            let mut ctx = ctx.clone();
            ctx.workspace_dir = self.lock.folder.clone();
            ctx.permission_service = None;
            let tool = Arc::clone(&self.inner);
            match landlock::execute(self.lock.folder.clone(), tool, ctx, call_id.into(), params)
                .await
            {
                Err(ToolError::PermissionRequired { canonical_path, .. }) => {
                    Err(ToolError::ExecutionFailed(format!(
                        "{canonical_path} is protected, and \"Files elsewhere on the computer\" is switched off."
                    )))
                }
                other => other,
            }
        })
    }
}

/// `shell`, in the sandbox or not at all.
pub(crate) struct LockedShellTool {
    pub inner: Arc<dyn AsyncTool>,
    pub lock: Lock,
}

impl AsyncTool for LockedShellTool {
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
        params: Value,
    ) -> BoxFuture<'a, Result<ToolResult, ToolError>> {
        Box::pin(async move {
            self.lock.usable(self.name())?;
            let prefix = sandbox::command_prefix(&self.lock.folder).map_err(|why| {
                self.lock.log.record(self.name(), &format!("no sandbox: {why}"));
                ToolError::ExecutionFailed(format!(
                    "Commands are refused while this bot is locked, because {why}."
                ))
            })?;
            let mut ctx = ctx.clone();
            ctx.workspace_dir = self.lock.folder.clone();
            ctx.command_prefix = Some(prefix.into());
            self.inner.execute(&ctx, call_id, params).await
        })
    }
}
