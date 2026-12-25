//! The speech model on disk: downloaded when the owner asks, over https,
//! checked against a pinned SHA-256, and removable.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use sha2::{Digest, Sha256};
use tokio::io::AsyncWriteExt as _;
use tokio::task::JoinHandle;

use super::VoiceState;

/// Replaces where the files are fetched from (a mirror, or a local server).
const BASE_URL_ENV: &str = "MAHCODE_VOICE_MODEL_URL";
/// A download that sends nothing for this long has failed.
const STALL: Duration = Duration::from_secs(60);

#[derive(Clone, Debug)]
pub(super) struct ModelFile {
    pub name: String,
    pub url: String,
    pub size: u64,
    pub sha256: String,
}

fn pinned(name: &str, repo: &str, size: u64, sha256: &str) -> ModelFile {
    let base = std::env::var(BASE_URL_ENV).ok().filter(|v| !v.is_empty());
    let url = match base {
        Some(base) => format!("{}/{name}", base.trim_end_matches('/')),
        None => format!("https://huggingface.co/{repo}/{name}"),
    };
    ModelFile {
        name: name.into(),
        url,
        size,
        sha256: sha256.into(),
    }
}

pub(super) const FILE_NAME: &str = "parakeet-tdt-0.6b-v3-Q4_K_M.gguf";
const SIZE: u64 = 485_425_504;

/// NVIDIA Parakeet TDT 0.6B v3 (CC BY 4.0), as GGUF for transcribe.cpp.
fn file() -> ModelFile {
    pinned(
        FILE_NAME,
        "handy-computer/parakeet-tdt-0.6b-v3-gguf/resolve/1d191e69bad32acb0abad57b7679c1860183eeba",
        SIZE,
        "b68557be1e3c40207fd7c4bd9d63f1d3316b963f15325bfb0cc16a8bb0ffd181",
    )
}

#[derive(Default)]
struct Download {
    task: Option<JoinHandle<()>>,
    error: Option<String>,
}

pub(super) struct ModelStore {
    dir: PathBuf,
    file: ModelFile,
    download: Mutex<Download>,
    /// Bytes of the download so far.
    done: AtomicU64,
}

fn part_of(path: &Path) -> PathBuf {
    path.with_extension("part")
}

impl ModelStore {
    pub(super) fn new(dir: PathBuf) -> Self {
        Self::with_file(dir, file())
    }

    pub(super) fn with_file(dir: PathBuf, file: ModelFile) -> Self {
        Self {
            dir,
            file,
            download: Mutex::default(),
            done: AtomicU64::new(0),
        }
    }

    fn download_state(&self) -> MutexGuard<'_, Download> {
        self.download.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub(super) fn path(&self) -> PathBuf {
        self.dir.join(&self.file.name)
    }

    /// Only a checked file gets its final name, so its size is enough here.
    pub(super) fn present(&self) -> bool {
        std::fs::metadata(self.path()).is_ok_and(|m| m.len() == self.file.size)
    }

    pub(super) fn size(&self) -> u64 {
        self.file.size
    }

    /// State of the download, the bytes so far and why it failed.
    pub(super) fn progress(&self) -> (VoiceState, u64, Option<String>) {
        let download = self.download_state();
        let running = download.task.as_ref().is_some_and(|t| !t.is_finished());
        if self.present() {
            (VoiceState::Ready, self.file.size, None)
        } else if running {
            (VoiceState::Downloading, self.done.load(Ordering::Relaxed), None)
        } else if download.error.is_some() {
            (VoiceState::Failed, 0, download.error.clone())
        } else {
            (VoiceState::Off, 0, None)
        }
    }

    pub(super) fn start_download(self: &Arc<Self>) {
        let ready = self.present();
        let mut download = self.download_state();
        if ready || download.task.as_ref().is_some_and(|t| !t.is_finished()) {
            return;
        }
        download.error = None;
        self.done.store(0, Ordering::Relaxed);
        let store = Arc::clone(self);
        download.task = Some(tokio::spawn(async move {
            if let Err(error) = store.fetch_to_disk().await {
                tracing::warn!(%error, "voice: the model download failed");
                store.download_state().error = Some(error);
            }
        }));
    }

    async fn fetch_to_disk(&self) -> Result<(), String> {
        tokio::fs::create_dir_all(&self.dir)
            .await
            .map_err(|e| format!("could not create the model folder: {e}"))?;
        let path = self.path();
        let part = part_of(&path);
        let result = match self.fetch(&self.file, &part).await {
            Ok(()) => tokio::fs::rename(&part, &path)
                .await
                .map_err(|e| format!("could not store the model: {e}")),
            error => error,
        };
        if result.is_err() {
            let _ = tokio::fs::remove_file(&part).await;
        }
        result
    }

    async fn fetch(&self, file: &ModelFile, part: &Path) -> Result<(), String> {
        let failed = |e: reqwest::Error| format!("the download failed: {}", e.without_url());
        let stored = |e: std::io::Error| format!("could not store the model: {e}");
        let client = reqwest::Client::builder()
            // Redirects (to the download servers) must stay on https.
            .https_only(file.url.starts_with("https://"))
            .connect_timeout(Duration::from_secs(20))
            .read_timeout(STALL)
            .build()
            .map_err(failed)?;
        let response = client.get(&file.url).send().await.map_err(failed)?;
        let mut response = response.error_for_status().map_err(failed)?;
        let mut out = tokio::fs::File::create(part).await.map_err(stored)?;
        let mut hash = Sha256::new();
        let mut size = 0_u64;
        while let Some(chunk) = response.chunk().await.map_err(failed)? {
            size += chunk.len() as u64;
            if size > file.size {
                return Err("the file is larger than expected".into());
            }
            hash.update(&chunk);
            out.write_all(&chunk).await.map_err(stored)?;
            self.done.fetch_add(chunk.len() as u64, Ordering::Relaxed);
        }
        out.sync_all().await.map_err(stored)?;
        if size != file.size || hex::encode(hash.finalize()) != file.sha256 {
            return Err("the file failed its checksum".into());
        }
        Ok(())
    }

    pub(super) fn delete(&self) -> std::io::Result<()> {
        let mut download = self.download_state();
        if let Some(task) = download.task.take() {
            task.abort();
        }
        download.error = None;
        let path = self.path();
        for path in [part_of(&path), path] {
            match std::fs::remove_file(path) {
                Err(error) if error.kind() != std::io::ErrorKind::NotFound => return Err(error),
                _ => {}
            }
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "model_tests.rs"]
mod tests;
