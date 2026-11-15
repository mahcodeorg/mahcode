//! RAII ownership of a spawned command's process group.
//!
//! Turn-scoped commands (the `shell` tool) are spawned as the leader of a
//! fresh process group. [`ProcessGroupGuard`] owns that group and sends
//! `SIGKILL` to every member when dropped, so cancelling a turn (which drops
//! the tool future) or an explicit cancel/timeout also terminates the
//! command's children, grandchildren and backgrounded jobs — not only the
//! `sh` leader.
//!
//! On non-unix targets the guard is inert; callers still rely on
//! `kill_on_drop(true)` to terminate the direct child.

use std::time::Duration;

/// Grace period between `SIGTERM` and `SIGKILL` on explicit termination.
pub(crate) const TERMINATE_GRACE: Duration = Duration::from_secs(2);
const GRACE_POLL_INTERVAL: Duration = Duration::from_millis(20);

/// Owns the process group of a spawned child and kills it on drop unless
/// [`disarm`](Self::disarm)ed.
#[derive(Debug)]
pub(crate) struct ProcessGroupGuard {
    /// Process-group id (equal to the leader's pid). `None` once disarmed or
    /// when unavailable/unsupported.
    pgid: Option<i32>,
}

impl ProcessGroupGuard {
    /// Takes ownership of the group led by `child`. The child must have been
    /// spawned with `process_group(0)` so its pid is also its pgid.
    pub(crate) fn new(child: &tokio::process::Child) -> Self {
        let pgid = child
            .id()
            .and_then(|pid| i32::try_from(pid).ok())
            // Never target pgid 0 (our own group) or 1 (init).
            .filter(|pgid| *pgid > 1);
        Self { pgid }
    }

    /// Releases ownership without signalling the group.
    pub(crate) fn disarm(&mut self) {
        self.pgid = None;
    }

    /// Terminates the whole group: `SIGTERM`, up to [`TERMINATE_GRACE`] for
    /// the leader to exit, then `SIGKILL` to any survivors. Finally reaps the
    /// leader. Disarms the guard.
    pub(crate) async fn terminate(&mut self, child: &mut tokio::process::Child) {
        if let Some(pgid) = self.pgid {
            signal_group(pgid, Signal::Term);
            let deadline = tokio::time::Instant::now() + TERMINATE_GRACE;
            while tokio::time::Instant::now() < deadline {
                // The leader stays a zombie (holding the pgid) until reaped,
                // so `try_wait` is the only reliable exit check here.
                match child.try_wait() {
                    Ok(Some(_)) | Err(_) => break,
                    Ok(None) => tokio::time::sleep(GRACE_POLL_INTERVAL).await,
                }
            }
            // Descendants may ignore SIGTERM or outlive the leader.
            signal_group(pgid, Signal::Kill);
            self.pgid = None;
        }
        // Fallback for non-unix targets, and reaps the leader on unix.
        let _ = child.kill().await;
    }
}

impl Drop for ProcessGroupGuard {
    fn drop(&mut self) {
        if let Some(pgid) = self.pgid.take() {
            signal_group(pgid, Signal::Kill);
        }
    }
}

#[derive(Clone, Copy)]
enum Signal {
    Term,
    Kill,
}

#[cfg(unix)]
fn signal_group(pgid: i32, signal: Signal) {
    let sig = match signal {
        Signal::Term => libc::SIGTERM,
        Signal::Kill => libc::SIGKILL,
    };
    // SAFETY: `killpg` has no memory-safety preconditions; `pgid > 1` is
    // enforced at construction. ESRCH (group already gone) is ignored.
    unsafe {
        libc::killpg(pgid, sig);
    }
}

#[cfg(not(unix))]
fn signal_group(_pgid: i32, _signal: Signal) {}
