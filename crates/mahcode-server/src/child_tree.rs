//! Keeps a spawned child's whole process tree tied to its owner on Windows.
//!
//! On Windows, every command is prepared to start suspended without a console
//! window, assigned to a kill-on-close job object via
//! [`mahcode_tools::process_tree`], and resumed. Dropping or killing the
//! returned [`ChildTreeGuard`] terminates the entire job.
//!
//! On Unix (Linux / macOS), every function is a pure no-op so existing
//! spawning, signaling, and process-group behavior is completely unchanged.

use tokio::process::{Child, Command};

/// Guard that keeps a child's Windows job object terminated on explicit kill
/// or drop. On Unix this is a zero-sized no-op.
#[derive(Debug, Default)]
pub(crate) struct ChildTreeGuard {
    #[cfg(windows)]
    job: Option<mahcode_tools::process_tree::Job>,
}

/// Prepare `command` before `spawn()`.
///
/// On Windows, sets `CREATE_SUSPENDED | CREATE_NO_WINDOW` so the child can be
/// assigned to a job object before it runs any code or spawns descendants.
/// On Unix, this is a no-op.
#[inline]
pub(crate) fn prepare(command: &mut Command) {
    #[cfg(windows)]
    mahcode_tools::process_tree::prepare(command);
    #[cfg(not(windows))]
    let _ = command;
}

/// Adopt a newly spawned `child` into an owned Windows job object and resume it.
///
/// On Windows, if adopting fails, `mahcode_tools::process_tree::adopt_job` kills
/// the child so it never runs untracked. Because the guard owns the [`Job`]
/// handle directly instead of looking up a PID, stale drops can never hit a
/// reused PID. On Unix, this is a no-op.
#[inline]
pub(crate) fn adopt(child: &mut Child) -> std::io::Result<ChildTreeGuard> {
    #[cfg(windows)]
    {
        let job = mahcode_tools::process_tree::adopt_job(child)?;
        Ok(ChildTreeGuard { job: Some(job) })
    }
    #[cfg(not(windows))]
    {
        let _ = child;
        Ok(ChildTreeGuard::default())
    }
}

/// Run `command` to completion and collect its output, keeping its Windows job
/// object guard alive until it exits or the future is dropped.
///
/// On Windows, `stdin` is set to `Stdio::null()` and `stdout`/`stderr` are
/// piped to match `Command::output()` semantics, `prepare` sets
/// `CREATE_SUSPENDED | CREATE_NO_WINDOW`, and dropping the future (for example
/// on timeout) drops the [`ChildTreeGuard`], terminating the entire process
/// tree. On Unix this is a thin wrapper around `command.output().await`.
pub(crate) async fn output(command: &mut Command) -> std::io::Result<std::process::Output> {
    #[cfg(not(windows))]
    {
        command.output().await
    }
    #[cfg(windows)]
    {
        command
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped());
        prepare(command);
        let mut child = command.spawn()?;
        let _guard = adopt(&mut child)?;
        child.wait_with_output().await
    }
}

impl ChildTreeGuard {
    /// Terminate the entire process tree on Windows. No-op on Unix.
    #[inline]
    pub(crate) fn kill(&self) {
        #[cfg(windows)]
        if let Some(job) = &self.job {
            job.terminate();
        }
    }

    /// Whether any non-conhost process in the owned job is still running.
    #[cfg(all(test, windows))]
    pub(crate) fn is_active(&self) -> bool {
        self.job
            .as_ref()
            .is_some_and(mahcode_tools::process_tree::Job::is_active)
    }

    /// `(pid, image_name)` of non-conhost processes currently inside the owned job.
    #[cfg(all(test, windows))]
    pub(crate) fn running_pids(&self) -> Vec<(u32, String)> {
        self.job
            .as_ref()
            .map_or_else(Vec::new, mahcode_tools::process_tree::Job::running_pids)
    }
}

impl Drop for ChildTreeGuard {
    fn drop(&mut self) {
        self.kill();
    }
}

#[cfg(test)]
#[path = "child_tree_tests.rs"]
mod child_tree_tests;
