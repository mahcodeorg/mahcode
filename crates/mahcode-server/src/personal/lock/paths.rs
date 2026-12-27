//! Which paths are inside a locked bot's folder.

use std::collections::VecDeque;
use std::ffi::OsString;
use std::path::{Component, Path, PathBuf};

const MAX_LINKS: usize = 40;

/// Where `input` really leads, as the kernel would walk it: every symlink is
/// followed, also one reached after a missing component or a `..`.
/// `Ok` only when that place is inside `folder`; `Err` holds where it led.
pub(crate) fn confine(folder: &Path, input: &str) -> Result<PathBuf, PathBuf> {
    let folder = folder.canonicalize().map_err(|_| PathBuf::from(input))?;
    let asked = asked(&folder, input);
    let resolved = resolve(&asked).ok_or_else(|| asked.clone())?;
    if mahcode_core::platform::path_is_within(&resolved, &folder) {
        Ok(resolved)
    } else {
        Err(resolved)
    }
}

/// `input` as written, from `folder`.
fn asked(folder: &Path, input: &str) -> PathBuf {
    match input.strip_prefix('~') {
        Some(rest) if rest.is_empty() || rest.starts_with('/') => {
            let home = mahcode_core::platform::home_dir().unwrap_or_default();
            home.join(rest.trim_start_matches('/'))
        }
        _ => folder.join(input),
    }
}

/// The root prefix of `path` (`/` on Unix; `C:\` or `\\server\share\` on Windows).
pub(crate) fn root_of(path: &Path) -> PathBuf {
    let mut root = PathBuf::new();
    for component in path.components() {
        match component {
            Component::Prefix(prefix) => root.push(prefix.as_os_str()),
            Component::RootDir => {
                root.push(component.as_os_str());
                break;
            }
            _ => break,
        }
    }
    if root.as_os_str().is_empty() {
        PathBuf::from("/")
    } else {
        root
    }
}

/// Starting directory for walking a symlink `target` from `current_parent`.
/// On Windows, rejects drive-relative targets (`C:foo`) with `None` and
/// preserves the current root for root-relative targets (`\Users\x`).
pub(crate) fn link_target_base(
    current_parent: &Path,
    target: &Path,
    is_windows: bool,
) -> Option<PathBuf> {
    if is_windows {
        let mut has_prefix = false;
        let mut has_root = false;
        for component in target.components() {
            match component {
                Component::Prefix(_) => has_prefix = true,
                Component::RootDir => {
                    has_root = true;
                    break;
                }
                _ => break,
            }
        }
        if has_prefix && !has_root {
            return None;
        }
        if has_prefix && has_root {
            return Some(root_of(target));
        }
        if has_root {
            return Some(root_of(current_parent));
        }
        if let Some(s) = target.to_str() {
            let bytes = s.as_bytes();
            if bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' {
                return if bytes.len() >= 3 && (bytes[2] == b'\\' || bytes[2] == b'/') {
                    Some(PathBuf::from(&s[..3]))
                } else {
                    None
                };
            }
            if s.starts_with('\\') {
                return Some(root_of(current_parent));
            }
        }
        return Some(current_parent.to_path_buf());
    }
    if target.is_absolute() {
        Some(root_of(target))
    } else {
        Some(current_parent.to_path_buf())
    }
}

/// `path` (absolute) without symlinks, `.` or `..`; missing parts are kept.
/// `None` for a path that cannot be judged.
fn resolve(path: &Path) -> Option<PathBuf> {
    let mut queue: VecDeque<OsString> = parts(path);
    let mut done = root_of(path);
    let mut links = 0;
    while let Some(part) = queue.pop_front() {
        if part == ".." {
            done.pop();
            continue;
        }
        done.push(&part);
        match std::fs::symlink_metadata(&done) {
            Ok(meta) if meta.file_type().is_symlink() => {
                links += 1;
                if links > MAX_LINKS {
                    return None;
                }
                let target = std::fs::read_link(&done).ok()?;
                done.pop();
                done = link_target_base(&done, &target, cfg!(windows))?;
                for part in parts(&target).into_iter().rev() {
                    queue.push_front(part);
                }
            }
            Ok(_) => {}
            Err(error)
                if matches!(
                    error.kind(),
                    std::io::ErrorKind::NotFound | std::io::ErrorKind::NotADirectory
                ) => {}
            Err(_) => return None,
        }
    }
    Some(done)
}

fn parts(path: &Path) -> VecDeque<OsString> {
    path.components()
        .filter_map(|c| match c {
            Component::Normal(part) => Some(part.to_os_string()),
            Component::ParentDir => Some("..".into()),
            _ => None,
        })
        .collect()
}

