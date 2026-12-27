//! A log file with a size limit: at the limit it becomes `<name>.1`, replacing
//! the previous one, so a log never takes more than twice the limit.

use std::fs::{File, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

pub const LIMIT: u64 = 5 * 1024 * 1024;

pub struct RotatingLog {
    path: PathBuf,
    limit: u64,
    file: Option<File>,
    size: u64,
}

impl RotatingLog {
    pub fn open(path: &Path, limit: u64) -> io::Result<Self> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let file = OpenOptions::new().create(true).append(true).open(path)?;
        let size = file.metadata()?.len();
        Ok(Self {
            path: path.to_path_buf(),
            limit,
            file: Some(file),
            size,
        })
    }

    pub fn write(&mut self, bytes: &[u8]) -> io::Result<()> {
        if self.size > 0 && self.size + bytes.len() as u64 > self.limit {
            self.rotate()?;
        }
        if let Some(file) = &mut self.file {
            file.write_all(bytes)?;
            self.size += bytes.len() as u64;
        }
        Ok(())
    }

    fn rotate(&mut self) -> io::Result<()> {
        // Windows cannot rename a file that is open.
        self.file = None;
        let mut old = self.path.clone().into_os_string();
        old.push(".1");
        let _ = std::fs::remove_file(&old);
        // When another process holds the log, keep appending to it.
        let renamed = std::fs::rename(&self.path, &old).is_ok();
        let file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.path)?;
        self.size = if renamed { 0 } else { file.metadata()?.len() };
        self.file = Some(file);
        Ok(())
    }
}

#[cfg(test)]
#[path = "logfile_tests.rs"]
mod tests;
