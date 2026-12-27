//! Process trees on Windows: one job object per spawned command.
//!
//! Every job is created with `KILL_ON_JOB_CLOSE`, so a command and everything
//! it starts die when the job is terminated, when its last handle is dropped,
//! and when this process ends for any reason (shutdown, crash, `taskkill`).
//! Breakaway is not allowed, so descendants cannot leave the job.
//!
//! There is no `SIGTERM`: a console control event only reaches processes that
//! share the sender's console, and commands run on their own hidden one. So
//! "stop politely, then kill" is a single immediate termination here.
//!
//! A command is created suspended, put into its job and only then resumed, so
//! it cannot start a child outside the job.

use std::collections::HashMap;
use std::io;
use std::os::windows::io::{AsRawHandle, BorrowedHandle, FromRawHandle, OwnedHandle, RawHandle};
use std::sync::{LazyLock, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use crate::process_group::Signal;

use windows_sys::Win32::Foundation::{INVALID_HANDLE_VALUE, WAIT_OBJECT_0, WAIT_TIMEOUT};
use windows_sys::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, TH32CS_SNAPTHREAD, THREADENTRY32, Thread32First, Thread32Next,
};
use windows_sys::Win32::System::JobObjects::{
    AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
    JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectBasicProcessIdList,
    JobObjectExtendedLimitInformation, QueryInformationJobObject, SetInformationJobObject,
    TerminateJobObject,
};
use windows_sys::Win32::System::Threading::{
    CREATE_NO_WINDOW, CREATE_SUSPENDED, GetExitCodeProcess, INFINITE, OpenProcess, OpenThread,
    PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE, QueryFullProcessImageNameW,
    ResumeThread, THREAD_SUSPEND_RESUME, WaitForSingleObject,
};

/// Exit code of processes ended through their job.
const KILLED_EXIT_CODE: u32 = 1;
/// How long an emptied tree keeps its process handle, which keeps Windows from
/// giving the pid to someone else while the owner is still recording the exit.
const EMPTY_RETENTION: Duration = Duration::from_secs(10);

/// A job object that kills its processes when dropped.
#[derive(Debug)]
pub struct Job(OwnedHandle);

