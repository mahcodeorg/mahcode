//! Which folders can be shared with a bot, and which of the shared ones apply
//! right now.
//!
//! What the owner shared is the real path. A path that is no longer a real
//! directory (a symlink was put there) gives nothing until it is shared again.
//! Access adds up: what is writable is writable below, so overlapping entries
//! are merged and the three layers of the lock agree.

use std::path::{Path, PathBuf};

use chrono::Utc;
use rusqlite::{Connection, params};
use uuid::Uuid;

use crate::AppState;
use crate::error::ServerError;
use crate::personal::lock::blocks::BlockLog;
use crate::personal::lock::git;
use crate::personal::lock::paths::spellings;

use super::store::{Folder, folders_in};

/// One folder in force.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Shared {
    pub path: PathBuf,
    pub write: bool,
}

/// Places that hold sockets of other programs, or are not a user's folder.
const NEVER: [&str; 4] = ["/run", "/var", "/var/run", "/tmp"];

fn same_path(a: &Path, b: &Path) -> bool {
    mahcode_core::platform::path_is_within(a, b) && mahcode_core::platform::path_is_within(b, a)
}

/// The real path of the bot's own folder.
pub(crate) fn own_folder(state: &AppState, bot_id: &str) -> Option<PathBuf> {
    let bot = state.db.get_bot(bot_id).ok().flatten()?;
    let project = state.db.get_project_by_id(&bot.project_id).ok().flatten()?;
    Path::new(&project.path).canonicalize().ok()
}

/// Why the real folder `path` must never be shared with `bot_id`.
pub(crate) fn refusal(state: &AppState, bot_id: &str, path: &Path) -> Option<String> {
    if let Some(why) = BlockLog::new(state, bot_id).protected().refusal(path) {
        return Some(why.replacen("its folder", "it", 1));
    }
    let system_dirs = {
        #[cfg_attr(windows, allow(unused_mut))]
        let mut dirs = mahcode_core::platform::system_protected_dirs();
        #[cfg(not(windows))]
        dirs.extend(["/run", "/var/run"].into_iter().map(PathBuf::from));
        dirs
    };
    if NEVER
        .iter()
        .flat_map(|p| spellings(Path::new(p)))
        .any(|p| same_path(path, &p))
        || system_dirs.iter().flat_map(|p| spellings(p)).any(|p| {
            mahcode_core::platform::path_is_within(path, &p)
                || mahcode_core::platform::path_is_within(&p, path)
        })
    {
        return Some("it is a system folder".into());
    }
    let own = own_folder(state, bot_id);
    let others = match state.db.personal_folders() {
        Ok(folders) => folders,
        Err(_) => return Some("the other bots' folders can't be checked".into()),
    };
    let overlaps = others
        .iter()
        .filter_map(|other| Path::new(other).canonicalize().ok())
        .filter(|other| Some(other) != own.as_ref())
        .any(|other| {
            mahcode_core::platform::path_is_within(&other, path)
                || mahcode_core::platform::path_is_within(path, &other)
        });
    overlaps.then(|| "it is, holds or is inside another bot's folder".into())
}

/// Whether the stored folder still is where it was; marks it when it leads
/// elsewhere. A folder that is only missing is not marked.
pub(crate) fn still_there(state: &AppState, folder: &Folder) -> bool {
    if folder.stale {
        return false;
    }
    let stored = Path::new(&folder.path);
    match stored.canonicalize() {
        Ok(real) if real == stored && real.is_dir() => true,
        Ok(_) => {
            if let Err(error) = state.db.mark_folder_stale(&folder.id) {
                tracing::warn!(%error, "could not mark a moved folder");
            }
            false
        }
        Err(_) => false,
    }
}

/// The folders `bot_id` can use now, parents before what is inside them.
pub(crate) fn usable(state: &AppState, bot_id: &str) -> Vec<Shared> {
    let folders = state.db.bot_folders(bot_id).unwrap_or_else(|error| {
        tracing::warn!(%error, "could not list shared folders");
        Vec::new()
    });
    let mut usable: Vec<Shared> = folders
        .iter()
        .filter(|f| still_there(state, f) && refusal(state, bot_id, Path::new(&f.path)).is_none())
        .map(|f| Shared {
            path: f.path.clone().into(),
            write: f.write,
        })
        .collect();
    usable.sort_by_key(|s| s.path.components().count());
    usable
}

/// The entry that already gives `path` at least this access.
pub(crate) fn covering<'a>(shared: &'a [Shared], path: &Path, write: bool) -> Option<&'a Shared> {
    shared
        .iter()
        .find(|s| mahcode_core::platform::path_is_within(path, &s.path) && (s.write || !write))
}

/// Share the real folder `path`, merging what it makes redundant. `exact` sets
/// the access of an entry for the same path; without it access only grows.
pub(crate) fn insert(
    conn: &Connection,
    bot_id: &str,
    path: &Path,
    write: bool,
    exact: bool,
) -> Result<(), ServerError> {
    let now = Utc::now().timestamp();
    let text = path.to_string_lossy().into_owned();
    let existing = folders_in(conn, bot_id)?;
    let write = write
        || (!exact
            && existing
                .iter()
                .any(|f| same_path(Path::new(&f.path), path) && f.write && !f.stale));
    for folder in &existing {
        let other = Path::new(&folder.path);
        if same_path(other, path)
            || mahcode_core::platform::path_is_within(other, path) && (write || !folder.write)
        {
            conn.execute(
                "UPDATE bot_folders SET removed_at = ?2 WHERE id = ?1",
                params![folder.id, now],
            )?;
        }
    }
    let repos = if write {
        git::repos_in(path)
    } else {
        Vec::new()
    };
    conn.execute(
        "INSERT INTO bot_folders (id, bot_id, path, write, created_at, repos)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        params![
            Uuid::new_v4().to_string(),
            bot_id,
            text,
            write,
            now,
            serde_json::to_string(&repos).unwrap_or_else(|_| "[]".into()),
        ],
    )?;
    if write {
        git::share(path, repos);
    }
    Ok(())
}

/// Take a folder away; `false` when it is not one of the bot's.
pub(crate) fn remove(state: &AppState, bot_id: &str, id: &str) -> Result<bool, ServerError> {
    let changed = state.db.lock().execute(
        "UPDATE bot_folders SET removed_at = ?3
          WHERE id = ?1 AND bot_id = ?2 AND removed_at IS NULL",
        params![id, bot_id, Utc::now().timestamp()],
    )?;
    if changed == 1 {
        // A command already running keeps the folder mounted.
        crate::personal::policy::stop_processes(state, bot_id);
    }
    Ok(changed == 1)
}
