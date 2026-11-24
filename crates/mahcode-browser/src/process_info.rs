//! Inspect the parent browser process that spawned `mahcode browser host`.
//!
//! Chrome launches the native-messaging host directly from the main browser
//! process, so `ppid` is the browser PID and its command line carries
//! `--user-data-dir=...` whenever the browser uses an explicit profile
//! directory (for example a Playwright-launched Chromium window).

use std::path::Path;

/// Process-level identity of the Chromium browser that spawned this host.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ParentBrowserInfo {
    /// Parent process ID (the browser's main process), when `> 1`.
    pub browser_pid: Option<u32>,
    /// Canonicalized `--user-data-dir` from the parent browser's argv, if set.
    pub user_data_dir: Option<String>,
}

/// Detect the parent browser PID and optional `--user-data-dir`.
pub fn detect_parent_browser() -> ParentBrowserInfo {
    let ppid = std::os::unix::process::parent_id();
    if ppid <= 1 {
        return ParentBrowserInfo::default();
    }
    let user_data_dir = process_argv(ppid)
        .and_then(|argv| extract_user_data_dir(&argv))
        .map(|raw| normalize_dir_path(&raw));
    ParentBrowserInfo {
        browser_pid: Some(ppid),
        user_data_dir,
    }
}

/// Normalize a profile directory path so symlinks (e.g. `/tmp` → `/private/tmp`
/// on macOS) and trailing slashes match consistently.
pub fn normalize_dir_path(raw: &str) -> String {
    let trimmed = raw.trim();
    if let Ok(canonical) = std::fs::canonicalize(Path::new(trimmed)) {
        return canonical.to_string_lossy().into_owned();
    }
    let stripped = trimmed.trim_end_matches('/');
    if stripped.is_empty() && trimmed.starts_with('/') {
        "/".to_owned()
    } else {
        stripped.to_owned()
    }
}

/// Extract the `--user-data-dir` value from a Chromium command line.
/// Handles both `--user-data-dir=<path>` and `--user-data-dir <path>`.
/// When specified more than once, the last non-empty value wins.
pub fn extract_user_data_dir(argv: &[String]) -> Option<String> {
    let mut found: Option<String> = None;
    let mut i = 1; // skip argv[0]
    while i < argv.len() {
        let arg = &argv[i];
        if let Some(value) = arg.strip_prefix("--user-data-dir=") {
            let trimmed = value.trim();
            if !trimmed.is_empty() {
                found = Some(trimmed.to_owned());
            }
        } else if arg == "--user-data-dir" {
            if let Some(next) = argv.get(i + 1) {
                let trimmed = next.trim();
                if !trimmed.is_empty() {
                    found = Some(trimmed.to_owned());
                }
                i += 1;
            }
        }
        i += 1;
    }
    found
}

/// Parse Linux `/proc/<pid>/cmdline` (NUL-separated argv bytes).
pub fn parse_linux_cmdline(bytes: &[u8]) -> Vec<String> {
    let mut args = Vec::new();
    for slice in bytes.split(|&b| b == 0) {
        if slice.is_empty() {
            continue;
        }
        args.push(String::from_utf8_lossy(slice).into_owned());
    }
    args
}

/// Parse macOS `KERN_PROCARGS2` buffer into `argv[0..argc]`.
///
/// Layout: `argc: i32` (native endian), NUL-terminated `exec_path`, one or
/// more NUL padding bytes, then `argc` NUL-terminated `argv` strings.
pub fn parse_macos_procargs2(bytes: &[u8]) -> Vec<String> {
    if bytes.len() < 4 {
        return Vec::new();
    }
    let argc = i32::from_ne_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]);
    if argc <= 0 {
        return Vec::new();
    }
    let argc = argc as usize;

    // Skip `exec_path` up to its terminating NUL.
    let Some(exec_end) = bytes[4..].iter().position(|&b| b == 0).map(|i| 4 + i) else {
        return Vec::new();
    };
    // Skip any NUL padding between `exec_path` and `argv[0]`.
    let mut pos = exec_end;
    while pos < bytes.len() && bytes[pos] == 0 {
        pos += 1;
    }

    let mut args = Vec::with_capacity(argc.min(64));
    while args.len() < argc && pos < bytes.len() {
        let end = bytes[pos..]
            .iter()
            .position(|&b| b == 0)
            .map_or(bytes.len(), |i| pos + i);
        args.push(String::from_utf8_lossy(&bytes[pos..end]).into_owned());
        pos = end.saturating_add(1);
    }
    args
}

#[cfg(target_os = "macos")]
fn process_argv(pid: u32) -> Option<Vec<String>> {
    let mut mib = [libc::CTL_KERN, libc::KERN_PROCARGS2, pid as libc::c_int];
    let mut size: libc::size_t = 0;
    // First query determines the buffer length.
    // SAFETY: valid sysctl MIB with null oldp queries required size.
    let rc = unsafe {
        libc::sysctl(
            mib.as_mut_ptr(),
            mib.len() as libc::c_uint,
            std::ptr::null_mut(),
            &mut size,
            std::ptr::null_mut(),
            0,
        )
    };
    if rc != 0 || size < 4 {
        return None;
    }
    let mut buf = vec![0u8; size];
    // SAFETY: `buf` has at least `size` writable bytes.
    let rc = unsafe {
        libc::sysctl(
            mib.as_mut_ptr(),
            mib.len() as libc::c_uint,
            buf.as_mut_ptr().cast(),
            &mut size,
            std::ptr::null_mut(),
            0,
        )
    };
    if rc != 0 {
        return None;
    }
    buf.truncate(size);
    let argv = parse_macos_procargs2(&buf);
    (!argv.is_empty()).then_some(argv)
}

#[cfg(target_os = "linux")]
fn process_argv(pid: u32) -> Option<Vec<String>> {
    let bytes = std::fs::read(format!("/proc/{pid}/cmdline")).ok()?;
    let argv = parse_linux_cmdline(&bytes);
    (!argv.is_empty()).then_some(argv)
}

#[cfg(not(any(target_os = "macos", target_os = "linux")))]
fn process_argv(_pid: u32) -> Option<Vec<String>> {
    None
}
