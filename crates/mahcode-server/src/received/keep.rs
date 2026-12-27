//! Writing a received file into a personal bot's own folder.
//!
//! The bot writes in that folder, so nothing there is trusted: every step is
//! taken relative to an opened directory, no link is followed and no existing
//! file is opened.

use std::path::Path;

/// Longest file name in bytes, leaving room for a number.
#[cfg(unix)]
const NAME_BYTES: usize = 200;
/// Files of one name before giving up.
#[cfg(unix)]
const COPIES: u32 = 1000;

/// A file kept in a bot's folder, removable without trusting any path.
pub(crate) struct Kept {
    subfolder: &'static str,
    #[cfg(unix)]
    dir: std::fs::File,
    pub(crate) name: String,
}

impl Kept {
    /// The path as the bot, working in its folder, names it.
    pub(crate) fn relative(&self) -> String {
        format!("{}/{}", self.subfolder, self.name)
    }
}

#[cfg(unix)]
/// The end of `name`, which holds the extension, in at most [`NAME_BYTES`].
fn clipped(name: &str) -> &str {
    let mut start = name.len().saturating_sub(NAME_BYTES);
    while !name.is_char_boundary(start) {
        start += 1;
    }
    &name[start..]
}

#[cfg(unix)]
fn numbered(name: &str, n: u32) -> String {
    match (n, name.split_once('.')) {
        (1, _) => name.to_string(),
        (_, Some((stem, ext))) => format!("{stem}-{n}.{ext}"),
        (_, None) => format!("{name}-{n}"),
    }
}

#[cfg(unix)]
mod sys {
    use std::ffi::CString;
    use std::fs::File;
    use std::io::{self, Write};
    use std::os::fd::{AsRawFd, FromRawFd};
    use std::os::unix::fs::OpenOptionsExt;
    use std::path::Path;

    use super::{COPIES, Kept, clipped, numbered};

    const DIRECTORY: i32 = libc::O_DIRECTORY | libc::O_NOFOLLOW | libc::O_CLOEXEC;

    fn c(name: &str) -> io::Result<CString> {
        CString::new(name).map_err(|_| io::ErrorKind::InvalidInput.into())
    }

    fn open_at(dir: &File, name: &str, flags: i32) -> io::Result<File> {
        let name = c(name)?;
        // SAFETY: `name` is a C string and `dir` an open descriptor.
        let fd = unsafe { libc::openat(dir.as_raw_fd(), name.as_ptr(), flags, 0o644) };
        if fd < 0 {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: `openat` returned a descriptor nothing else owns.
        Ok(unsafe { File::from_raw_fd(fd) })
    }

    fn unlink_at(dir: &File, name: &str) {
        if let Ok(name) = c(name) {
            // SAFETY: as for `open_at`.
            unsafe { libc::unlinkat(dir.as_raw_fd(), name.as_ptr(), 0) };
        }
    }

    pub(super) fn keep(
        folder: &Path,
        into: &'static str,
        name: &str,
        bytes: &[u8],
    ) -> io::Result<Kept> {
        let folder = std::fs::OpenOptions::new()
            .read(true)
            .custom_flags(DIRECTORY)
            .open(folder)?;
        let subfolder = c(into)?;
        // SAFETY: as for `open_at`.
        if unsafe { libc::mkdirat(folder.as_raw_fd(), subfolder.as_ptr(), 0o755) } != 0 {
            let error = io::Error::last_os_error();
            if error.kind() != io::ErrorKind::AlreadyExists {
                return Err(error);
            }
        }
        // Fails on a link or a plain file of that name.
        let dir = open_at(&folder, into, libc::O_RDONLY | DIRECTORY)?;
        let flags = libc::O_WRONLY | libc::O_CREAT | libc::O_EXCL | libc::O_NOFOLLOW;
        for n in 1..=COPIES {
            let name = numbered(clipped(name), n);
            let mut file = match open_at(&dir, &name, flags | libc::O_CLOEXEC) {
                Ok(file) => file,
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
                Err(error) => return Err(error),
            };
            if let Err(error) = file.write_all(bytes) {
                unlink_at(&dir, &name);
                return Err(error);
            }
            return Ok(Kept { subfolder: into, dir, name });
        }
        Err(io::ErrorKind::AlreadyExists.into())
    }

    pub(super) fn remove(kept: &Kept) {
        unlink_at(&kept.dir, &kept.name);
    }
}

#[cfg(not(unix))]
mod sys {
    use std::io;
    use std::path::Path;

    use super::Kept;

    pub(super) fn keep(_: &Path, _: &'static str, _: &str, _: &[u8]) -> io::Result<Kept> {
        Err(io::ErrorKind::Unsupported.into())
    }

    pub(super) fn remove(_: &Kept) {}
}

/// Keep `bytes` as a new file in the subfolder `into` of `folder`. The error
/// says why not, without any path.
pub(crate) fn keep(
    folder: &Path,
    into: &'static str,
    name: &str,
    bytes: &[u8],
) -> Result<Kept, String> {
    if name.is_empty() || name.starts_with('.') || name.contains(['/', '\\', '\0']) {
        return Err("the file name is not usable".into());
    }
    sys::keep(folder, into, name, bytes).map_err(|error| match error.raw_os_error() {
        _ if cfg!(not(unix)) && error.kind() == std::io::ErrorKind::Unsupported => {
            "mahcode cannot save into a bot's folder on this operating system yet".to_string()
        }
        #[cfg(unix)]
        Some(libc::ENOTDIR | libc::ELOOP) => {
            format!("\"{into}\" there is not an ordinary folder")
        }
        _ => error.kind().to_string(),
    })
}

pub(crate) fn remove(kept: &Kept) {
    sys::remove(kept);
}

#[cfg(all(test, unix))]
#[path = "keep_tests.rs"]
mod tests;

#[cfg(all(test, windows))]
#[path = "keep_windows_tests.rs"]
mod windows_tests;
