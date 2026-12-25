//! The transcriber of this daemon: the owner's settings, the model on disk, the
//! built-in engine and the local server.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use async_trait::async_trait;

use super::model::{FILE_NAME, ModelStore};
use super::settings::{EngineKind, Settings};
use super::{
    FoundFile, MAX_BYTES, MAX_SECONDS, Transcript, Turn, Voice, VoiceError, VoiceState,
    VoiceStatus, audio, server,
};

pub(crate) struct LocalVoice {
    dir: PathBuf,
    settings: Mutex<Settings>,
    store: Arc<ModelStore>,
    slot: Arc<tokio::sync::Mutex<()>>,
    /// Where to look for a model that is already on this computer.
    home: Option<PathBuf>,
    #[cfg(feature = "voice")]
    engine: std::sync::OnceLock<Option<super::engine::Engine>>,
}

fn engine_supported() -> bool {
    #[cfg(feature = "voice")]
    return super::engine::processor_supported();
    #[cfg(not(feature = "voice"))]
    false
}

/// Where other programs keep this model. Only the exact file name is looked
/// for; nothing else in those folders is read.
fn known_places(home: &Path) -> Vec<PathBuf> {
    [
        ".local/share/superwhisper/models",
        ".local/share/com.pais.handy/models",
        "Library/Application Support/superwhisper/models",
        "Library/Application Support/com.pais.handy/models",
    ]
    .iter()
    .map(|dir| home.join(dir).join(FILE_NAME))
    .collect()
}

impl LocalVoice {
    /// Keeps its settings and downloaded model in `dir`.
    pub(crate) fn new(dir: PathBuf) -> Self {
        let home = std::env::var_os("HOME").map(PathBuf::from);
        Self::with(dir.clone(), Arc::new(ModelStore::new(dir)), home)
    }

    pub(super) fn with(dir: PathBuf, store: Arc<ModelStore>, home: Option<PathBuf>) -> Self {
        Self {
            settings: Mutex::new(Settings::load(&dir)),
            dir,
            store,
            slot: Arc::default(),
            home,
            #[cfg(feature = "voice")]
            engine: Default::default(),
        }
    }

    fn settings(&self) -> MutexGuard<'_, Settings> {
        self.settings.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The model file in use.
    fn model_path(&self, settings: &Settings) -> PathBuf {
        match &settings.file {
            Some(file) => PathBuf::from(file),
            None => self.store.path(),
        }
    }

    fn found(&self, settings: &Settings) -> Vec<FoundFile> {
        let Some(home) = &self.home else {
            return Vec::new();
        };
        known_places(home)
            .into_iter()
            .filter_map(|path| {
                let size = std::fs::metadata(&path).ok().filter(|m| m.is_file())?.len();
                let path = path.to_str()?.to_string();
                (settings.file.as_deref() != Some(&path)).then_some(FoundFile {
                    path,
                    size_bytes: size,
                })
            })
            .collect()
    }

    fn check_file(path: &Path) -> Result<(), String> {
        if !path.is_absolute() || !path.is_file() {
            return Err("Enter the full path of a model file on this computer.".into());
        }
        #[cfg(feature = "voice")]
        if engine_supported() && super::engine::check(path) {
            return Ok(());
        }
        Err("That file is not a Parakeet model in GGUF format that mahcode can read.".into())
    }

    #[cfg(feature = "voice")]
    async fn built_in(&self, path: PathBuf, samples: Vec<f32>) -> Result<String, VoiceError> {
        let engine = self
            .engine
            .get_or_init(|| super::engine::Engine::start().ok())
            .as_ref()
            .ok_or(VoiceError::Failed)?;
        engine.run(path, samples).await
    }

    #[cfg(not(feature = "voice"))]
    async fn built_in(&self, _path: PathBuf, _samples: Vec<f32>) -> Result<String, VoiceError> {
        Err(VoiceError::NotSetUp)
    }

