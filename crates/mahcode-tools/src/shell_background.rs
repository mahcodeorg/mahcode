//! Background-process support for the `shell` tool.
//!
//! When the daemon provides a [`ProcessHost`], shell commands can outlive
//! their tool call:
//!
//! - **Promotion**: a foreground command still running at its timeout is
//!   registered as a background process instead of being killed; a detached
//!   task keeps pumping its output into the host log and records its exit.
//! - **`background: true`**: the command is registered immediately with its
//!   stdout/stderr redirected straight into the host log file (no pipes), so
//!   it survives a daemon restart; the host follows the log with
//!   [`ProcessHost::watch_log`] and the tool returns after a short window with
//!   the first output.
//!
//! Promoted commands keep their pipes to the daemon (they were started as
//! ordinary foreground commands), so they may die of `SIGPIPE` when the
//! daemon restarts; results recommend `background: true` for anything that
//! should outlive the daemon.
//! - **Leftovers**: when a foreground command's leader exits but members of
//!   its process group are still alive (`cmd &`), the group is registered as
//!   one background process and watched until every member is gone.
//!
//! Limitation: processes that leave the group (`setsid`, double-fork into a
//! new session, `nohup setsid …`) cannot be found again on macOS without a
//! process-table scan and are deliberately not tracked.

use std::process::ExitStatus;
use std::sync::Arc;
use std::time::Duration;

use tokio::io::{AsyncRead, AsyncReadExt};
use tokio::process::{Child, ChildStderr, ChildStdout};
use tokio::sync::oneshot;

use mahcode_core::{BackgroundProcess, ProcessHost, ProcessStatus, ToolContext};

/// How often a leftover process group is checked for survivors.
pub(crate) const LEFTOVER_POLL: Duration = Duration::from_secs(1);
/// How long a `background: true` call waits for initial output.
pub(crate) const INITIAL_WINDOW: Duration = Duration::from_secs(1);
/// Output bytes shown in promotion / background tool results.
pub(crate) const RESULT_TAIL_BYTES: usize = 16_384;
const READ_BUFFER_SIZE: usize = 8192;

/// Hint appended to every result that hands a process to the host.
pub(crate) fn follow_up_hint(id: &str) -> String {
    format!(
        "Use process_output {{\"id\": \"{id}\"}} to read more output, process_kill {{\"id\": \"{id}\"}} to stop it, or process_list to see all background processes. The session gets a message when it finishes."
    )
}

/// A fresh native record for the caller's session (not yet registered).
pub(crate) fn native_record(
    ctx: &ToolContext,
    call_id: &str,
    command: String,
    pid: Option<u32>,
) -> BackgroundProcess {
    let mut process = BackgroundProcess::native(ctx.session_id, command);
    process.pid = pid;
    process.cwd = Some(ctx.workspace_dir.display().to_string());
    process.tool_call_id = Some(call_id.to_string());
    process
}

/// Register a running native process for the caller's session.
pub(crate) fn register_native(
    host: &dyn ProcessHost,
    ctx: &ToolContext,
    call_id: &str,
    command: String,
    pid: Option<u32>,
) -> Result<BackgroundProcess, String> {
    host.register(native_record(ctx, call_id, command, pid))
}

/// Open (creating it and its directory) the host log file for `id`, in
/// append mode, for a child to write to directly.
pub(crate) fn open_log(
    host: &dyn ProcessHost,
    id: &str,
) -> std::io::Result<(std::path::PathBuf, std::fs::File)> {
    let path = host.log_path_for(id);
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let file = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&path)?;
    Ok((path, file))
}

/// Detached task for a `background: true` child writing to its log file:
/// waits for the leader, then for any remaining group members, and records
/// the exit. When `reporter` is still listening at exit, the status is sent
/// to it and the host is told the completion was already reported (no
/// session wake-up). If the daemon goes away
/// first, startup recovery re-attaches by pid/pgid.
pub(crate) fn spawn_waiter(
    host: Arc<dyn ProcessHost>,
    id: String,
    mut child: Child,
    pgid: Option<i32>,
    reporter: Option<oneshot::Sender<ExitStatus>>,
) {
    tokio::spawn(async move {
        let waited = child.wait().await;
        if let Some(pgid) = pgid {
            while group_alive(pgid) {
                tokio::time::sleep(LEFTOVER_POLL).await;
            }
        }
        record_exit(host.as_ref(), &id, waited, reporter);
    });
}

fn record_exit(
    host: &dyn ProcessHost,
    id: &str,
    waited: std::io::Result<ExitStatus>,
    reporter: Option<oneshot::Sender<ExitStatus>>,
) {
    let (status, code) = match &waited {
        Ok(exit) => match exit.code() {
            Some(code) => (ProcessStatus::Exited, Some(code)),
            None => (ProcessStatus::Killed, None),
        },
        Err(_) => (ProcessStatus::Lost, None),
    };
    if let (Some(tx), Ok(exit)) = (reporter, waited)
        && tx.send(exit).is_ok()
    {
        host.mark_reported(id);
    }
    host.finish(id, status, code);
}

/// Hand a running child to a detached task that appends its output to the
/// host log and records its exit.
pub(crate) fn spawn_pump(
    host: Arc<dyn ProcessHost>,
    id: String,
    mut child: Child,
    stdout: Option<ChildStdout>,
    stderr: Option<ChildStderr>,
) {
    tokio::spawn(async move {
        pump_pipes(&*host, &id, stdout, stderr).await;
        let waited = child.wait().await;
        record_exit(host.as_ref(), &id, waited, None);
    });
}

