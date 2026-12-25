//! Which files named in a message's text may be read and sent with it.
//!
//! A request attaches nothing unless its sender says so: a background call
//! (a title, a summary) quoting a transcript must not pick up files from it.
//! The conversation turn allows any file; a turn confined to a folder only
//! what really lies under its directories.

use std::fs::File;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// Largest file attached from a message's text.
const MAX_BYTES: u64 = 10 * 1024 * 1024;

/// What may be attached from paths written in message text.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum TextFiles {
    #[default]
    None,
    Anywhere,
    /// Only files under these directories.
    Within(Arc<[PathBuf]>),
}

impl TextFiles {
    /// The bytes of `path`, if it may be attached and is small enough.
    pub(crate) fn read(&self, path: &Path) -> Option<Vec<u8>> {
        let roots = match self {
            Self::None => return None,
            Self::Anywhere => {
                return std::fs::read(path).ok().filter(|b| b.len() as u64 <= MAX_BYTES);
            }
            Self::Within(roots) => roots,
        };
        let (file, real) = open(path)?;
        let inside = roots
            .iter()
            .filter_map(|root| root.canonicalize().ok())
            // A root of `/` would allow everything.
            .any(|root| root.parent().is_some() && real.starts_with(&root));
        if !inside || !file.metadata().ok()?.is_file() {
            return None;
        }
        let mut bytes = Vec::new();
        file.take(MAX_BYTES + 1).read_to_end(&mut bytes).ok()?;
        (bytes.len() as u64 <= MAX_BYTES).then_some(bytes)
    }
}

/// Open `path` and say which file that really was, so that a link swapped in
/// after a check cannot redirect the read.
#[cfg(target_os = "linux")]
fn open(path: &Path) -> Option<(File, PathBuf)> {
    use std::os::fd::AsRawFd;
    use std::os::unix::fs::OpenOptionsExt;
    let file = std::fs::OpenOptions::new()
        .read(true)
        // A pipe must not block the daemon.
        .custom_flags(libc::O_NONBLOCK)
        .open(path)
        .ok()?;
    let real = std::fs::read_link(format!("/proc/self/fd/{}", file.as_raw_fd())).ok()?;
    Some((file, real))
}

/// Elsewhere commands are off for a confined bot, so nothing swaps links.
#[cfg(not(target_os = "linux"))]
fn open(path: &Path) -> Option<(File, PathBuf)> {
    let real = path.canonicalize().ok()?;
    real.is_file().then(|| File::open(&real).ok())?.map(|file| (file, real))
}
