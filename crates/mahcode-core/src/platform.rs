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

/// Searches `dirs` in order for an executable matching `name`.
///
/// On Unix, returns the first matching executable (exact order).
/// On Windows, prefers a native executable (`.exe`, `.com`, etc.) over an npm
/// `.cmd` / `.bat` shim even if the shim appears earlier in `dirs`, falling
/// back to the first `.cmd` / `.bat` shim only when no native executable exists.
#[must_use]
pub fn find_executable_preferring_native(
    name: &str,
    dirs: impl IntoIterator<Item = PathBuf>,
) -> Option<PathBuf> {
    let pathext = std::env::var("PATHEXT").ok();
    find_executable_preferring_native_with(
        name,
        dirs,
        pathext.as_deref(),
        cfg!(windows),
        is_executable_file,
    )
}

pub(crate) fn find_executable_preferring_native_with(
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
    let mut shim_fallback: Option<PathBuf> = None;
    for dir in dirs {
        for candidate in &candidates {
            let path = dir.join(candidate);
            if !is_valid(&path) {
                continue;
            }
            if is_windows && is_windows_batch_script(&path) {
                if shim_fallback.is_none() {
                    shim_fallback = Some(path);
                }
                continue;
            }
            return Some(path);
        }
    }
    shim_fallback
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

/// Resolves mahcode's per-user configuration directory.
///
/// On Unix, returns `home_dir()?.join(".config").join("mahcode")`.
/// On Windows, returns non-empty `%APPDATA%\mahcode`, falling back to
/// `home_dir()?.join(".config").join("mahcode")`.
#[must_use]
pub fn config_dir() -> Option<PathBuf> {
    let appdata = cfg!(windows).then(|| std::env::var_os("APPDATA")).flatten();
    let home = home_dir();
    config_dir_from(appdata.as_deref(), home.as_deref(), cfg!(windows))
}

/// Like [`config_dir`], but falls back to [`home_dir_or_account`] for
/// non-security-sensitive lookups when `HOME` is unset.
#[must_use]
pub fn config_dir_or_account() -> Option<PathBuf> {
    let appdata = cfg!(windows).then(|| std::env::var_os("APPDATA")).flatten();
    let home = home_dir_or_account();
    config_dir_from(appdata.as_deref(), home.as_deref(), cfg!(windows))
}

/// Pure helper implementing [`config_dir`] and [`config_dir_or_account`].
#[must_use]
pub fn config_dir_from(
    appdata: Option<&OsStr>,
    home: Option<&Path>,
    is_windows: bool,
) -> Option<PathBuf> {
    if is_windows
        && let Some(dir) = appdata.filter(|v| !v.is_empty())
    {
        return Some(PathBuf::from(dir).join("mahcode"));
    }
    home.map(|h| h.join(".config").join("mahcode"))
}

/// Resolves the root configuration directory (parent of `mahcode/`).
///
/// On Unix, returns non-empty `XDG_CONFIG_HOME`, else `home_dir()?.join(".config")`.
/// On Windows, returns non-empty `XDG_CONFIG_HOME`, else non-empty `%APPDATA%`,
/// else `home_dir()?.join(".config")`.
#[must_use]
pub fn xdg_config_root() -> Option<PathBuf> {
    let xdg = std::env::var_os("XDG_CONFIG_HOME");
    let appdata = cfg!(windows).then(|| std::env::var_os("APPDATA")).flatten();
    let home = home_dir();
    xdg_config_root_from(
        xdg.as_deref(),
        appdata.as_deref(),
        home.as_deref(),
        cfg!(windows),
    )
}

/// Pure helper implementing [`xdg_config_root`].
#[must_use]
pub fn xdg_config_root_from(
    xdg_config_home: Option<&OsStr>,
    appdata: Option<&OsStr>,
    home: Option<&Path>,
    is_windows: bool,
) -> Option<PathBuf> {
    if let Some(xdg) = xdg_config_home.filter(|v| !v.is_empty()) {
        return Some(PathBuf::from(xdg));
    }
    if is_windows
        && let Some(dir) = appdata.filter(|v| !v.is_empty())
    {
        return Some(PathBuf::from(dir));
    }
    home.map(|h| h.join(".config"))
}

/// Resolves mahcode's persistent data directory.
///
/// On all OSes, non-empty `MAHCODE_DATA_DIR` takes precedence.
/// On Unix, falls back to `home_dir()?.join(".local").join("share").join("mahcode")`.
/// On Windows, falls back to non-empty `%LOCALAPPDATA%\mahcode`, else
/// `home_dir()?.join(".local").join("share").join("mahcode")`.
#[must_use]
pub fn data_dir() -> Option<PathBuf> {
    let data = std::env::var_os("MAHCODE_DATA_DIR");
    let local_appdata = cfg!(windows)
        .then(|| std::env::var_os("LOCALAPPDATA"))
        .flatten();
    let home = home_dir();
    data_dir_from(
        data.as_deref(),
        local_appdata.as_deref(),
        home.as_deref(),
        cfg!(windows),
    )
}

/// Pure helper implementing [`data_dir`].
#[must_use]
pub fn data_dir_from(
    mahcode_data_dir: Option<&OsStr>,
    local_appdata: Option<&OsStr>,
    home: Option<&Path>,
    is_windows: bool,
) -> Option<PathBuf> {
    if let Some(dir) = mahcode_data_dir.filter(|v| !v.is_empty()) {
        return Some(PathBuf::from(dir));
    }
    if is_windows
        && let Some(dir) = local_appdata.filter(|v| !v.is_empty())
    {
        return Some(PathBuf::from(dir).join("mahcode"));
    }
    home.map(|h| h.join(".local").join("share").join("mahcode"))
}

/// Resolves mahcode's cache directory.
///
/// On Unix, returns non-empty `XDG_CACHE_HOME/mahcode`, else
/// `home_dir()?.join(".cache").join("mahcode")`.
/// On Windows, returns non-empty `XDG_CACHE_HOME/mahcode`, else non-empty
/// `%LOCALAPPDATA%\mahcode\cache`, else `home_dir()?.join(".cache").join("mahcode")`.
#[must_use]
pub fn cache_dir() -> Option<PathBuf> {
    let xdg = std::env::var_os("XDG_CACHE_HOME");
    let local_appdata = cfg!(windows)
        .then(|| std::env::var_os("LOCALAPPDATA"))
        .flatten();
    let home = home_dir();
    cache_dir_from(
        xdg.as_deref(),
        local_appdata.as_deref(),
        home.as_deref(),
        cfg!(windows),
    )
}

/// Pure helper implementing [`cache_dir`].
#[must_use]
pub fn cache_dir_from(
    xdg_cache_home: Option<&OsStr>,
    local_appdata: Option<&OsStr>,
    home: Option<&Path>,
    is_windows: bool,
) -> Option<PathBuf> {
    if let Some(xdg) = xdg_cache_home.filter(|v| !v.is_empty()) {
        return Some(PathBuf::from(xdg).join("mahcode"));
    }
    if is_windows
        && let Some(dir) = local_appdata.filter(|v| !v.is_empty())
    {
        return Some(PathBuf::from(dir).join("mahcode").join("cache"));
    }
    home.map(|h| h.join(".cache").join("mahcode"))
}

/// Strips Windows extended-length (`\\?\`) verbatim prefixes so paths stay
/// readable in the UI and match normal paths stored in the database.
/// Only strips `UNC\<non-empty>` and `<drive>:\` / `<drive>:/` prefixes.
#[must_use]
pub fn strip_verbatim_str(s: &str) -> String {
    let Some(rest) = s.strip_prefix(r"\\?\") else {
        return s.to_string();
    };
    if rest.len() > 4 && rest.as_bytes()[..4].eq_ignore_ascii_case(br"UNC\") {
        return format!(r"\\{}", &rest[4..]);
    }
    let bytes = rest.as_bytes();
    if bytes.len() >= 3
        && bytes[0].is_ascii_alphabetic()
        && bytes[1] == b':'
        && (bytes[2] == b'\\' || bytes[2] == b'/')
    {
        return rest.to_string();
    }
    s.to_string()
}

/// Strips Windows extended-length (`\\?\`) verbatim prefixes from a [`PathBuf`].
///
/// On non-Windows platforms this is a no-op because `\` is a legal filename
/// character.
#[must_use]
pub fn strip_verbatim_prefix(path: PathBuf) -> PathBuf {
    #[cfg(windows)]
    {
        let Some(text) = path.to_str() else {
            return path;
        };
        let stripped = strip_verbatim_str(text);
        if stripped.len() != text.len() {
            PathBuf::from(stripped)
        } else {
            path
        }
    }
    #[cfg(not(windows))]
    {
        path
    }
}

/// Expands a leading `~`, `~/...` (or `~\...` on Windows) against [`home_dir`].
/// Never expands `~user` forms without a separator.
#[must_use]
pub fn expand_tilde(input: &str) -> PathBuf {
    let home = home_dir();
    expand_tilde_with(input, home.as_deref(), cfg!(windows))
}

/// Pure helper implementing [`expand_tilde`].
#[must_use]
pub fn expand_tilde_with(input: &str, home: Option<&Path>, allow_backslash: bool) -> PathBuf {
    let Some(home) = home.filter(|h| !h.as_os_str().is_empty()) else {
        return PathBuf::from(input);
    };
    if input == "~" {
        return home.to_path_buf();
    }
    if let Some(suffix) = input.strip_prefix("~/") {
        return home.join(suffix);
    }
    if allow_backslash && let Some(suffix) = input.strip_prefix(r"~\") {
        return home.join(suffix);
    }
    PathBuf::from(input)
}

/// Returns `true` if `child` is equal to or contained within `parent`.
///
/// On Unix, delegates directly to `Path::starts_with`.
/// On Windows, strips `\\?\` / `\\?\UNC\` verbatim prefixes, normalizes `/`
/// and `\` separators, ignores trailing slashes, rejects un-normalized `..`
/// components, and compares components case-insensitively (Unicode case-folding).
#[must_use]
pub fn path_is_within(child: &Path, parent: &Path) -> bool {
    #[cfg(unix)]
    {
        child.starts_with(parent)
    }
    #[cfg(windows)]
    {
        match (child.to_str(), parent.to_str()) {
            (Some(c), Some(p)) => path_is_within_str(c, p, true),
            _ => child.starts_with(parent),
        }
    }
    #[cfg(not(any(unix, windows)))]
    {
        child.starts_with(parent)
    }
}

/// Pure helper implementing [`path_is_within`] for string paths on Unix or
/// Windows, enabling cross-platform unit tests on any host OS.
#[must_use]
pub fn path_is_within_str(child: &str, parent: &str, is_windows: bool) -> bool {
    if !is_windows {
        return Path::new(child).starts_with(Path::new(parent));
    }

    let Some(child_parts) = normalize_windows_components(child) else {
        return false;
    };
    let Some(parent_parts) = normalize_windows_components(parent) else {
        return false;
    };
    if parent_parts.is_empty() || child_parts.len() < parent_parts.len() {
        return false;
    }
    child_parts
        .iter()
        .zip(parent_parts.iter())
        .all(|(c, p)| c.to_lowercase() == p.to_lowercase())
}

fn normalize_windows_components(raw: &str) -> Option<Vec<String>> {
    if raw.is_empty() {
        return None;
    }
    let stripped = strip_verbatim_str(raw);
    let unified = stripped.replace('\\', "/");
    let mut parts = Vec::new();
    let (is_unc, rest) = if let Some(unc) = unified.strip_prefix("//") {
        parts.push(r"\\".to_string());
        (true, unc)
    } else if unified.starts_with('/') {
        parts.push("/".to_string());
        (false, unified.trim_start_matches('/'))
    } else {
        let bytes = unified.as_bytes();
        // Drive-letter paths must be rooted (`C:/...`); reject bare `C:` and
        // drive-relative `C:relative` so they never collide with `C:\`.
        if bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' {
            if bytes.len() < 3 || bytes[2] != b'/' {
                return None;
            }
            parts.push(unified[..2].to_string());
            (false, unified[3..].trim_start_matches('/'))
        } else {
            (false, unified.as_str())
        }
    };

    for seg in rest.split('/') {
        if seg.is_empty() || seg == "." {
            continue;
        }
        if seg == ".." {
            return None;
        }
        parts.push(seg.to_string());
    }
    // UNC paths must include both server and share components.
    if is_unc && parts.len() < 3 {
        return None;
    }
    Some(parts)
}