/// The system path `path` as written and where it really leads. Folders are
/// judged by their real path, and on macOS `/etc` is `/private/etc`.
pub(crate) fn spellings(path: &Path) -> [PathBuf; 2] {
    let real = path.canonicalize().ok();
    let real = real.or_else(|| path.is_absolute().then(|| resolve(path)).flatten());
    [path.to_path_buf(), real.unwrap_or_else(|| path.to_path_buf())]
}

/// Where `path` leads. While it does not fully exist, also as written, so that
/// following its symlinks never drops a match.
pub(crate) fn places(path: &Path) -> Vec<PathBuf> {
    match path.canonicalize() {
        Ok(real) => vec![real],
        Err(_) => {
            #[cfg(windows)]
            {
                let mut out: Vec<PathBuf> = spellings(path).into();
                let mut push_unique = |candidate: PathBuf| {
                    if !out.contains(&candidate) {
                        out.push(candidate);
                    }
                };
                if let Some(real) = canonicalize_existing_ancestor(path) {
                    push_unique(real);
                }
                if let Some(resolved) = path.is_absolute().then(|| resolve(path)).flatten()
                    && let Some(real) = canonicalize_existing_ancestor(&resolved)
                {
                    push_unique(real);
                }
                out
            }
            #[cfg(not(windows))]
            {
                spellings(path).into()
            }
        }
    }
}

/// Canonicalize the longest existing ancestor of `path` and rejoin its missing
/// suffix so Windows 8.3 short paths (e.g. `RUNNER~1`) expand consistently even
/// when the leaf does not exist yet.
#[cfg(windows)]
fn canonicalize_existing_ancestor(path: &Path) -> Option<PathBuf> {
    let mut missing = Vec::new();
    let mut cur = path;
    while !cur.exists() {
        missing.push(cur.file_name()?.to_os_string());
        cur = cur.parent()?;
    }
    let mut real = cur.canonicalize().ok()?;
    for part in missing.into_iter().rev() {
        real.push(part);
    }
    Some(real)
}

/// Places a lock folder must not contain, and places it must not be in.
#[derive(Debug, Default)]
pub(crate) struct Protected {
    pub home: Option<PathBuf>,
    pub data_dirs: Vec<PathBuf>,
    pub bots_root: Option<PathBuf>,
}

impl Protected {
    pub(crate) fn current(extra_data_dir: Option<PathBuf>) -> Self {
        let mut data_dirs = vec![crate::daemon::default_data_dir()];
        data_dirs.extend(extra_data_dir);
        Self {
            home: mahcode_core::platform::home_dir(),
            data_dirs,
            bots_root: crate::personal::home::default_root(),
        }
    }

    /// Why `folder` cannot hold a lock: locking to it would not keep the bot
    /// away from the owner's things.
    pub(crate) fn refusal(&self, folder: &Path) -> Option<&'static str> {
        let Ok(folder) = folder.canonicalize() else {
            return Some("its folder does not exist");
        };
        if folder.parent().is_none() {
            return Some("its folder is the whole disk");
        }
        if mahcode_core::platform::system_protected_dirs()
            .iter()
            .flat_map(|system| spellings(system))
            .any(|system| mahcode_core::platform::path_is_within(&folder, &system))
        {
            return Some("its folder is a system folder");
        }
        for home in self.home.iter().flat_map(|home| places(home)) {
            if mahcode_core::platform::path_is_within(&home, &folder) {
                return Some("its folder contains your whole home directory");
            }
            // `~/.ssh`, `~/.config/…`: a hidden folder right under home.
            if is_hidden_under_home(&folder, &home) {
                return Some("its folder is one of your hidden settings folders");
            }
        }
        if self.data_dirs.iter().flat_map(|d| places(d)).any(|data| {
            mahcode_core::platform::path_is_within(&data, &folder)
                || mahcode_core::platform::path_is_within(&folder, &data)
        }) {
            return Some("its folder overlaps mahcode's own data");
        }
        if self
            .bots_root
            .iter()
            .flat_map(|r| places(r))
            .any(|root| mahcode_core::platform::path_is_within(&root, &folder))
        {
            return Some("its folder contains the other bots' folders");
        }
        None
    }
}

fn is_hidden_under_home(folder: &Path, home: &Path) -> bool {
    #[cfg(windows)]
    {
        if !mahcode_core::platform::path_is_within(folder, home) {
            return false;
        }
        let home_len = home
            .components()
            .filter(|c| matches!(c, Component::Normal(_)))
            .count();
        folder
            .components()
            .filter(|c| matches!(c, Component::Normal(_)))
            .nth(home_len)
            .is_some_and(|c| c.as_os_str().to_string_lossy().starts_with('.'))
    }
    #[cfg(not(windows))]
    {
        folder.strip_prefix(home).ok().is_some_and(|rest| {
            rest.iter()
                .next()
                .is_some_and(|c| c.to_string_lossy().starts_with('.'))
        })
    }
}
