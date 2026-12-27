//! The Win32 calls.

use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::ptr::{null, null_mut};
use std::time::Duration;

use windows_sys::Win32::Foundation::{CloseHandle, HANDLE, INVALID_HANDLE_VALUE, WAIT_OBJECT_0, WAIT_TIMEOUT};
use windows_sys::Win32::System::Console::{
    AttachConsole, CTRL_C_EVENT, FreeConsole, GenerateConsoleCtrlEvent, SetConsoleCtrlHandler,
};
use windows_sys::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
};
use windows_sys::Win32::System::Threading::{
    CreateMutexW, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE,
    QueryFullProcessImageNameW, ReleaseMutex, WaitForSingleObject,
};
use windows_sys::Win32::UI::Shell::ShellExecuteW;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    MB_ICONERROR, MB_ICONINFORMATION, MB_OK, MB_SETFOREGROUND, MessageBoxW, SW_SHOWNORMAL,
};

pub use windows_sys::Win32::System::Threading::CREATE_NO_WINDOW;

fn wide(text: impl AsRef<std::ffi::OsStr>) -> Vec<u16> {
    text.as_ref().encode_wide().chain([0]).collect()
}

struct Handle(HANDLE);

impl Drop for Handle {
    fn drop(&mut self) {
        // SAFETY: the handle was opened by this program and is closed once.
        unsafe { CloseHandle(self.0) };
    }
}

pub fn message(text: &str, error: bool) {
    let icon = if error { MB_ICONERROR } else { MB_ICONINFORMATION };
    // SAFETY: both strings are NUL-terminated and outlive the call.
    unsafe {
        MessageBoxW(
            null_mut(),
            wide(text).as_ptr(),
            wide("mahcode").as_ptr(),
            MB_OK | MB_SETFOREGROUND | icon,
        );
    }
}

/// A named mutex held until dropped.
pub struct Lock(Handle);

impl Lock {
    pub fn take(name: &str, timeout: Duration) -> Result<Self, String> {
        // SAFETY: the name is NUL-terminated and outlives the call.
        let handle = unsafe { CreateMutexW(null(), 0, wide(name).as_ptr()) };
        if handle.is_null() {
            return Err("mahcode could not start: no lock.".into());
        }
        let handle = Handle(handle);
        // SAFETY: the handle is open.
        if unsafe { WaitForSingleObject(handle.0, timeout.as_millis() as u32) } == WAIT_TIMEOUT {
            return Err("mahcode is still being started by an earlier click.".into());
        }
        // Also an abandoned mutex is ours now.
        Ok(Self(handle))
    }
}

impl Drop for Lock {
    fn drop(&mut self) {
        // SAFETY: this thread owns the mutex.
        unsafe { ReleaseMutex(self.0.0) };
    }
}

fn open_process(pid: u32) -> Option<Handle> {
    // SAFETY: plain call; a null result means no access or no such process.
    let handle = unsafe {
        OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SYNCHRONIZE, 0, pid)
    };
    (!handle.is_null()).then(|| Handle(handle))
}

fn image_path(process: &Handle) -> Option<PathBuf> {
    let mut buffer = vec![0u16; 32768];
    let mut length = buffer.len() as u32;
    // SAFETY: `length` is the size of `buffer`.
    let ok = unsafe { QueryFullProcessImageNameW(process.0, 0, buffer.as_mut_ptr(), &mut length) };
    (ok != 0).then(|| std::ffi::OsString::from_wide(&buffer[..length as usize]).into())
}

/// The program a running process was started from.
pub fn image_of(pid: u32) -> Option<PathBuf> {
    let process = open_process(pid)?;
    // SAFETY: the handle is open and may be waited on.
    let ended = unsafe { WaitForSingleObject(process.0, 0) } == WAIT_OBJECT_0;
    if ended { None } else { image_path(&process) }
}

/// A process that was running when it was looked up.
pub struct Process(Handle);

impl Process {
    /// The process `pid`, if it runs the program at `path`.
    pub fn running(pid: u32, path: &Path) -> Option<Self> {
        let process = open_process(pid)?;
        let image = image_path(&process)?;
        same_file(&image, path).then_some(Self(process))
    }

