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

/// Resolves the home directory via [`home_dir`], falling back to
/// `std::env::home_dir()` (e.g., the Unix passwd database) when `HOME` is unset
/// or empty.
///
/// Use only for non-security-sensitive discovery/config lookups in services
/// that may start without `HOME`. Security boundaries (such as `personal/`)
/// must use [`home_dir`].
#[must_use]
pub fn home_dir_or_account() -> Option<PathBuf> {
    home_dir().or_else(std::env::home_dir)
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
///
/// Empty `PATH` segments are skipped so `PATH=""` (or leading/trailing/repeated
/// separators) never searches the current working directory.
#[must_use]
pub fn find_executable_in_path(name: &str) -> Option<PathBuf> {
    let path_var = std::env::var_os("PATH")?;
    find_executable_in_path_var(name, &path_var)
}

pub(crate) fn find_executable_in_path_var(name: &str, path_var: &OsStr) -> Option<PathBuf> {
    let dirs = std::env::split_paths(path_var).filter(|d| !d.as_os_str().is_empty());
    find_executable_in_dirs(name, dirs)
}

/// Searches `dirs` in order for an executable matching `name`.
#[must_use]
pub fn find_executable_in_dirs(
    name: &str,
    dirs: impl IntoIterator<Item = PathBuf>,
) -> Option<PathBuf> {
    let pathext = std::env::var("PATHEXT").ok();
    find_executable_in_dirs_with(name, dirs, pathext.as_deref(), cfg!(windows), is_executable_file)
}

pub(crate) fn find_executable_in_dirs_with(
    name: &str,
    dirs: impl IntoIterator<Item = PathBuf>,
    pathext: Option<&str>,
    is_windows: bool,
    is_valid: impl Fn(&Path) -> bool,
) -> Option<PathBuf> {
    let candidates = executable_candidates(name, pathext, is_windows);
    if candidates.is_empty() {
        return None;
    }
    for dir in dirs {
        for candidate in &candidates {
            let path = dir.join(candidate);
            if is_valid(&path) {
                return Some(path);
            }
        }
    }
    None
}

/// Standard OS-specific directories where user-installed CLIs commonly live.
///
/// On Unix, returns `/usr/local/bin` and `/opt/homebrew/bin`.
/// On Windows, returns `%APPDATA%\npm` and `%LOCALAPPDATA%\Programs` when set
/// and non-empty.
#[must_use]
pub fn standard_bin_dirs() -> Vec<PathBuf> {
    #[cfg(unix)]
    {
        vec![
            PathBuf::from("/usr/local/bin"),
            PathBuf::from("/opt/homebrew/bin"),
        ]
    }
    #[cfg(windows)]
    {
        let mut dirs = Vec::new();
        if let Some(appdata) = std::env::var_os("APPDATA").filter(|v| !v.is_empty()) {
            dirs.push(PathBuf::from(appdata).join("npm"));
        }
        if let Some(local) = std::env::var_os("LOCALAPPDATA").filter(|v| !v.is_empty()) {
            dirs.push(PathBuf::from(local).join("Programs"));
        }
        dirs
    }
    #[cfg(not(any(unix, windows)))]
    {
        Vec::new()
    }
}

/// Builds candidate filenames for executable lookup on Unix or Windows.
///
/// On Unix, returns `[name]`.
///
/// On Windows, parses `PATHEXT` (defaulting to `.COM;.EXE;.BAT;.CMD` when unset
/// or empty). If `name` already ends with one of those extensions (ASCII
/// case-insensitive — not `Path::extension()`, so dotted names like `tool-1.2`
/// are still expanded), returns `[name]`. Otherwise returns only
/// `[format!("{name}{ext}") for ext in pathext]` in priority order, omitting
/// the bare extensionless name so unrunnable Unix shell scripts (such as npm's
/// `claude` shim next to `claude.cmd`) are never selected.
#[must_use]
pub fn executable_candidates(name: &str, pathext: Option<&str>, is_windows: bool) -> Vec<String> {
    if name.is_empty() {
        return Vec::new();
    }
    if !is_windows {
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

    let lower = name.to_ascii_lowercase();
    if exts
        .iter()
        .any(|ext| lower.ends_with(&ext.to_ascii_lowercase()))
    {
        return vec![name.to_string()];
    }

    exts.into_iter().map(|ext| format!("{name}{ext}")).collect()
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
