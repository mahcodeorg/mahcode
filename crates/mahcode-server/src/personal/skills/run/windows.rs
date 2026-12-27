//! A skill program gets a job object of its own.

use tokio::process::{Child, Command};

use mahcode_tools::process_tree;

pub(super) fn prepare(command: &mut Command) {
    process_tree::prepare(command);
}

/// The program was created suspended: put it in its job and let it run.
pub(super) fn started(mut child: Child) -> std::io::Result<Child> {
    process_tree::adopt(&mut child)?;
    Ok(child)
}

/// The job of the program, by its pid. Ended when dropped, so a daemon that
/// shuts down mid-run leaves nothing either.
pub(super) struct Group(pub(super) Option<u32>);

impl Group {
    /// Windows has no polite stop.
    pub(super) fn terminate(&self) {
        self.kill();
    }

    pub(super) fn kill(&self) {
        if let Some(pid) = self.0 {
            process_tree::kill(pid);
        }
    }
}

impl Drop for Group {
    fn drop(&mut self) {
        self.kill();
    }
}
