//! Cross-platform runtime helpers for home directory resolution and executable
//! discovery across Unix and Windows environments.

use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};

const DEFAULT_PATHEXT: &str = ".COM;.EXE;.BAT;.CMD";

/// Resolves the current user's home directory.
///
/// On Unix, reads **only** `HOME` (non-empty) and returns `None` when `HOME` is
/// unset or empty so security boundaries that scrub `HOME` are never bypassed
/// by alternate env vars or passwd lookups.
///
/// On Windows, checks `HOME`, then `USERPROFILE`, then `HOMEDRIVE` + `HOMEPATH`
/// (each non-empty), and finally falls back to `std::env::home_dir()`.
#[must_use]
pub fn home_dir() -> Option<PathBuf> {
    #[cfg(unix)]
    {
        let home = std::env::var_os("HOME");
        home_dir_from(home.as_deref(), None, None, None, false)
    }
    #[cfg(windows)]
    {
        let home = std::env::var_os("HOME");
        let userprofile = std::env::var_os("USERPROFILE");
        let homedrive = std::env::var_os("HOMEDRIVE");
        let homepath = std::env::var_os("HOMEPATH");
        home_dir_from(
            home.as_deref(),
            userprofile.as_deref(),
            homedrive.as_deref(),
            homepath.as_deref(),
            true,
        )
        .or_else(std::env::home_dir)
    }
    #[cfg(not(any(unix, windows)))]
    {
        let home = std::env::var_os("HOME");
        home_dir_from(home.as_deref(), None, None, None, false)
    }
}

/// Pure helper implementing platform-specific precedence for [`home_dir`].
///
/// When `is_windows` is `false`, returns only non-empty `home`. When `true`,
/// checks `home`, then `userprofile`, then `homedrive` + `homepath` (both
/// non-empty).
#[must_use]
pub fn home_dir_from(
    home: Option<&OsStr>,
    userprofile: Option<&OsStr>,
    homedrive: Option<&OsStr>,
    homepath: Option<&OsStr>,
    is_windows: bool,
) -> Option<PathBuf> {
    if let Some(h) = home.filter(|v| !v.is_empty()) {
        return Some(PathBuf::from(h));
    }
    if !is_windows {
        return None;
    }
    if let Some(profile) = userprofile.filter(|v| !v.is_empty()) {
        return Some(PathBuf::from(profile));
    }
    if let (Some(drive), Some(path)) = (
        homedrive.filter(|v| !v.is_empty()),
        homepath.filter(|v| !v.is_empty()),
    ) {
        let mut combined = OsString::from(drive);
        combined.push(path);
        return Some(PathBuf::from(combined));
    }
    None
}

/// Searches the current process `PATH` for an executable matching `name`.
#[must_use]
pub fn find_executable_in_path(name: &str) -> Option<PathBuf> {
    let path_var = std::env::var_os("PATH")?;
    find_executable_in_dirs(name, std::env::split_paths(&path_var))
}

/// Searches `dirs` in order for an executable matching `name`.
#[must_use]
pub fn find_executable_in_dirs(
    name: &str,
    dirs: impl IntoIterator<Item = PathBuf>,
) -> Option<PathBuf> {
    let pathext = std::env::var("PATHEXT").ok();
    let candidates = executable_candidates(name, pathext.as_deref(), cfg!(windows));
    if candidates.is_empty() {
        return None;
    }
    for dir in dirs {
        for candidate in &candidates {
            let path = dir.join(candidate);
            if is_executable_file(&path) {
                return Some(path);
            }
        }
    }
    None
}

/// Builds candidate filenames for executable lookup on Unix or Windows.
///
/// On Unix, returns `[name]`. On Windows, returns `[name]` if `name` already
/// has an extension; otherwise returns `[name]` followed by `name` with each
/// extension from `PATHEXT` (defaulting to `.COM;.EXE;.BAT;.CMD` when unset or
/// empty) in priority order.
#[must_use]
pub fn executable_candidates(name: &str, pathext: Option<&str>, is_windows: bool) -> Vec<String> {
    if name.is_empty() {
        return Vec::new();
    }
    if !is_windows || Path::new(name).extension().is_some() {
        return vec![name.to_string()];
    }

    let raw = pathext.unwrap_or(DEFAULT_PATHEXT);
    let mut exts: Vec<String> = raw
        .split(';')
        .map(str::trim)
        .filter(|ext| !ext.is_empty())
        .map(|ext| {
            if ext.starts_with('.') {
                ext.to_string()
            } else {
                format!(".{ext}")
            }
        })
        .collect();
    if exts.is_empty() {
        exts = DEFAULT_PATHEXT.split(';').map(str::to_string).collect();
    }

    let mut candidates = Vec::with_capacity(1 + exts.len());
    candidates.push(name.to_string());
    for ext in exts {
        candidates.push(format!("{name}{ext}"));
    }
    candidates
}

/// Returns `true` if `path` ends with `.cmd` or `.bat` (ASCII case-insensitive).
#[must_use]
pub fn is_windows_batch_script(path: &Path) -> bool {
    path.extension()
        .and_then(OsStr::to_str)
        .is_some_and(|ext| ext.eq_ignore_ascii_case("cmd") || ext.eq_ignore_ascii_case("bat"))
}

#[cfg(unix)]
fn is_executable_file(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    std::fs::metadata(path)
        .map(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
        .unwrap_or(false)
}

#[cfg(not(unix))]
fn is_executable_file(path: &Path) -> bool {
    std::fs::metadata(path).map(|m| m.is_file()).unwrap_or(false)
}

#[cfg(test)]
#[path = "platform_tests.rs"]
mod platform_tests;