    fn unload(&self) {
        #[cfg(feature = "voice")]
        if let Some(Some(engine)) = self.engine.get() {
            engine.unload();
        }
    }
}

#[async_trait]
impl Voice for LocalVoice {
    fn status(&self) -> VoiceStatus {
        let settings = self.settings().clone();
        let (download, downloaded, mut error) = self.store.progress();
        let state = match settings.engine {
            EngineKind::Server => {
                error = None;
                match settings.server_url.is_empty() || settings.server_model.is_empty() {
                    true => VoiceState::Off,
                    false => VoiceState::Ready,
                }
            }
            EngineKind::Parakeet if !engine_supported() => VoiceState::Unsupported,
            EngineKind::Parakeet => match &settings.file {
                Some(file) if Path::new(file).is_file() => VoiceState::Ready,
                Some(_) => VoiceState::Missing,
                None => download,
            },
        };
        let present = self.store.present();
        VoiceStatus {
            state,
            size_bytes: self.store.size(),
            downloaded_bytes: downloaded,
            disk_bytes: if present { self.store.size() } else { 0 },
            can_download: !present && engine_supported(),
            error,
            found: self.found(&settings),
            settings,
        }
    }

    async fn configure(&self, mut settings: Settings) -> Result<(), String> {
        settings.server_url = settings.server_url.trim().to_string();
        settings.server_model = settings.server_model.trim().to_string();
        settings.file = settings
            .file
            .map(|f| f.trim().to_string())
            .filter(|f| !f.is_empty());
        let current = self.settings().clone();
        match settings.engine {
            EngineKind::Server => {
                server::endpoint(&settings.server_url).await?;
                let model = &settings.server_model;
                if model.is_empty() || model.len() > 200 || model.chars().any(char::is_control) {
                    return Err("Enter the model name the server expects.".into());
                }
            }
            EngineKind::Parakeet => {
                if let Some(file) = &settings.file
                    && current.file.as_ref() != Some(file)
                {
                    let path = PathBuf::from(file);
                    tokio::task::spawn_blocking(move || Self::check_file(&path))
                        .await
                        .map_err(|_| "That file could not be read.".to_string())??;
                }
            }
        }
        settings
            .save(&self.dir)
            .map_err(|e| format!("Could not save the settings: {e}"))?;
        *self.settings() = settings;
        self.unload();
        Ok(())
    }

    fn start_download(&self) {
        if engine_supported() {
            self.store.start_download();
        }
    }

    async fn delete(&self) -> std::io::Result<()> {
        self.store.delete()?;
        self.unload();
        Ok(())
    }

    async fn turn(&self) -> Turn {
        Turn::wait(self.slot.clone()).await
    }

    async fn transcribe(&self, _turn: &Turn, audio: Vec<u8>) -> Result<Transcript, VoiceError> {
        match self.status().state {
            VoiceState::Ready => {}
            VoiceState::Missing => return Err(VoiceError::ModelMissing),
            _ => return Err(VoiceError::NotSetUp),
        }
        if audio.len() as u64 > MAX_BYTES {
            return Err(VoiceError::TooLong);
        }
        let settings = self.settings().clone();
        // A decoder bug on a hostile file is a failed message, not a crash.
        let samples = tokio::task::spawn_blocking(move || audio::decode(&audio, MAX_SECONDS))
            .await
            .map_err(|_| VoiceError::Unreadable)??;
        let seconds = samples.len() as f64 / audio::SAMPLE_RATE as f64;
        let text = match settings.engine {
            EngineKind::Server => {
                let wav = audio::wav(&samples);
                server::transcribe(&settings.server_url, &settings.server_model, wav).await?
            }
            EngineKind::Parakeet => self.built_in(self.model_path(&settings), samples).await?,
        };
        Ok(Transcript {
            text,
            duration: std::time::Duration::from_secs_f64(seconds),
        })
    }
}

#[cfg(test)]
#[path = "local_tests.rs"]
mod tests;
