//! The file and command tools of a locked bot.

use std::path::PathBuf;
use std::sync::Arc;

use mahcode_core::ToolResult;
use mahcode_core::tool::{
    AsyncTool, BoxFuture, PermissionCapability, PermissionDecision, PermissionRequest, ToolContext,
    ToolError, ToolPermissionService,
};
use serde_json::Value;

use crate::personal::access::{self, Shared, folders, tool::HINT};

use super::blocks::BlockLog;
use super::{git, landlock, paths, sandbox};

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

    /// The folders the owner shared; none while answering another bot.
    pub(crate) fn shared(&self) -> Vec<Shared> {
        match self.bot_turn {
            true => Vec::new(),
            false => folders::usable(self.log.state(), self.log.bot_id()),
        }
    }

    /// Where `path` leads for a file tool that may change it (`write`), when
    /// that is in the own folder or a shared one.
    fn reach(&self, tool: &str, path: &str, write: bool, shared: &[Shared]) -> Result<String, ToolError> {
        let led_to = match paths::confine(&self.folder, path) {
            Ok(real) => return Ok(real.to_string_lossy().into_owned()),
            Err(led_to) => led_to,
        };
        let text = led_to.to_string_lossy().into_owned();
        // `confine` answers an unresolvable path as asked, which may hold `..`.
        let plain = !led_to.components().any(|c| c == std::path::Component::ParentDir);
        let inside: Vec<&Shared> = shared
            .iter()
            .filter(|s| plain && mahcode_core::platform::path_is_within(&led_to, &s.path))
            .collect();
        if inside.is_empty() {
            return Err(self.outside(tool, &text));
        }
        if !write {
            return Ok(text);
        }
        let Some(root) = inside.iter().find(|s| s.write) else {
            self.log.record(tool, &text);
            return Err(ToolError::ExecutionFailed(format!(
                "{text} is in a folder you may only read. Nothing there can be changed."
            )));
        };
        if git::kept(&root.path, &led_to) {
            self.log.record(tool, &text);
            return Err(ToolError::ExecutionFailed(format!(
                "{text}: hidden, settings and instruction files can't be changed in a shared folder."
            )));
        }
        Ok(text)
    }

    fn outside(&self, tool: &str, led_to: &str) -> ToolError {
        self.log.record(tool, led_to);
        ToolError::ExecutionFailed(format!(
            "{led_to} is outside this bot's folder: the bot is locked to it (\"Files elsewhere on the computer\" is switched off)."
        ))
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
            Err(led_to) => Err(self.outside(tool, &led_to.display().to_string())),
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
            let writes = matches!(self.name(), "write" | "edit" | "patch");
            let shared = self.lock.shared();
            // The tool gets the path that was judged, not the one asked for.
            if let Some(path) = params.get("path").and_then(Value::as_str) {
                // `.env` stays protected by the tool itself under either name.
                let real = self.lock.reach(self.name(), path, writes, &shared).map_err(|error| {
                    match error {
                        ToolError::ExecutionFailed(why)
                            if access::tool::may_ask(self.lock.log.state(), ctx.session_id) =>
                        {
                            ToolError::ExecutionFailed(format!("{why}{HINT}"))
                        }
                        other => other,
                    }
                })?;
                if self.lock.bot_turn && writes {
                    self.lock.not_settings(self.name(), &real)?;
                }
                if std::path::Path::new(path).file_name().is_none_or(|n| n != ".env") {
                    params["path"] = real.into();
                }
            }
            let mut ctx = ctx.clone();
            ctx.workspace_dir = self.lock.folder.clone();
            // The tools ask before leaving the own folder.
            ctx.permission_service = (!shared.is_empty())
                .then(|| Arc::new(SharedAccess(shared.clone())) as Arc<dyn ToolPermissionService>);
            let own = self.lock.folder.canonicalize().unwrap_or_else(|_| self.lock.folder.clone());
            let mut reachable = vec![(own, true)];
            reachable.extend(shared.into_iter().map(|s| (s.path, s.write)));
            let tool = Arc::clone(&self.inner);
            match landlock::execute(reachable, tool, ctx, call_id.into(), params).await {
                Err(
                    ToolError::PermissionRequired { canonical_path, .. }
                    | ToolError::PermissionDenied { canonical_path, .. },
                ) => {
                    Err(ToolError::ExecutionFailed(format!(
                        "{canonical_path} is protected, and \"Files elsewhere on the computer\" is switched off."
                    )))
                }
                other => other,
            }
        })
    }
}

/// Says yes to a shared folder and nothing else: never to a protected file.
struct SharedAccess(Vec<Shared>);

impl ToolPermissionService for SharedAccess {
    fn request_permission<'a>(
        &'a self,
        request: PermissionRequest,
        _cancellation_flag: Arc<std::sync::atomic::AtomicBool>,
    ) -> BoxFuture<'a, Result<PermissionDecision, ToolError>> {
        let write = request.capability == PermissionCapability::Write;
        let shared = !request.protected_path
            && folders::covering(&self.0, &request.canonical_target, write).is_some();
        Box::pin(async move {
            Ok(match shared {
                true => PermissionDecision::AllowOnce,
                false => PermissionDecision::Deny,
            })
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
            let prefix = sandbox::command_prefix(&self.lock.folder, &self.lock.shared()).map_err(|why| {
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
