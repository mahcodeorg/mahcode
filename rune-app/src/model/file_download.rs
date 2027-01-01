//! Bounded relay-compatible downloads and saving sent files.

use std::io::{self, Read, Write};
#[cfg(target_os = "ios")]
use std::os::unix::fs::DirBuilderExt;
use std::path::Path;
#[cfg(target_os = "ios")]
use std::path::PathBuf;

use super::api::{Client, attachment_path};
use super::attachments::SentFileRef;
use super::composer_attachments::MAX_FILE_BYTES;
use super::pictures::is_safe_name;
use super::source::Source;

const PART_BYTES: usize = 2 * 1024 * 1024;

pub fn suggested_name(name: &str) -> &str {
    let base = name.rsplit(['/', '\\']).next().unwrap_or_default();
    if is_safe_name(base) && base.len() <= 240 && !base.chars().any(char::is_control) {
        base
    } else {
        "attachment"
    }
}

pub fn download(source: &Source, file: &SentFileRef) -> Result<Vec<u8>, String> {
    if !is_safe_name(&file.stored) || !is_safe_name(&file.session_id) {
        return Err("Invalid attachment name".into());
    }
    let Source::Daemon(client) = source else {
        return source.attachment(&file.session_id, &file.stored, MAX_FILE_BYTES as usize);
    };
    let path = attachment_path(&file.session_id, &file.stored);
    let mut bytes = Vec::new();
    for part in 0.. {
        let start = bytes.len();
        read_part(client, &format!("{path}?part={part}"), &mut bytes)?;
        let received = bytes.len() - start;
        if received > PART_BYTES {
            return Err("The daemon returned an oversized attachment part".into());
        }
        if bytes.len() > MAX_FILE_BYTES as usize {
            return Err(format!(
                "Attachment exceeds {} MB limit",
                MAX_FILE_BYTES / 1024 / 1024
            ));
        }
        if received < PART_BYTES {
            return Ok(bytes);
        }
    }
    unreachable!()
}

fn read_part(client: &Client, path: &str, bytes: &mut Vec<u8>) -> Result<(), String> {
    let mut response = client
        .agent
        .get(format!("{}{path}", client.base))
        .header("Accept", "application/octet-stream")
        .config()
        .http_status_as_error(false)
        .build()
        .call()
        .map_err(super::api::format_ureq_error)?;
    let status = response.status();
    if !status.is_success() {
        let mut body = String::new();
        let _ = response
            .body_mut()
            .as_reader()
            .take(4096)
            .read_to_string(&mut body);
        let detail = serde_json::from_str::<serde_json::Value>(&body).ok();
        return Err(detail
            .as_ref()
            .and_then(|value| value["error"].as_str())
            .map_or_else(
                || format!("The daemon answered {}", status.as_u16()),
                str::to_owned,
            ));
    }
    response
        .body_mut()
        .as_reader()
        .take((PART_BYTES + 1) as u64)
        .read_to_end(bytes)
        .map_err(|error| error.to_string())?;
    Ok(())
}

/// Writes to the file granted by the system Save dialog, which confirms replacements.
pub fn save_selected(target: &Path, bytes: &[u8]) -> io::Result<()> {
    let mut options = std::fs::OpenOptions::new();
    options.write(true);
    match target.symlink_metadata() {
        Ok(meta) if meta.is_file() => {
            let mut file = options.open(target)?;
            if !file.metadata()?.is_file() {
                return Err(io::Error::other("The destination is not a regular file"));
            }
            file.set_len(0)?;
            file.write_all(bytes)?;
            file.sync_all()
        }
        Ok(_) => Err(io::Error::other("The destination is not a regular file")),
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            let mut file = options.create_new(true).open(target)?;
            let result = file.write_all(bytes).and_then(|()| file.sync_all());
            drop(file);
            if result.is_err() {
                std::fs::remove_file(target)?;
            }
            result
        }
        Err(error) => Err(error),
    }
}

#[cfg(target_os = "ios")]
pub(crate) struct StagedFile {
    dir: PathBuf,
    path: PathBuf,
}

#[cfg(target_os = "ios")]
impl StagedFile {
    const PREFIX: &str = ".mahcode-download-";

    pub(crate) fn write(name: &str, bytes: &[u8]) -> io::Result<Self> {
        let parent = std::env::temp_dir();
        Self::clean_old(&parent);
        let dir = parent.join(format!("{}{}", Self::PREFIX, uuid::Uuid::new_v4()));
        std::fs::DirBuilder::new().mode(0o700).create(&dir)?;
        let staged = Self {
            path: dir.join(suggested_name(name)),
            dir,
        };
        std::fs::write(&staged.path, bytes)?;
        Ok(staged)
    }

    fn clean_old(parent: &Path) {
        use std::time::Duration;

        let Ok(entries) = parent.read_dir() else {
            return;
        };
        for entry in entries.flatten() {
            if entry
                .file_name()
                .to_str()
                .and_then(|name| name.strip_prefix(Self::PREFIX))
                .is_some_and(|id| uuid::Uuid::parse_str(id).is_ok())
                && entry.metadata().is_ok_and(|meta| {
                    meta.is_dir()
                        && meta.modified().is_ok_and(|time| {
                            time.elapsed()
                                .is_ok_and(|age| age >= Duration::from_secs(86_400))
                        })
                })
            {
                let _ = std::fs::remove_dir_all(entry.path());
            }
        }
    }

    pub(crate) fn path(&self) -> &Path {
        &self.path
    }
}

#[cfg(target_os = "ios")]
impl Drop for StagedFile {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
        let _ = std::fs::remove_dir(&self.dir);
    }
}
