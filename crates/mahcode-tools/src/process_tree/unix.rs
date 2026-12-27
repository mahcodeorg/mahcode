//! Process groups: the leader's pid is the group id.

use crate::process_group::Signal;

/// Whether any member of process group `pgid` is still alive.
pub(crate) fn group_alive(pgid: i32) -> bool {
    if pgid <= 1 {
        return false;
    }
    // SAFETY: signal 0 performs only the existence/permission check.
    let result = unsafe { libc::killpg(pgid, 0) };
    result == 0 || std::io::Error::last_os_error().raw_os_error() == Some(libc::EPERM)
}

pub(crate) fn signal_group(pgid: i32, signal: Signal) {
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
