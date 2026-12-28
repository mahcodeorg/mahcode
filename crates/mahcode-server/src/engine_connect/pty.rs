//! A CLI running in a pseudo-terminal. Dropping the session ends every process
//! in it and releases the terminal.

use std::io::Write;
use std::path::Path;
use std::sync::Arc;
#[cfg(unix)]
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use portable_pty::{ChildKiller, CommandBuilder, MasterPty, PtySize, native_pty_system};
use tokio::sync::{mpsc, oneshot};

/// Wide PTY so sign-in links and `sk-ant-oat01-...` tokens never wrap.
const PTY_COLS: u16 = 1024;
const PTY_ROWS: u16 = 40;

pub(crate) struct PtySession {
    pub output: mpsc::UnboundedReceiver<String>,
    /// Resolves when the command itself ends.
    pub exit: oneshot::Receiver<()>,
    master: Box<dyn MasterPty + Send>,
    writer: Option<Box<dyn Write + Send>>,
    stop: Arc<AtomicBool>,
    #[cfg_attr(unix, allow(dead_code))]
    killer: Box<dyn ChildKiller + Send + Sync>,
    #[cfg_attr(not(unix), allow(dead_code))]
    pid: Option<u32>,
    #[cfg(unix)]
    child: Option<Box<dyn portable_pty::Child + Send + Sync>>,
    #[cfg(unix)]
    watch_lock: Arc<Mutex<()>>,
    #[cfg(windows)]
    job: mahcode_tools::process_tree::Job,
}

fn command(bin: &Path, args: &[&str]) -> CommandBuilder {
    #[cfg(windows)]
    if let Some(target) = crate::cli_command::resolve_npm_cmd_shim(bin) {
        let mut cmd = match target {
            crate::cli_command::ShimTarget::Exe(exe) => CommandBuilder::new(exe),
            crate::cli_command::ShimTarget::Script { node, script } => {
                let mut c = CommandBuilder::new(node);
                c.arg(script);
                c
            }
        };
        cmd.args(args);
        return cmd;
    }
    let mut cmd = CommandBuilder::new(bin);
    cmd.args(args);
    // A service has no terminal type of its own.
    #[cfg(unix)]
    cmd.env("TERM", "xterm-256color");
    cmd
}

/// Reads the terminal until its last process closes it or the session is
/// dropped, even if a process that left the session still holds it open.
#[cfg(unix)]
fn read_output(
    master: &(dyn MasterPty + Send),
    stop: Arc<AtomicBool>,
    chunks: mpsc::UnboundedSender<String>,
) -> std::io::Result<()> {
    use std::io::Read;
    use std::os::fd::{AsRawFd, FromRawFd};

    let fd = master.as_raw_fd().ok_or_else(|| std::io::Error::other("terminal has no descriptor"))?;
    // SAFETY: `fd` is open while `master` is borrowed; the duplicate is ours.
    let owned = unsafe { libc::fcntl(fd, libc::F_DUPFD_CLOEXEC, 0) };
    if owned < 0 {
        return Err(std::io::Error::last_os_error());
    }
    // SAFETY: `owned` is a fresh descriptor nothing else closes.
    let mut file = unsafe { std::fs::File::from_raw_fd(owned) };
    std::thread::spawn(move || {
        let mut buf = [0u8; 4096];
        while !stop.load(Ordering::Relaxed) {
            let mut wait = libc::pollfd { fd: file.as_raw_fd(), events: libc::POLLIN, revents: 0 };
            // SAFETY: one initialized `pollfd`.
            if unsafe { libc::poll(&raw mut wait, 1, 100) } == 0 {
                continue;
            }
            let Ok(n) = file.read(&mut buf) else { break };
            if n == 0 || chunks.send(String::from_utf8_lossy(&buf[..n]).into_owned()).is_err() {
                break;
            }
        }
    });
    Ok(())
}

/// Closing the pseudo console (dropping the master) ends the read. It drains
/// until then: an unread console can block its own close.
#[cfg(not(unix))]
fn read_output(
    master: &(dyn MasterPty + Send),
    _stop: Arc<AtomicBool>,
    chunks: mpsc::UnboundedSender<String>,
) -> std::io::Result<()> {
    let mut reader = master.try_clone_reader().map_err(std::io::Error::other)?;
    std::thread::spawn(move || {
        let mut buf = [0u8; 4096];
        while let Ok(n) = reader.read(&mut buf) {
            if n == 0 {
                break;
            }
            if chunks.send(String::from_utf8_lossy(&buf[..n]).into_owned()).is_err() {
                break;
            }
        }
    });
    Ok(())
}

