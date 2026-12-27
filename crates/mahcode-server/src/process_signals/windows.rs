//! Windows side of the background-process registry.
//!
//! Only processes this daemon started are known, by their job object (see
//! [`mahcode_tools::process_tree`]). Jobs are killed when the daemon ends, so
//! after a restart every recorded pid counts as dead, also when Windows has
//! since given it to another process.

use std::time::Duration;

use mahcode_tools::process_tree;

pub(crate) fn pid_alive(pid: u32) -> bool {
    process_tree::is_alive(pid)
}

/// A tree covers its leader and descendants, so there is no separate group.
pub(super) fn group_alive(_pgid: i32) -> bool {
    false
}

/// End the tree at once: Windows has no polite stop to wait `grace` for.
pub(crate) fn terminate_group(pid: u32, _grace: Duration) -> Result<(), String> {
    if process_tree::kill(pid) {
        Ok(())
    } else {
        Err(format!(
            "refusing to kill pid {pid}: it is not a process of this daemon"
        ))
    }
}
