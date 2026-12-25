//! Speech recognition: audio bytes in; text, duration or a typed error out. It
//! knows nothing about who is asking (Telegram is one caller).
//!
//! Audio is never sent anywhere else: either the built-in engine (Parakeet) or
//! a server on the loopback interface. The only other network use is
//! downloading the model, when the owner asks.

mod audio;
#[cfg(feature = "voice")]
mod engine;
mod local;
mod model;
pub(crate) mod routes;
mod server;
mod settings;

use std::time::{Duration, Instant};

use async_trait::async_trait;
use serde::Serialize;

pub(crate) use local::LocalVoice;
pub(crate) use settings::Settings;

/// Longest recording that is transcribed, for every caller. Longer ones are
/// refused whole.
pub(crate) const MAX_SECONDS: u32 = 5 * 60;
/// Largest recording taken in; five minutes of speech is far smaller.
pub(crate) const MAX_BYTES: u64 = 10 * 1024 * 1024;
/// A Russian sentence from the FLEURS set (CC BY 4.0), for the Test button.
const SAMPLE: &[u8] = include_bytes!("sample.ogg");

#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub(crate) enum VoiceError {
    #[error("Transcription is not set up.")]
    NotSetUp,
    #[error("The speech model file is missing.")]
    ModelMissing,
    #[error("The recording is too long.")]
    TooLong,
    #[error("No speech was heard.")]
    Silent,
    #[error("The audio could not be read.")]
    Unreadable,
    #[error("Transcription failed.")]
    Failed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum VoiceState {
    Off,
    Downloading,
    Ready,
    /// The chosen model file is gone.
    Missing,
    /// The download failed.
    Failed,
    /// This build or this computer cannot run the built-in engine.
    Unsupported,
}

/// A model file already on this computer.
#[derive(Clone, Debug, Serialize)]
pub(crate) struct FoundFile {
    pub path: String,
    pub size_bytes: u64,
}

/// What the settings page shows.
#[derive(Clone, Debug, Serialize)]
pub(crate) struct VoiceStatus {
    pub state: VoiceState,
    #[serde(flatten)]
    pub settings: Settings,
    /// Size of the download.
    pub size_bytes: u64,
    pub downloaded_bytes: u64,
    /// What mahcode's own copy takes on disk; Delete removes it.
    pub disk_bytes: u64,
    /// The model can be downloaded and no download of it is kept.
    pub can_download: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    /// Usable files that could be chosen instead of downloading.
    pub found: Vec<FoundFile>,
}

/// A recording's words and how long it is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Transcript {
    pub text: String,
    pub duration: Duration,
}

/// A place at the head of the queue: one recording is transcribed at a time,
/// whoever asks. Holding it while fetching the audio keeps only one in memory.
pub(crate) struct Turn {
    _slot: tokio::sync::OwnedMutexGuard<()>,
}

impl Turn {
    pub(crate) async fn wait(queue: std::sync::Arc<tokio::sync::Mutex<()>>) -> Self {
        Self {
            _slot: queue.lock_owned().await,
        }
    }
}

#[async_trait]
pub(crate) trait Voice: Send + Sync {
    fn status(&self) -> VoiceStatus;
    /// The owner's choice of model or server. The error says what is wrong.
    async fn configure(&self, settings: Settings) -> Result<(), String>;
    /// Start fetching the model; does nothing while it runs or once it is there.
    fn start_download(&self);
    /// Stop a download and remove mahcode's own copy of the model. A file the
    /// owner pointed to is never touched.
    async fn delete(&self) -> std::io::Result<()>;
    /// Wait until no other recording is being transcribed.
    async fn turn(&self) -> Turn;
    /// The words in an Ogg/Opus recording of at most [`MAX_SECONDS`] and
    /// [`MAX_BYTES`]. The audio stays in memory.
    async fn transcribe(&self, turn: &Turn, audio: Vec<u8>) -> Result<Transcript, VoiceError>;

    /// Transcribe the built-in sample: the words and the time taken.
    async fn test(&self) -> Result<(String, Duration), VoiceError> {
        let turn = self.turn().await;
        let started = Instant::now();
        let heard = self.transcribe(&turn, SAMPLE.to_vec()).await?;
        Ok((heard.text, started.elapsed()))
    }
}
