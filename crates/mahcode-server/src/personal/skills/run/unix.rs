//! A skill program leads a process group of its own.

use tokio::process::{Child, Command};

pub(super) fn prepare(command: &mut Command) {
    command.process_group(0);
}

pub(super) fn started(child: Child) -> std::io::Result<Child> {
    Ok(child)
}

/// The process group the program leads. Killed when dropped, so a daemon that
/// shuts down mid-run leaves nothing either.
pub(super) struct Group(pub(super) Option<u32>);

impl Group {
    fn signal(&self, signal: libc::c_int) {
        if let Some(pid) = self.0.and_then(|pid| i32::try_from(pid).ok()).filter(|p| *p > 1) {
            // SAFETY: no memory-safety preconditions; `pid > 1` is a group we
            // created. A group that is already gone is ignored.
            unsafe { libc::killpg(pid, signal) };
        }
    }

    pub(super) fn terminate(&self) {
        self.signal(libc::SIGTERM);
    }

    pub(super) fn kill(&self) {
        self.signal(libc::SIGKILL);
    }
}

impl Drop for Group {
    fn drop(&mut self) {
        self.kill();
    }
}
