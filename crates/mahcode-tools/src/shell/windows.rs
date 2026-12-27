//! Not adapted to Windows yet: `sh -c`, as found on `PATH`.

use std::path::Path;

use tokio::process::{Child, Command};

use mahcode_core::{ScrubSensitiveEnv, ToolContext, ToolError};

/// The only guard over the child.
pub(super) const KILL_ON_DROP: bool = true;

pub(super) fn description() -> &'static str {
    super::DESCRIPTION
}

/// `sh -c command_text`, not yet spawned.
pub(super) fn command(ctx: &ToolContext, command_text: &str) -> Result<Command, ToolError> {
    let mut command = match &ctx.command_prefix {
        None => {
            let mut command = tokio::process::Command::new("sh");
            command
                .scrub_sensitive_env()
                .env(mahcode_core::env_scrub::TOOL_PROCESS_ENV, "1");
            command
        }
        Some(prefix) => sandboxed(prefix)?,
    };
    command.arg("-c").arg(command_text);
    Ok(command)
}

pub(super) fn working_dir(path: &Path) -> &Path {
    path
}

pub(super) fn started(child: Child) -> Result<Child, ToolError> {
    Ok(child)
}

/// `prefix… sh`: the sandbox launcher gets none of the daemon's environment
/// (it stays readable inside as the sandbox's first process) and no
/// descriptors beyond the standard three.
fn sandboxed(prefix: &[String]) -> Result<tokio::process::Command, ToolError> {
    let (launcher, rest) = prefix
        .split_first()
        .ok_or_else(|| ToolError::Internal("empty command sandbox".to_string()))?;
    let mut command = tokio::process::Command::new(launcher);
    command.env_clear().args(rest).arg("sh");
    Ok(command)
}