impl Job {
    /// A new job holding `process` and whatever it starts from now on.
    pub fn containing(process: BorrowedHandle<'_>) -> io::Result<Self> {
        // SAFETY: no security attributes and no name; the result is checked.
        let raw = unsafe { CreateJobObjectW(std::ptr::null(), std::ptr::null()) };
        if raw.is_null() {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: `raw` is a handle this call just opened and nothing else owns.
        let job = Self(unsafe { OwnedHandle::from_raw_handle(raw as RawHandle) });
        // SAFETY: an all-zero limit structure is valid and means "no limits".
        let mut limits: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = unsafe { std::mem::zeroed() };
        limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        // SAFETY: the structure and its size match the information class.
        let set = unsafe {
            SetInformationJobObject(
                job.raw(),
                JobObjectExtendedLimitInformation,
                (&raw const limits).cast(),
                size_of_val(&limits) as u32,
            )
        };
        // SAFETY: both handles are open for the duration of the call.
        if set == 0 || unsafe { AssignProcessToJobObject(job.raw(), process.as_raw_handle()) } == 0
        {
            return Err(io::Error::last_os_error());
        }
        Ok(job)
    }

    fn raw(&self) -> windows_sys::Win32::Foundation::HANDLE {
        self.0.as_raw_handle()
    }

    /// Whether any process of the job is still running.
    pub fn is_active(&self) -> bool {
        !self.running().is_empty()
    }

    /// `(pid, image_name)` of the processes still running (excluding `conhost.exe`).
    pub fn running_pids(&self) -> Vec<(u32, String)> {
        // SAFETY: an all-zero list is a valid output buffer.
        let mut list: ProcessIdList = unsafe { std::mem::zeroed() };
        // SAFETY: the buffer and its size match the information class. A tree
        // too large for it is still reported, with the ids that fit.
        unsafe {
            QueryInformationJobObject(
                self.raw(),
                JobObjectBasicProcessIdList,
                (&raw mut list).cast(),
                size_of_val(&list) as u32,
                std::ptr::null_mut(),
            )
        };
        let count = (list.listed as usize).min(list.ids.len());
        list.ids[..count]
            .iter()
            .filter_map(|id| {
                let pid = u32::try_from(*id).ok()?;
                let name = running_image(pid)?;
                (!name.eq_ignore_ascii_case("conhost.exe")).then_some((pid, name))
            })
            .collect()
    }

    /// Image names of the processes still running. The console host Windows
    /// starts for a command is left out: it lingers a moment after the command
    /// and is not something the command started.
    fn running(&self) -> Vec<String> {
        self.running_pids().into_iter().map(|(_, name)| name).collect()
    }

    /// End every process of the job now.
    pub fn terminate(&self) {
        // SAFETY: the job handle is open. An empty job is not an error.
        unsafe { TerminateJobObject(self.raw(), KILLED_EXIT_CODE) };
    }
}

/// Block until `process` ends and return its exit code.
pub fn wait_for_exit(process: BorrowedHandle<'_>) -> io::Result<u32> {
    let handle = process.as_raw_handle();
    // SAFETY: the handle stays open while borrowed.
    if unsafe { WaitForSingleObject(handle, INFINITE) } != WAIT_OBJECT_0 {
        return Err(io::Error::last_os_error());
    }
    let mut code = 0;
    // SAFETY: the handle is open and `code` is a valid output.
    if unsafe { GetExitCodeProcess(handle, &mut code) } == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(code)
}

/// `JOBOBJECT_BASIC_PROCESS_ID_LIST` with room for many ids.
#[repr(C)]
struct ProcessIdList {
    _assigned: u32,
    listed: u32,
    ids: [usize; 1024],
}

/// The image name of `pid` if it is still running.
fn running_image(pid: u32) -> Option<String> {
    let access = PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SYNCHRONIZE;
    // SAFETY: opening by id; a null result is handled.
    let raw = unsafe { OpenProcess(access, 0, pid) };
    if raw.is_null() {
        return None;
    }
    // SAFETY: `raw` is a handle this call just opened.
    let process = unsafe { OwnedHandle::from_raw_handle(raw as RawHandle) };
    // An ended process is signalled, though the job may still list it.
    // SAFETY: the handle is open and has the synchronize right.
    if unsafe { WaitForSingleObject(process.as_raw_handle(), 0) } != WAIT_TIMEOUT {
        return None;
    }
    let mut name = [0u16; 1024];
    let mut length = name.len() as u32;
    // SAFETY: `length` holds the size of `name`.
    let ok = unsafe {
        QueryFullProcessImageNameW(process.as_raw_handle(), 0, name.as_mut_ptr(), &mut length)
    };
    // A process already being torn down has no image name left to read.
    if ok == 0 {
        return None;
    }
    let path = std::path::PathBuf::from(String::from_utf16_lossy(&name[..length as usize]));
    Some(path.file_name()?.to_string_lossy().into_owned())
}

struct Tree {
    job: Job,
    _process: OwnedHandle,
    empty_since: Option<Instant>,
}

/// Trees of the commands this process started, by the leader's pid. A pid
/// that is not here was not started by this process (or is long gone), so a
/// reused pid is never mistaken for an old command.
static TREES: LazyLock<Mutex<HashMap<u32, Tree>>> = LazyLock::new(Mutex::default);

fn trees() -> MutexGuard<'static, HashMap<u32, Tree>> {
    TREES.lock().unwrap_or_else(|e| e.into_inner())
}

/// Make `command` start suspended and without a console window; follow every
/// spawn with [`adopt`].
pub fn prepare(command: &mut tokio::process::Command) {
    command.creation_flags(CREATE_SUSPENDED | CREATE_NO_WINDOW);
}

/// Put a child of a [`prepare`]d command into its own job and let it run. A
/// child that cannot be tracked is killed: it never runs untracked.
pub fn adopt(child: &mut tokio::process::Child) -> io::Result<()> {
    let adopted = track(child).and_then(resume);
    if adopted.is_err() {
        let _ = child.start_kill();
    }
    adopted
}

/// Put a child of a [`prepare`]d command into an owned [`Job`] and let it run,
/// without registering it in the PID-keyed `TREES` map. Dropping the returned
/// [`Job`] closes the `KILL_ON_JOB_CLOSE` handle without any PID-reuse hazard.
/// A child that cannot be placed in a job or resumed is killed immediately.
pub fn adopt_job(child: &mut tokio::process::Child) -> io::Result<Job> {
    let adopted = (|| -> io::Result<Job> {
        let (Some(pid), Some(handle)) = (child.id(), child.raw_handle()) else {
            return Err(io::Error::other("the process already ended"));
        };
        // SAFETY: the child owns the handle and outlives this borrow.
        let process = unsafe { BorrowedHandle::borrow_raw(handle) };
        let job = Job::containing(process)?;
        resume(pid)?;
        Ok(job)
    })();
    if adopted.is_err() {
        let _ = child.start_kill();
    }
    adopted
}

