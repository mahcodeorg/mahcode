//! Links and fake programs for tests that run on Unix and Windows.

use std::path::{Path, PathBuf};

/// A symbolic link at `link` to `target`.
pub(crate) fn symlink(target: impl AsRef<Path>, link: impl AsRef<Path>) -> std::io::Result<()> {
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(target, link)
    }
    // Windows has one kind of link for folders and another for files.
    #[cfg(windows)]
    {
        use std::os::windows::fs::{symlink_dir, symlink_file};
        let (target, link) = (target.as_ref(), link.as_ref());
        let is_dir = link.parent().is_some_and(|parent| parent.join(target).is_dir());
        if is_dir {
            symlink_dir(target, link)
        } else {
            symlink_file(target, link)
        }
    }
}

/// A `sh` script that can be started as a program, at `dir/name`.
pub(crate) fn shell_program(dir: &Path, name: &str, body: &str) -> std::io::Result<PathBuf> {
    let script = dir.join(name);
    std::fs::write(&script, format!("#!/bin/sh\n{body}\n"))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755))?;
        Ok(script)
    }
    // Windows does not start scripts, so a batch file hands this one to Git's
    // bash. The `bash` on PATH may be the WSL one.
    #[cfg(windows)]
    {
        let git = mahcode_core::platform::find_executable_in_path("git")
            .ok_or(std::io::ErrorKind::NotFound)?;
        let bash = git
            .ancestors()
            .map(|dir| dir.join("bin").join("bash.exe"))
            .find(|path| path.is_file())
            .ok_or(std::io::ErrorKind::NotFound)?;
        let batch = dir.join(format!("{name}.cmd"));
        std::fs::write(&batch, format!("@\"{}\" \"%~dp0{name}\" %*\r\n", bash.display()))?;
        Ok(batch)
    }
}
