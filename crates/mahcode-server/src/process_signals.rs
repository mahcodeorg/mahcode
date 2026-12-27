//! Signal helpers for the background-process registry.
//!
//! Native background processes are spawned as process-group leaders, so
//! their pid doubles as the process-group id.

#[cfg_attr(unix, path = "process_signals/unix.rs")]
#[cfg_attr(windows, path = "process_signals/windows.rs")]
mod os;

use os::group_alive;
pub(crate) use os::{pid_alive, terminate_group};

/// Whether the native process `pid` or any member of the process group it
/// led is still alive (the leader may be gone while `cmd &` children run).
pub(crate) fn process_or_group_alive(pid: u32) -> bool {
    pid_alive(pid) || i32::try_from(pid).is_ok_and(|pgid| pgid > 1 && group_alive(pgid))
}