fn track(child: &tokio::process::Child) -> io::Result<u32> {
    let (Some(pid), Some(handle)) = (child.id(), child.raw_handle()) else {
        return Err(io::Error::other("the process already ended"));
    };
    // SAFETY: the child owns the handle and outlives this borrow.
    let process = unsafe { BorrowedHandle::borrow_raw(handle) };
    let tree = Tree {
        job: Job::containing(process)?,
        _process: process.try_clone_to_owned()?,
        empty_since: None,
    };
    let mut trees = trees();
    let now = Instant::now();
    trees.retain(|_, tree| {
        if tree.job.is_active() {
            return true;
        }
        now.duration_since(*tree.empty_since.get_or_insert(now)) < EMPTY_RETENTION
    });
    trees.insert(pid, tree);
    Ok(pid)
}

/// Resume the threads of a process created suspended.
fn resume(pid: u32) -> io::Result<()> {
    // SAFETY: a plain snapshot request; the result is checked.
    let raw = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0) };
    if raw == INVALID_HANDLE_VALUE {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: `raw` is a handle this call just opened.
    let snapshot = unsafe { OwnedHandle::from_raw_handle(raw as RawHandle) };
    // SAFETY: an all-zero entry is valid once `dwSize` is set.
    let mut entry: THREADENTRY32 = unsafe { std::mem::zeroed() };
    entry.dwSize = size_of::<THREADENTRY32>() as u32;
    let mut resumed = false;
    // SAFETY: the snapshot is open and `entry` is correctly sized.
    let mut more = unsafe { Thread32First(snapshot.as_raw_handle(), &mut entry) };
    while more != 0 {
        if entry.th32OwnerProcessID == pid {
            // SAFETY: opening a thread by id; a null result is skipped.
            let thread = unsafe { OpenThread(THREAD_SUSPEND_RESUME, 0, entry.th32ThreadID) };
            if !thread.is_null() {
                // SAFETY: `thread` is a handle this call just opened.
                let thread = unsafe { OwnedHandle::from_raw_handle(thread as RawHandle) };
                // SAFETY: the handle has the suspend/resume right.
                resumed |= unsafe { ResumeThread(thread.as_raw_handle()) } != u32::MAX;
            }
        }
        // SAFETY: as above.
        more = unsafe { Thread32Next(snapshot.as_raw_handle(), &mut entry) };
    }
    if resumed {
        Ok(())
    } else {
        Err(io::Error::other("could not resume the started process"))
    }
}

/// Whether anything of the tree led by `pid` still runs.
pub fn is_alive(pid: u32) -> bool {
    trees().get(&pid).is_some_and(|tree| tree.job.is_active())
}

/// End the whole tree led by `pid`. `false` when this process has no such tree.
pub fn kill(pid: u32) -> bool {
    trees().get(&pid).map(|tree| tree.job.terminate()).is_some()
}

/// The registry's process-group id is the leader's pid here.
pub(crate) fn group_alive(pgid: i32) -> bool {
    u32::try_from(pgid).is_ok_and(is_alive)
}

/// There is nothing gentler than ending the job, so both signals do.
pub(crate) fn signal_group(pgid: i32, _signal: Signal) {
    if let Ok(pid) = u32::try_from(pgid) {
        kill(pid);
    }
}

/// Whether `pid` currently names a running process (zero subprocess overhead).
pub fn pid_is_running(pid: u32) -> bool {
    let access = PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SYNCHRONIZE;
    // SAFETY: opening by id; a null result is handled.
    let raw = unsafe { OpenProcess(access, 0, pid) };
    if raw.is_null() {
        return false;
    }
    // SAFETY: `raw` is a handle this call just opened.
    let process = unsafe { OwnedHandle::from_raw_handle(raw as RawHandle) };
    // SAFETY: the handle is open and has the synchronize right.
    unsafe { WaitForSingleObject(process.as_raw_handle(), 0) == WAIT_TIMEOUT }
}

/// Whether `pid` is a running process of the same program as this one. A pid
/// alone says little: Windows reuses them quickly.
pub fn runs_this_program(pid: u32) -> bool {
    let this = std::env::current_exe().ok();
    match (
        running_image(pid),
        this.as_ref().and_then(|p| p.file_name()),
    ) {
        (Some(other), Some(this)) => this.eq_ignore_ascii_case(other),
        _ => false,
    }
}

/// What still runs of the tree led by `pid`, by image name.
#[cfg(test)]
pub(crate) fn running_names(pid: u32) -> Vec<String> {
    trees()
        .get(&pid)
        .map(|tree| tree.job.running())
        .unwrap_or_default()
}
