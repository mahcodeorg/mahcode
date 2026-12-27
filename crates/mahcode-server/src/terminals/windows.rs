//! Web terminals on Windows: ConPTY, PowerShell, and a job object per terminal
//! so closing one ends everything started in it.
//!
//! The job is attached right after the spawn (ConPTY offers no suspended
//! start). A process started in that instant is still attached to the
//! terminal's console, and closing the pseudo console ends it too.

use std::io;
use std::os::windows::io::{BorrowedHandle, OwnedHandle};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use portable_pty::{Child, ChildKiller, CommandBuilder, MasterPty, PtySize};

use mahcode_tools::process_tree::{Job, wait_for_exit};

use super::TerminalEntry;

/// How long ConPTY gets to render the last output of an ended shell.
const LAST_OUTPUT_GRACE: Duration = Duration::from_millis(200);

/// PowerShell (`pwsh` first), or the command prompt when there is none.
pub(super) fn shell_command() -> CommandBuilder {
    match mahcode_tools::shell::powershell() {
        Some(program) => {
            let mut command = CommandBuilder::new(program);
            command.arg("-NoLogo");
            command
        }
        None => {
            CommandBuilder::new(std::env::var_os("ComSpec").unwrap_or_else(|| "cmd.exe".into()))
        }
    }
}

pub(super) fn working_dir(cwd: &str) -> PathBuf {
    mahcode_core::platform::strip_verbatim_prefix(PathBuf::from(cwd))
}

pub(super) fn resolve_spawn_cwd(cwd: &str) -> String {
    if Path::new(cwd).is_dir() {
        return cwd.to_string();
    }
    mahcode_core::platform::home_dir()
        .filter(|home| home.is_dir())
        .unwrap_or_else(std::env::temp_dir)
        .to_string_lossy()
        .into_owned()
}

/// Kills the shell together with everything it started.
#[derive(Debug)]
struct TreeKiller {
    job: Arc<Job>,
}

impl ChildKiller for TreeKiller {
    fn kill(&mut self) -> io::Result<()> {
        self.job.terminate();
        Ok(())
    }

    fn clone_killer(&self) -> Box<dyn ChildKiller + Send + Sync> {
        Box::new(Self {
            job: Arc::clone(&self.job),
        })
    }
}

fn process_of(child: &dyn Child) -> io::Result<BorrowedHandle<'_>> {
    let handle = child
        .as_raw_handle()
        .ok_or_else(|| io::Error::other("the terminal has no process handle"))?;
    // SAFETY: the child owns the handle and outlives the returned borrow.
    Ok(unsafe { BorrowedHandle::borrow_raw(handle) })
}

/// A shell that cannot be put into a job is killed rather than left loose.
pub(super) fn killer(
    child: &mut (dyn Child + Send + Sync),
) -> io::Result<Box<dyn ChildKiller + Send + Sync>> {
    let job = process_of(child).and_then(Job::containing);
    match job {
        Ok(job) => Ok(Box::new(TreeKiller { job: Arc::new(job) })),
        Err(error) => {
            let _ = child.kill();
            Err(error)
        }
    }
}

/// Stands in for a pseudo console that was closed, so that the terminal does
/// not look like one still waiting for its shell to be started.
struct ClosedPty;

impl MasterPty for ClosedPty {
    fn resize(&self, _size: PtySize) -> anyhow::Result<()> {
        Ok(())
    }

    fn get_size(&self) -> anyhow::Result<PtySize> {
        Ok(PtySize::default())
    }

    fn try_clone_reader(&self) -> anyhow::Result<Box<dyn io::Read + Send>> {
        anyhow::bail!("the terminal has exited")
    }

    fn take_writer(&self) -> anyhow::Result<Box<dyn io::Write + Send>> {
        anyhow::bail!("the terminal has exited")
    }
}

/// ConPTY keeps the output pipe open after the shell ends, so the reader would
/// never finish: close the pseudo console once the shell is gone. The reader
/// then reports the exit as it does everywhere.
pub(super) fn close_pty_on_exit(entry: &Arc<TerminalEntry>, child: &(dyn Child + Send + Sync)) {
    let process: OwnedHandle = match process_of(child).and_then(|p| p.try_clone_to_owned()) {
        Ok(process) => process,
        Err(error) => {
            tracing::warn!(%error, "cannot watch the terminal's shell");
            return;
        }
    };
    let entry = Arc::clone(entry);
    std::thread::spawn(move || {
        if wait_for_exit(std::os::windows::io::AsHandle::as_handle(&process)).is_err() {
            return;
        }
        std::thread::sleep(LAST_OUTPUT_GRACE);
        // The input side first: the console host waits for it too.
        drop(entry.writer.lock().expect("writer lock poisoned").take());
        // Dropped outside the lock: resize and close must not wait for it.
        let console = entry
            .master
            .lock()
            .expect("master lock poisoned")
            .replace(Box::new(ClosedPty));
        drop(console);
    });
}