/// Returns `true` if `path` contains an NTFS alternate data stream specifier
/// (a `:` in any component after a valid Windows drive prefix).
///
/// Always returns `false` on non-Windows platforms where `:` is a legal
/// filename character.
#[must_use]
pub fn has_windows_alternate_data_stream(path: &Path) -> bool {
    #[cfg(windows)]
    {
        path.to_str()
            .is_none_or(|s| has_windows_alternate_data_stream_str(s, true))
    }
    #[cfg(not(windows))]
    {
        let _ = path;
        false
    }
}

/// Pure helper implementing [`has_windows_alternate_data_stream`] for string
/// paths on Unix or Windows, enabling cross-platform unit tests on any host OS.
#[must_use]
pub fn has_windows_alternate_data_stream_str(path: &str, is_windows: bool) -> bool {
    if !is_windows {
        return false;
    }
    let stripped = strip_verbatim_str(path);
    let unified = stripped.replace('\\', "/");
    let rest = if let Some(unc) = unified.strip_prefix("//") {
        unc
    } else {
        let bytes = unified.as_bytes();
        if bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' {
            &unified[2..]
        } else {
            unified.as_str()
        }
    };
    rest.contains(':')
}

/// Returns `true` if `file_name` names a `.env` file (exact match on Unix,
/// ASCII case-insensitive with any NTFS `:stream` suffix and trailing `.`/` `
/// trimmed on Windows).
#[must_use]
pub fn is_env_file_name(file_name: &OsStr) -> bool {
    is_env_file_name_for(file_name, cfg!(windows))
}

