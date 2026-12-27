//! The daemon never runs git in a personal bot's folder.
//!
//! The bot can write there, and a repository's own settings can name programs
//! git starts: those would run outside every sandbox. Personal bots have no
//! review panel or branch picker, so nothing is lost.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, RwLock};

use crate::personal::access::store::Repo;

use super::paths::places;

static FOLDERS: LazyLock<RwLock<HashSet<PathBuf>>> = LazyLock::new(Default::default);

pub(crate) fn register(folder: &Path) {
    if let Ok(folder) = folder.canonicalize() {
        FOLDERS.write().unwrap_or_else(|e| e.into_inner()).insert(folder);
    }
}

/// Folders shared with a bot for writing, and the repositories they had then.
static SHARED: LazyLock<RwLock<HashMap<PathBuf, Vec<Repo>>>> = LazyLock::new(Default::default);

/// How far below a shared folder repositories are looked for.
const DEPTH: usize = 4;
const ENTRIES: usize = 20_000;

/// Names that the owner's own tools take orders from.
const NAMES: [&str; 6] =
    ["agents.md", "claude.md", "gemini.md", "mcp.json", "opencode.json", "opencode.jsonc"];

/// Whether `path`, below the shared `root`, is hidden, a settings file or an
/// instruction file.
pub(crate) fn kept(root: &Path, path: &Path) -> bool {
    path.strip_prefix(root).unwrap_or(path).components().any(|part| {
        let part = part.as_os_str().to_string_lossy().to_ascii_lowercase();
        part.starts_with('.') || NAMES.contains(&part.as_str())
    })
}

/// Every entry below `root` called `.git`, a few levels deep.
fn dot_gits(root: &Path) -> Vec<PathBuf> {
    let mut found = Vec::new();
    let mut queue = vec![(root.to_path_buf(), 0)];
    let mut seen = 0;
    while let Some((dir, depth)) = queue.pop() {
        for entry in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
            seen += 1;
            if seen > ENTRIES {
                return found;
            }
            let name = entry.file_name();
            if name == ".git" {
                found.push(entry.path());
            } else if depth < DEPTH
                && entry.file_type().is_ok_and(|t| t.is_dir())
                && name != "node_modules"
                && name != "target"
            {
                queue.push((entry.path(), depth + 1));
            }
        }
    }
    found
}

/// What a command may only read in a folder shared for writing.
pub(crate) fn kept_in(root: &Path) -> Vec<PathBuf> {
    let mut found = dot_gits(root);
    for entry in std::fs::read_dir(root).into_iter().flatten().flatten() {
        let path = entry.path();
        let link = entry.file_type().is_ok_and(|t| t.is_symlink());
        if !link && entry.file_name() != ".git" && kept(root, &path) {
            found.push(path);
        }
    }
    found
}

fn identity(repo: &Path) -> Option<Repo> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt as _;
        let meta = std::fs::symlink_metadata(repo.join(".git")).ok()?;
        Some((repo.to_str()?.to_string(), meta.dev(), meta.ino()))
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt as _;
        use std::os::windows::io::AsRawHandle as _;
        use windows_sys::Win32::Storage::FileSystem::{
            BY_HANDLE_FILE_INFORMATION, FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT,
            FILE_READ_ATTRIBUTES, GetFileInformationByHandle,
        };

        let file = std::fs::OpenOptions::new()
            .access_mode(FILE_READ_ATTRIBUTES)
            .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
            .open(repo.join(".git"))
            .ok()?;
        // SAFETY: an all-zero struct is valid as an output buffer for `GetFileInformationByHandle`.
        let mut info: BY_HANDLE_FILE_INFORMATION = unsafe { std::mem::zeroed() };
        // SAFETY: `file` owns the handle for the duration of the call and `info` is valid.
        let ok = unsafe { GetFileInformationByHandle(file.as_raw_handle(), &mut info) };
        if ok == 0 {
            return None;
        }
        let file_index = (u64::from(info.nFileIndexHigh) << 32) | u64::from(info.nFileIndexLow);
        Some((
            repo.to_str()?.to_string(),
            u64::from(info.dwVolumeSerialNumber),
            file_index,
        ))
    }
    #[cfg(not(any(unix, windows)))]
    {
        Some((repo.to_str()?.to_string(), 0, 0))
    }
}

/// The repositories in `root` now.
pub(crate) fn repos_in(root: &Path) -> Vec<Repo> {
    dot_gits(root).iter().filter_map(|git| identity(git.parent()?)).collect()
}

/// The daemon runs git in `root` only in the repositories it had when shared:
/// one that appears later may be the bot's own, with programs named in it.
/// Removing the folder keeps this.
pub(crate) fn share(root: &Path, repos: Vec<Repo>) {
    let mut shared = SHARED.write().unwrap_or_else(|e| e.into_inner());
    shared.entry(root.to_path_buf()).or_default().extend(repos);
}

/// A repository under a shared folder that was not there when it was shared.
fn planted(dir: &Path) -> bool {
    let shared = SHARED.read().unwrap_or_else(|e| e.into_inner());
    if !shared
        .keys()
        .any(|root| mahcode_core::platform::path_is_within(dir, root))
    {
        return false;
    }
    for at in dir.ancestors() {
        let roots = shared
            .iter()
            .filter(|(root, _)| mahcode_core::platform::path_is_within(at, root));
        let mut roots = roots.peekable();
        if roots.peek().is_none() {
            return false;
        }
        if std::fs::symlink_metadata(at.join(".git")).is_ok() {
            let now = identity(at);
            return !roots.flat_map(|(_, repos)| repos).any(|repo| Some(repo) == now.as_ref());
        }
        // A bare repository needs no `.git`.
        if at.join("HEAD").is_file() && at.join("objects").is_dir() {
            return true;
        }
    }
    false
}

/// Whether the daemon must not run git in `dir`.
pub(crate) fn holds(dir: &Path) -> bool {
    places(dir).iter().any(|dir| {
        let own = {
            let folders = FOLDERS.read().unwrap_or_else(|e| e.into_inner());
            folders
                .iter()
                .any(|folder| mahcode_core::platform::path_is_within(dir, folder))
        };
        own || planted(dir)
    })
}

/// Remember the folders of the bots that already exist.
pub(crate) fn load(db: &crate::db::Database) {
    match db.personal_folders() {
        Ok(folders) => folders.iter().for_each(|f| register(Path::new(f))),
        Err(error) => tracing::warn!(%error, "could not list personal bot folders"),
    }
    match db.written_folders() {
        Ok(folders) => folders.into_iter().for_each(|(path, repos)| share(Path::new(&path), repos)),
        Err(error) => tracing::warn!(%error, "could not list shared folders"),
    }
}
