//! Running a skill program: no shell, a clean environment, bounded output and
//! time, and nothing left behind.

use std::ffi::OsStr;
use std::path::Path;
use std::process::{ExitStatus, Stdio};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use mahcode_agent::CancellationToken;

use tokio::io::{AsyncRead, AsyncReadExt as _};
use tokio::process::{Child, Command};
use tokio::sync::{Notify, oneshot};

/// The most a program may print.
pub(crate) const MAX_STDOUT: usize = 64 * 1024;
const MAX_STDERR: usize = 4 * 1024;

#[derive(Debug, Clone, Copy)]
pub(crate) struct Limits {
    pub timeout: Duration,
    /// Between SIGTERM and SIGKILL.
    pub grace: Duration,
}

pub(crate) const RUN: Limits =
    Limits { timeout: Duration::from_secs(60), grace: Duration::from_secs(5) };

/// Why the program was stopped.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Stopped {
    Timeout,
    TooMuchOutput,
    Cancelled,
}

#[derive(Debug)]
pub(crate) struct Ran {
    /// `None` when a signal ended it.
    pub code: Option<i32>,
    pub stdout: Vec<u8>,
    /// The first few KB.
    pub stderr: Vec<u8>,
    pub stopped: Option<Stopped>,
}

/// The process group the program leads. Killed when dropped, so a daemon that
/// shuts down mid-run leaves nothing either.
struct Group(Option<u32>);

impl Group {
    #[cfg(unix)]
    fn signal(&self, signal: libc::c_int) {
        if let Some(pid) = self.0.and_then(|pid| i32::try_from(pid).ok()).filter(|p| *p > 1) {
            // SAFETY: no memory-safety preconditions; `pid > 1` is a group we
            // created. A group that is already gone is ignored.
            unsafe { libc::killpg(pid, signal) };
        }
    }

    fn terminate(&self) {
        #[cfg(unix)]
        self.signal(libc::SIGTERM);
    }

    fn kill(&self) {
        #[cfg(unix)]
        self.signal(libc::SIGKILL);
    }
}

impl Drop for Group {
    fn drop(&mut self) {
        self.kill();
    }
}

type Buffer = Arc<Mutex<Vec<u8>>>;

/// Keep up to `max` bytes. `overflow` fires when there is more; without it the
/// rest is read and dropped.
async fn collect(
    pipe: impl AsyncRead + Unpin,
    into: Buffer,
    max: usize,
    overflow: Option<Arc<Notify>>,
) {
    let mut pipe = pipe;
    let mut chunk = [0_u8; 8192];
    while let Ok(n) = pipe.read(&mut chunk).await {
        if n == 0 {
            return;
        }
        let mut held = into.lock().unwrap_or_else(|e| e.into_inner());
        let room = max - held.len();
        held.extend_from_slice(&chunk[..n.min(room)]);
        if n > room
            && let Some(overflow) = &overflow
        {
            // Kept until waited for.
            overflow.notify_one();
            return;
        }
    }
}

fn spawn(
    program: &Path,
    args: &[impl AsRef<OsStr>],
    profile: Option<&str>,
) -> std::io::Result<Child> {
    let home = mahcode_core::platform::home_dir().unwrap_or_else(|| std::path::PathBuf::from("/"));
    let mut command = Command::new(program);
    command
        .args(args)
        .env_clear()
        .env("HOME", &home)
        .current_dir(&home)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    if let Some(path) = std::env::var_os("PATH") {
        command.env("PATH", path);
    }
    if let Some(profile) = profile {
        command.env("MAHCODE_SKILL_PROFILE", profile);
    }
    #[cfg(unix)]
    command.process_group(0);
    command.spawn()
}

/// A program being replaced by an update cannot be started for a moment.
async fn spawn_when_ready(
    program: &Path,
    args: &[impl AsRef<OsStr>],
    profile: Option<&str>,
) -> std::io::Result<Child> {
    for _ in 0..10 {
        match spawn(program, args, profile) {
            Err(error) if error.kind() == std::io::ErrorKind::ExecutableFileBusy => {
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
            other => return other,
        }
    }
    spawn(program, args, profile)
}

async fn supervise(
    mut child: Child,
    limits: Limits,
    cancel: CancellationToken,
    mut abandoned: oneshot::Receiver<()>,
) -> Ran {
    let mut group = Group(child.id());
    let (stdout, stderr) = (Buffer::default(), Buffer::default());
    let overflow = Arc::new(Notify::new());
    let mut too_much = false;
    let mut readers = tokio::task::JoinSet::new();
    if let Some(pipe) = child.stdout.take() {
        readers.spawn(collect(pipe, stdout.clone(), MAX_STDOUT, Some(overflow.clone())));
    }
    if let Some(pipe) = child.stderr.take() {
        readers.spawn(collect(pipe, stderr.clone(), MAX_STDERR, None));
    }
    let mut stopped = None;
    let mut status: Option<ExitStatus> = tokio::select! {
        status = child.wait() => status.ok(),
        () = cancel.cancelled() => { stopped = Some(Stopped::Cancelled); None }
        _ = &mut abandoned => { stopped = Some(Stopped::Cancelled); None }
        () = tokio::time::sleep(limits.timeout) => { stopped = Some(Stopped::Timeout); None }
        () = overflow.notified() => { too_much = true; None }
    };
    if too_much {
        stopped = Some(Stopped::TooMuchOutput);
    }
    if stopped.is_some() {
        group.terminate();
        status = match tokio::time::timeout(limits.grace, child.wait()).await {
            Ok(status) => status.ok(),
            Err(_) => {
                group.kill();
                child.wait().await.ok()
            }
        };
    }
    // Whatever it started and left in its group goes with it.
    group.kill();
    group.0 = None;
    // Something that left the group may hold the pipes open: do not wait for it.
    let _ = tokio::time::timeout(Duration::from_secs(1), async {
        while readers.join_next().await.is_some() {}
    })
    .await;
    // It may have ended on its own before the output was found to be too long.
    if tokio::time::timeout(Duration::ZERO, overflow.notified()).await.is_ok() {
        stopped.get_or_insert(Stopped::TooMuchOutput);
    }
    let take = |buffer: Buffer| std::mem::take(&mut *buffer.lock().unwrap_or_else(|e| e.into_inner()));
    Ran {
        code: status.and_then(|s| s.code()),
        stdout: take(stdout),
        stderr: take(stderr),
        stopped,
    }
}

/// Run `program`. Cancelling `cancel`, or dropping the returned future, stops it.
pub(crate) async fn run(
    program: &Path,
    args: &[impl AsRef<OsStr>],
    profile: Option<&str>,
    limits: Limits,
    cancel: &CancellationToken,
) -> std::io::Result<Ran> {
    let child = spawn_when_ready(program, args, profile).await?;
    // Dropped with this future, which tells the supervisor to stop.
    let (_waiting, abandoned) = oneshot::channel();
    // Its own task, so the program is stopped and reaped even if nobody waits.
    tokio::spawn(supervise(child, limits, cancel.clone(), abandoned))
        .await
        .map_err(std::io::Error::other)
}

/// The first line of `stderr`, without control characters and not too long.
pub(crate) fn error_line(stderr: &[u8]) -> String {
    let text = String::from_utf8_lossy(stderr);
    let line = text.lines().map(str::trim).find(|line| !line.is_empty()).unwrap_or_default();
    line.chars().map(|c| if c.is_control() { ' ' } else { c }).take(300).collect()
}