/// Pure helper implementing [`is_env_file_name`].
#[must_use]
pub fn is_env_file_name_for(file_name: &OsStr, is_windows: bool) -> bool {
    if is_windows {
        file_name.to_str().is_some_and(|name| {
            let base = name.split(':').next().unwrap_or(name);
            base.trim_end_matches(['.', ' ']).eq_ignore_ascii_case(".env")
        })
    } else {
        file_name == ".env"
    }
}

/// Returns OS-specific system directories that a locked bot folder must never
/// be placed inside.
///
/// On Unix, returns `["/usr", "/etc", "/proc", "/sys", "/dev", "/boot", "/var/lib"]`.
/// On Windows, returns non-empty `SystemRoot` (default `C:\Windows`),
/// `ProgramFiles` (default `C:\Program Files`), `ProgramFiles(x86)` (default
/// `C:\Program Files (x86)`), and `ProgramData` (default `C:\ProgramData`).
#[must_use]
pub fn system_protected_dirs() -> Vec<PathBuf> {
    #[cfg(windows)]
    {
        let system_root = std::env::var_os("SystemRoot");
        let program_files = std::env::var_os("ProgramFiles");
        let program_files_x86 = std::env::var_os("ProgramFiles(x86)");
        let program_data = std::env::var_os("ProgramData");
        system_protected_dirs_from(
            system_root.as_deref(),
            program_files.as_deref(),
            program_files_x86.as_deref(),
            program_data.as_deref(),
            true,
        )
    }
    #[cfg(not(windows))]
    {
        system_protected_dirs_from(None, None, None, None, false)
    }
}

/// Pure helper implementing [`system_protected_dirs`] for Unix or Windows,
/// enabling cross-platform unit tests on any host OS.
#[must_use]
pub fn system_protected_dirs_from(
    system_root: Option<&OsStr>,
    program_files: Option<&OsStr>,
    program_files_x86: Option<&OsStr>,
    program_data: Option<&OsStr>,
    is_windows: bool,
) -> Vec<PathBuf> {
    if !is_windows {
        return ["/usr", "/etc", "/proc", "/sys", "/dev", "/boot", "/var/lib"]
            .into_iter()
            .map(PathBuf::from)
            .collect();
    }
    let pick = |val: Option<&OsStr>, default: &str| {
        val.filter(|v| !v.is_empty())
            .map_or_else(|| PathBuf::from(default), PathBuf::from)
    };
    vec![
        pick(system_root, r"C:\Windows"),
        pick(program_files, r"C:\Program Files"),
        pick(program_files_x86, r"C:\Program Files (x86)"),
        pick(program_data, r"C:\ProgramData"),
    ]
}

#[cfg(test)]
#[path = "platform_tests.rs"]
mod platform_tests;
