//! Unix signal helpers for the background-process registry.
//!
//! Native background processes are spawned as process-group leaders, so
//! their pid doubles as the process-group id. On non-unix targets liveness
//! checks report `false` and termination is unsupported.

use std::time::Duration;

#[cfg(unix)]
const GRACE_POLL_INTERVAL: Duration = Duration::from_millis(50);

/// Whether a process with `pid` exists (including ones we may not signal).
#[cfg(unix)]
pub(crate) fn pid_alive(pid: u32) -> bool {
    let Ok(pid) = i32::try_from(pid) else {
        return false;
    };
    if pid <= 0 {
        return false;
    }
    // SAFETY: signal 0 performs only the existence/permission check.
    let result = unsafe { libc::kill(pid, 0) };
    result == 0 || std::io::Error::last_os_error().raw_os_error() == Some(libc::EPERM)
}

#[cfg(not(unix))]
pub(crate) fn pid_alive(_pid: u32) -> bool {
    false
}

/// Whether the native process `pid` or any member of the process group it
/// led is still alive (the leader may be gone while `cmd &` children run).
pub(crate) fn process_or_group_alive(pid: u32) -> bool {
    pid_alive(pid) || i32::try_from(pid).is_ok_and(|pgid| pgid > 1 && group_alive(pgid))
}

/// Whether any member of process group `pgid` still exists.
#[cfg(unix)]
fn group_alive(pgid: i32) -> bool {
    // SAFETY: signal 0 performs only the existence/permission check.
    let result = unsafe { libc::killpg(pgid, 0) };
    result == 0 || std::io::Error::last_os_error().raw_os_error() == Some(libc::EPERM)
}

#[cfg(not(unix))]
fn group_alive(_pgid: i32) -> bool {
    false
}

#[cfg(unix)]
fn signal(pgid: i32, sig: libc::c_int) {
    // SAFETY: `killpg`/`kill` have no memory-safety preconditions; callers
    // guarantee `pgid > 1` so we never target our own group or init. ESRCH
    // (already gone) is ignored.
    unsafe {
        if libc::killpg(pgid, sig) != 0 {
            libc::kill(pgid, sig);
        }
    }
}

/// Send SIGTERM to the process group led by `pid`, then SIGKILL any
/// survivors after `grace` on a background thread. Returns immediately.
#[cfg(unix)]
pub(crate) fn terminate_group(pid: u32, grace: Duration) -> Result<(), String> {
    let pgid = i32::try_from(pid)
        .ok()
        .filter(|pgid| *pgid > 1)
        .ok_or_else(|| format!("refusing to signal pid {pid}"))?;
    signal(pgid, libc::SIGTERM);
    std::thread::spawn(move || {
        let deadline = std::time::Instant::now() + grace;
        while std::time::Instant::now() < deadline {
            if !group_alive(pgid) {
                return;
            }
            std::thread::sleep(GRACE_POLL_INTERVAL);
        }
        signal(pgid, libc::SIGKILL);
    });
    Ok(())
}

#[cfg(not(unix))]
pub(crate) fn terminate_group(_pid: u32, _grace: Duration) -> Result<(), String> {
    Err("killing background processes is not supported on this platform".into())
}
