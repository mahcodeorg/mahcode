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
    pid: Option<u32>,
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

/// Adopt a newly spawned `child` into its Windows job object and resume it.
///
/// On Windows, if adopting fails, `mahcode_tools::process_tree::adopt` kills
/// the child so it never runs untracked. On Unix, this is a no-op.
#[inline]
pub(crate) fn adopt(child: &mut Child) -> std::io::Result<ChildTreeGuard> {
    #[cfg(windows)]
    {
        mahcode_tools::process_tree::adopt(child)?;
        Ok(ChildTreeGuard { pid: child.id() })
    }
    #[cfg(not(windows))]
    {
        let _ = child;
        Ok(ChildTreeGuard::default())
    }
}

impl ChildTreeGuard {
    /// Terminate the entire process tree on Windows. No-op on Unix.
    #[inline]
    pub(crate) fn kill(&self) {
        #[cfg(windows)]
        if let Some(pid) = self.pid {
            mahcode_tools::process_tree::kill(pid);
        }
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
