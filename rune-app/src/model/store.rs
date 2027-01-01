//! What must survive a restart of the app: drafts and unconfirmed messages, one small file per
//! daemon.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, PoisonError};

use serde::{Deserialize, Serialize};

use super::app_prefs::AppPrefs;
use super::outbox::{Outgoing, SendState};

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Saved {
    /// By bot id.
    pub drafts: BTreeMap<String, String>,
    pub outbox: Vec<Outgoing>,
    /// The model last picked on this server.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_model: Option<String>,
    pub prefs: AppPrefs,
}

/// The app's state folder, named after the active app id (`mahcode-app` by default). An absolute
/// `XDG_STATE_HOME` wins; Android uses its internal files directory; else see [`state_dir_for`].
pub fn state_dir() -> Option<PathBuf> {
    let subdir = super::app_id::state_dir_name();
    let xdg = std::env::var_os("XDG_STATE_HOME").map(PathBuf::from);
    #[cfg(target_os = "android")]
    if !xdg.as_deref().is_some_and(Path::is_absolute)
        && let Some(dir) = rune::android::files_dir()
    {
        return Some(dir.join(subdir));
    }
    let home = std::env::var_os("HOME").map(PathBuf::from);
    state_dir_for(std::env::consts::OS, xdg, home, subdir)
}

/// [`state_dir`] without the environment: `<xdg>/<subdir>` for an absolute `xdg`, else under
/// `home`: `Library/Application Support/<subdir>` on iOS (`$HOME` is the app's container there,
/// and an iPhone refuses new folders at its top), `.local/state/<subdir>` elsewhere.
pub fn state_dir_for(
    os: &str,
    xdg: Option<PathBuf>,
    home: Option<PathBuf>,
    subdir: &str,
) -> Option<PathBuf> {
    if let Some(xdg) = xdg.filter(|p| p.is_absolute()) {
        return Some(xdg.join(subdir));
    }
    let base = match os {
        "ios" => "Library/Application Support",
        _ => ".local/state",
    };
    Some(home?.join(base).join(subdir))
}

/// The file for the daemon at `url`, in the state folder.
///
/// Legacy `http://` addresses keep their existing filename (`127-0-0-1-4040.json`) so nobody loses
/// drafts. `https://` keeps its scheme prefix so it never collides with `http://`.
pub fn path(url: &str) -> Option<PathBuf> {
    let name: String = url
        .trim_start_matches("http://")
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect();
    Some(state_dir()?.join(format!("{name}.json")))
}

/// What was saved. Messages that were on their way are offered again instead: nothing confirmed
/// them.
pub fn load(path: &Path) -> Saved {
    let mut saved: Saved = std::fs::read_to_string(path)
        .ok()
        .and_then(|body| serde_json::from_str(&body).ok())
        .unwrap_or_default();
    for m in &mut saved.outbox {
        if !matches!(m.state, SendState::Failed(_)) {
            m.state = SendState::Failed("The app closed before it was confirmed".into());
        }
    }
    saved
}

/// Writes `bytes` to `path` through a temporary file, readable by this user only (0600).
pub fn write_atomic(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};

    if let Some(dir) = path.parent() {
        std::fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(dir)?;
    }
    let part = path.with_extension("part");
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o600)
        .open(&part)?;
    file.write_all(bytes)?;
    std::fs::rename(part, path)
}

/// One save at a time: the last one of a server that is being left must also land last.
static SAVING: Mutex<()> = Mutex::new(());

/// Writes through a temporary file, readable by this user only.
pub fn save(path: &Path, saved: &Saved) -> std::io::Result<()> {
    save_unless(path, saved, &AtomicBool::new(false))
}

/// Like [`save`], but writes nothing once `stop` is set.
pub fn save_unless(path: &Path, saved: &Saved, stop: &AtomicBool) -> std::io::Result<()> {
    let _one = SAVING.lock().unwrap_or_else(PoisonError::into_inner);
    if stop.load(Ordering::Acquire) {
        return Ok(());
    }
    write_atomic(path, &serde_json::to_vec(saved)?)
}