/// Watch a leftover process group until no member is alive, appending any
/// output still arriving on the inherited pipes, then record it as exited.
pub(crate) fn spawn_leftover_watch(
    host: Arc<dyn ProcessHost>,
    id: String,
    pgid: i32,
    stdout: Option<ChildStdout>,
    stderr: Option<ChildStderr>,
) {
    tokio::spawn(async move {
        let pump = pump_pipes(&*host, &id, stdout, stderr);
        tokio::pin!(pump);
        let mut pumping = true;
        let mut ticker = tokio::time::interval(LEFTOVER_POLL);
        ticker.tick().await;
        loop {
            tokio::select! {
                () = &mut pump, if pumping => pumping = false,
                _ = ticker.tick() => {
                    if !group_alive(pgid) {
                        break;
                    }
                }
            }
        }
        host.finish(&id, ProcessStatus::Exited, None);
    });
}

/// Append both pipes to the log of `id` until each reaches EOF (or fails).
async fn pump_pipes(
    host: &dyn ProcessHost,
    id: &str,
    stdout: Option<ChildStdout>,
    stderr: Option<ChildStderr>,
) {
    tokio::join!(pump_one(host, id, stdout), pump_one(host, id, stderr));
}

async fn pump_one<R: AsyncRead + Unpin>(host: &dyn ProcessHost, id: &str, reader: Option<R>) {
    let Some(mut reader) = reader else {
        return;
    };
    let mut buf = [0u8; READ_BUFFER_SIZE];
    loop {
        match reader.read(&mut buf).await {
            Ok(0) | Err(_) => return,
            Ok(n) => host.append_output(id, &buf[..n]),
        }
    }
}

/// Whether any member of process group `pgid` is still alive.
#[cfg(unix)]
pub(crate) fn group_alive(pgid: i32) -> bool {
    if pgid <= 1 {
        return false;
    }
    // SAFETY: signal 0 performs only the existence/permission check.
    let result = unsafe { libc::killpg(pgid, 0) };
    result == 0 || std::io::Error::last_os_error().raw_os_error() == Some(libc::EPERM)
}

#[cfg(not(unix))]
pub(crate) fn group_alive(_pgid: i32) -> bool {
    false
}

/// Register the still-alive members of a finished command's process group as
/// one leftover process. Returns the note to append to the tool result, or
/// `None` when nothing is left (or registration failed).
pub(crate) fn track_leftover(
    host: &Arc<dyn ProcessHost>,
    ctx: &ToolContext,
    call_id: &str,
    command: &str,
    pgid: Option<u32>,
    pipes: Option<(ChildStdout, ChildStderr)>,
) -> Option<String> {
    let pgid = pgid.and_then(|pid| i32::try_from(pid).ok())?;
    if !group_alive(pgid) {
        return None;
    }
    let process = register_native(
        host.as_ref(),
        ctx,
        call_id,
        format!("{command} (leftover)"),
        u32::try_from(pgid).ok(),
    )
    .map_err(|error| tracing::warn!(%error, "failed to register leftover process group"))
    .ok()?;
    let (stdout, stderr) = pipes.map_or((None, None), |(out, err)| (Some(out), Some(err)));
    spawn_leftover_watch(Arc::clone(host), process.id.clone(), pgid, stdout, stderr);
    Some(format!(
        "[processes started by this command are still running in its process group (pgid {pgid}); tracked as background process {id}. {hint}]",
        id = process.id,
        hint = follow_up_hint(&process.id),
    ))
}

/// Result text for a foreground command promoted after `elapsed`.
pub(crate) fn promoted_text(id: &str, pid: Option<u32>, elapsed: Duration, so_far: &str) -> String {
    let pid = pid.map(|pid| format!(" (pid {pid})")).unwrap_or_default();
    let output = if so_far.trim().is_empty() {
        "(no output yet)".to_string()
    } else {
        so_far.to_string()
    };
    format!(
        "Command still running after {secs}s — moved to background process {id}{pid}; it was not killed.\nOutput so far:\n{output}\n\n{hint}\nNote: a moved command still writes through the daemon and may stop if the daemon restarts; start commands that must outlive it (servers, watchers, deploys) with background: true.",
        secs = elapsed.as_secs(),
        hint = follow_up_hint(id),
    )
}

/// Result text for a `background: true` start.
pub(crate) fn background_text(
    process: &BackgroundProcess,
    label: Option<&str>,
    exit: Option<ExitStatus>,
    output: &str,
) -> String {
    let label = label
        .filter(|label| !label.trim().is_empty())
        .map(|label| format!(" ({label})"))
        .unwrap_or_default();
    let pid = process
        .pid
        .map(|pid| format!(", pid {pid}"))
        .unwrap_or_default();
    let output = if output.trim().is_empty() {
        "(no output yet)"
    } else {
        output
    };
    match exit {
        Some(exit) => {
            let how = match exit.code() {
                Some(code) => format!("exited with code {code}"),
                None => "was terminated by a signal".to_string(),
            };
            format!(
                "Background process {id}{label}{pid} already {how}.\nOutput:\n{output}",
                id = process.id,
            )
        }
        None => format!(
            "Started background process {id}{label}{pid}. It is still running.\nInitial output:\n{output}\n\n{hint}",
            id = process.id,
            hint = follow_up_hint(&process.id),
        ),
    }
}

#[cfg(all(test, unix))]
#[path = "shell_background_tests.rs"]
mod shell_background_tests;