#[cfg(windows)]
fn attach_job(
    child: &mut (dyn portable_pty::Child + Send + Sync),
) -> std::io::Result<mahcode_tools::process_tree::Job> {
    use std::os::windows::io::BorrowedHandle;
    let handle = child
        .as_raw_handle()
        .ok_or_else(|| std::io::Error::other("PTY child has no process handle"))?;
    // SAFETY: the child owns the handle and outlives the returned borrow.
    let process = unsafe { BorrowedHandle::borrow_raw(handle) };
    mahcode_tools::process_tree::Job::containing(process)
}

impl PtySession {
    pub(crate) fn spawn(bin: &Path, args: &[&str]) -> std::io::Result<Self> {
        let pair = native_pty_system()
            .openpty(PtySize { rows: PTY_ROWS, cols: PTY_COLS, pixel_width: 0, pixel_height: 0 })
            .map_err(std::io::Error::other)?;
        let mut cmd = command(bin, args);
        if let Some(home) = mahcode_core::platform::home_dir_or_account() {
            cmd.cwd(home);
        }
        let stop = Arc::new(AtomicBool::new(false));
        let (chunk_tx, output) = mpsc::unbounded_channel();
        read_output(pair.master.as_ref(), stop.clone(), chunk_tx)?;

        #[cfg_attr(unix, allow(unused_mut))]
        let mut child = pair.slave.spawn_command(cmd).map_err(std::io::Error::other)?;
        drop(pair.slave);
        #[cfg(windows)]
        let job = match attach_job(child.as_mut()) {
            Ok(job) => job,
            Err(error) => {
                let _ = child.kill();
                return Err(error);
            }
        };
        let killer = child.clone_killer();
        let pid = child.process_id();
        let (exit_tx, exit) = oneshot::channel();
        #[cfg(unix)]
        let watch_lock = {
            let watch_lock = Arc::new(Mutex::new(()));
            let watch_guard = Arc::clone(&watch_lock);
            let watch_stop = Arc::clone(&stop);
            if let Some(leader) = pid {
                std::thread::spawn(move || {
                    loop {
                        if watch_stop.load(Ordering::Relaxed) {
                            return;
                        }
                        let exited = {
                            let _guard = watch_guard.lock().unwrap_or_else(|e| e.into_inner());
                            if watch_stop.load(Ordering::Relaxed) {
                                return;
                            }
                            super::install::poll_exited_no_reap(leader)
                        };
                        if exited {
                            let _ = exit_tx.send(());
                            return;
                        }
                        std::thread::sleep(Duration::from_millis(50));
                    }
                });
            }
            watch_lock
        };
        #[cfg(not(unix))]
        std::thread::spawn(move || {
            let _ = child.wait();
            let _ = exit_tx.send(());
        });
        Ok(Self {
            output,
            exit,
            master: pair.master,
            writer: None,
            stop,
            killer,
            pid,
            #[cfg(unix)]
            child: Some(child),
            #[cfg(unix)]
            watch_lock,
            #[cfg(windows)]
            job,
        })
    }

    /// Types `text` and presses Enter, apart so a full-screen prompt does not
    /// take the Enter as part of a paste.
    pub(crate) async fn type_line(&mut self, text: &str) -> std::io::Result<()> {
        if self.writer.is_none() {
            self.writer = Some(self.master.take_writer().map_err(std::io::Error::other)?);
        }
        let Some(writer) = self.writer.as_mut() else {
            return Ok(());
        };
        writer.write_all(text.as_bytes())?;
        writer.flush()?;
        tokio::time::sleep(Duration::from_millis(500)).await;
        writer.write_all(b"\r")?;
        writer.flush()
    }
}

impl Drop for PtySession {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        // The command leads its own session, so its pid names the group that
        // holds everything it started. Keep the child unreaped until after
        // SIGHUP/SIGKILL so the OS cannot recycle its PGID early.
        #[cfg(unix)]
        if let Some(mut child) = self.child.take() {
            let pid = self.pid;
            let watch_lock = Arc::clone(&self.watch_lock);
            std::thread::spawn(move || {
                if let Some(pid) = pid {
                    super::install::end_group_blocking(pid);
                }
                let _guard = watch_lock.lock().unwrap_or_else(|e| e.into_inner());
                let _ = child.wait();
            });
        }
        #[cfg(windows)]
        {
            self.job.terminate();
            let _ = self.killer.kill();
        }
        #[cfg(not(any(unix, windows)))]
        let _ = self.killer.kill();
    }
}
