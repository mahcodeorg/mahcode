//! The `shell` tool on Unix: `sh -c`, leading its own process group.

use std::fs::{File, OpenOptions};
use std::path::Path;

use tokio::process::{Child, Command};

use mahcode_core::{ScrubSensitiveEnv, ToolContext, ToolError};

/// The `ProcessGroupGuard` kills the whole group on drop; leaving
/// `kill_on_drop` off lets promoted processes survive the daemon dropping
/// their pump task.
pub(super) const KILL_ON_DROP: bool = false;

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
    // Lead a fresh process group so cancellation can kill every descendant
    // (pipelines, `&` jobs, `sleep`), not just `sh`.
    command.process_group(0);
    command.arg("-c").arg(command_text);
    Ok(command)
}

pub(super) fn working_dir(path: &Path) -> &Path {
    path
}

pub(crate) fn open_log(path: &Path) -> std::io::Result<File> {
    OpenOptions::new().create(true).append(true).open(path)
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
    #[cfg(target_os = "linux")]
    // SAFETY: a single async-signal-safe syscall between fork and exec.
    unsafe {
        command.pre_exec(|| {
            const CLOSE_RANGE_CLOEXEC: libc::c_uint = 4;
            let done = libc::syscall(libc::SYS_close_range, 3, u32::MAX, CLOSE_RANGE_CLOEXEC);
            if done == 0 {
                Ok(())
            } else {
                Err(std::io::Error::last_os_error())
            }
        });
    }
    Ok(command)
}
