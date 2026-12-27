//! Not handled yet: only `kill_on_drop` ends the program.

use tokio::process::{Child, Command};

pub(super) fn prepare(_command: &mut Command) {}

pub(super) fn started(child: Child) -> std::io::Result<Child> {
    Ok(child)
}

/// The process group the program leads. Killed when dropped, so a daemon that
/// shuts down mid-run leaves nothing either.
pub(super) struct Group(pub(super) Option<u32>);

impl Group {
    pub(super) fn terminate(&self) {}

    pub(super) fn kill(&self) {}
}

impl Drop for Group {
    fn drop(&mut self) {
        self.kill();
    }
}