    /// Whether it ended within `timeout`.
    pub fn wait(&self, timeout: Duration) -> bool {
        // SAFETY: the handle is open and may be waited on.
        unsafe { WaitForSingleObject(self.0.0, timeout.as_millis() as u32) == WAIT_OBJECT_0 }
    }
}

pub fn same_file(left: &Path, right: &Path) -> bool {
    let real = |path: &Path| {
        std::fs::canonicalize(path)
            .unwrap_or_else(|_| path.to_path_buf())
            .to_string_lossy()
            .to_lowercase()
    };
    real(left) == real(right)
}

/// Other processes that run the program at `path`.
pub fn processes_of(path: &Path) -> Vec<u32> {
    // SAFETY: plain call; the result is checked.
    let snapshot = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) };
    if snapshot == INVALID_HANDLE_VALUE {
        return Vec::new();
    }
    let snapshot = Handle(snapshot);
    // SAFETY: an all-zero entry with its size set is what the call expects.
    let mut entry: PROCESSENTRY32W = unsafe { std::mem::zeroed() };
    entry.dwSize = size_of::<PROCESSENTRY32W>() as u32;
    let mut found = Vec::new();
    // SAFETY: the snapshot is open and `entry` is writable.
    let mut more = unsafe { Process32FirstW(snapshot.0, &mut entry) };
    while more != 0 {
        let pid = entry.th32ProcessID;
        if pid != std::process::id()
            && image_of(pid).is_some_and(|image| same_file(&image, path))
        {
            found.push(pid);
        }
        // SAFETY: as above.
        more = unsafe { Process32NextW(snapshot.0, &mut entry) };
    }
    found
}

/// Let processes started from here receive Ctrl+C.
pub fn accept_ctrl_c() {
    // SAFETY: no handler is registered, only the inherited "ignore" flag reset.
    unsafe { SetConsoleCtrlHandler(None, 0) };
}

/// Send Ctrl+C to the console of `pid` and wait for the process to end. It is
/// never killed.
pub fn interrupt_and_wait(pid: u32, timeout: Duration) -> Result<(), String> {
    let Some(process) = open_process(pid) else {
        return Ok(());
    };
    // SAFETY: plain console calls. This program ignores the event it sends.
    unsafe {
        FreeConsole();
        if AttachConsole(pid) == 0 {
            return Err("mahcode runs without a console (the terminal interface starts it \
                        that way), so it cannot be asked to stop. End mahcode.exe in Task Manager."
                .into());
        }
        SetConsoleCtrlHandler(None, 1);
        let sent = GenerateConsoleCtrlEvent(CTRL_C_EVENT, 0);
        std::thread::sleep(Duration::from_millis(200));
        FreeConsole();
        if sent == 0 {
            return Err("mahcode could not be asked to stop.".into());
        }
        if WaitForSingleObject(process.0, timeout.as_millis() as u32) == WAIT_TIMEOUT {
            return Err(format!(
                "mahcode did not stop within {} seconds. It was not killed.",
                timeout.as_secs()
            ));
        }
    }
    Ok(())
}

fn edge() -> Option<PathBuf> {
    ["ProgramFiles(x86)", "ProgramFiles", "LOCALAPPDATA"]
        .iter()
        .filter_map(std::env::var_os)
        .map(|root| PathBuf::from(root).join("Microsoft\\Edge\\Application\\msedge.exe"))
        .find(|path| path.is_file())
}

/// An Edge window without browser controls, else the default browser.
pub fn open_window(url: &str) -> Result<(), String> {
    if let Some(edge) = edge()
        && Command::new(edge).arg(format!("--app={url}")).spawn().is_ok()
    {
        return Ok(());
    }
    // SAFETY: the strings are NUL-terminated and outlive the call.
    let result = unsafe {
        ShellExecuteW(
            null_mut(),
            wide("open").as_ptr(),
            wide(url).as_ptr(),
            null(),
            null(),
            SW_SHOWNORMAL,
        )
    };
    // Values up to 32 are error codes.
    if result as usize > 32 {
        Ok(())
    } else {
        Err(format!("mahcode is running, but no browser could be opened. Open {url} yourself."))
    }
}
