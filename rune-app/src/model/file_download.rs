//! Bounded relay-compatible downloads and private staging for sent files.

use std::io::{self, Read, Write};
use std::os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};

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

/// Owns a private staging directory. Dropping it removes even an incomplete write.
pub struct StagedFile {
    dir: PathBuf,
    path: PathBuf,
}

impl StagedFile {
    pub fn write(parent: &Path, name: &str, bytes: &[u8]) -> io::Result<Self> {
        let dir = parent.join(format!(".mahcode-download-{}", uuid::Uuid::new_v4()));
        std::fs::DirBuilder::new().mode(0o700).create(&dir)?;
        let staged = Self {
            path: dir.join(suggested_name(name)),
            dir,
        };
        let mut output = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&staged.path)?;
        output.write_all(bytes)?;
        output.sync_all()?;
        Ok(staged)
    }

    #[cfg(target_os = "ios")]
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Keep a file that arrived while staging. The overwrite case comes from the
    /// system save dialog, which has already asked about the existing destination.
    pub fn publish(self, target: &Path, replace: Option<&std::fs::Metadata>) -> io::Result<()> {
        let Some(original) = replace else {
            return std::fs::hard_link(&self.path, target);
        };
        let current = target.symlink_metadata()?;
        if !current.is_file()
            || current.dev() != original.dev()
            || current.ino() != original.ino()
            || current.ctime() != original.ctime()
            || current.ctime_nsec() != original.ctime_nsec()
        {
            return Err(io::Error::other("The destination changed while saving"));
        }
        std::fs::rename(&self.path, target)
    }
}

impl Drop for StagedFile {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
        let _ = std::fs::remove_dir(&self.dir);
    }
}
