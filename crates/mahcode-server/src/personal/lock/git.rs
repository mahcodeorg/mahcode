//! The daemon never runs git in a personal bot's folder.
//!
//! The bot can write there, and a repository's own settings can name programs
//! git starts: those would run outside every sandbox. Personal bots have no
//! review panel or branch picker, so nothing is lost.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, RwLock};

static FOLDERS: LazyLock<RwLock<HashSet<PathBuf>>> = LazyLock::new(Default::default);

pub(crate) fn register(folder: &Path) {
    if let Ok(folder) = folder.canonicalize() {
        FOLDERS.write().unwrap_or_else(|e| e.into_inner()).insert(folder);
    }
}

/// Whether `dir` is in a personal bot's folder.
pub(crate) fn holds(dir: &Path) -> bool {
    let folders = FOLDERS.read().unwrap_or_else(|e| e.into_inner());
    if folders.is_empty() {
        return false;
    }
    let dir = dir.canonicalize().unwrap_or_else(|_| dir.to_path_buf());
    folders.iter().any(|folder| dir.starts_with(folder))
}

/// Remember the folders of the bots that already exist.
pub(crate) fn load(db: &crate::db::Database) {
    match db.personal_folders() {
        Ok(folders) => folders.iter().for_each(|f| register(Path::new(f))),
        Err(error) => tracing::warn!(%error, "could not list personal bot folders"),
    }
}
