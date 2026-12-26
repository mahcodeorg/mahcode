//! Catalog, download and on-disk cache of the 3D character models.

use std::path::PathBuf;
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use futures_util::StreamExt;
use serde::Deserialize;
use sha2::{Digest, Sha256};

const BUILT_IN_CATALOG: &str = include_str!("../../../../assets/avatars-3d/catalog.json");
/// Replaces the catalog's base URL (a mirror, or a local server).
const BASE_URL_ENV: &str = "MAHCODE_AVATARS_3D_URL";
/// How a 3D character is written in a bot's `icon`.
pub(crate) const ICON_PREFIX: &str = "3d:";
/// Maximum accepted size for a downloaded `.vrma` animation clip (20 MiB).
const MAX_VRMA_BYTES: u64 = 20 * 1024 * 1024;
/// Canonical allowlist mapping snake_case animation id to `.vrma` filename.
pub(crate) const ANIMATIONS: &[(&str, &str)] = &[
    ("jump", "Jump.vrma"),
    ("clapping", "Clapping.vrma"),
    ("goodbye", "Goodbye.vrma"),
    ("relax", "Relax.vrma"),
    ("thinking", "Thinking.vrma"),
    ("look_around", "LookAround.vrma"),
    ("blush", "Blush.vrma"),
    ("sleepy", "Sleepy.vrma"),
    ("surprised", "Surprised.vrma"),
    ("sad", "Sad.vrma"),
    ("angry", "Angry.vrma"),
];

/// Returns the `.vrma` filename for an allowlisted animation id.
pub(crate) fn animation_file(id: &str) -> Option<&'static str> {
    ANIMATIONS.iter().find(|(name, _)| *name == id).map(|(_, file)| *file)
}

#[derive(Debug, Clone, Deserialize)]
pub(crate) struct Catalog {
    pub base_url: String,
    pub models: Vec<CatalogModel>,
}

#[derive(Debug, Clone, Deserialize)]
pub(crate) struct CatalogModel {
    pub id: String,
    pub file: String,
    pub size_bytes: u64,
    pub sha256: String,
}

impl Catalog {
    pub(crate) fn built_in() -> Result<Self, serde_json::Error> {
        serde_json::from_str(BUILT_IN_CATALOG)
    }
}

#[derive(Debug, thiserror::Error)]
pub(crate) enum ModelError {
    #[error("unknown 3D character")]
    Unknown,
    #[error("could not download the 3D character: {0}")]
    Download(String),
    #[error("could not store the 3D character: {0}")]
    Io(#[from] std::io::Error),
}

pub(crate) struct ModelStore {
    catalog: Catalog,
    dir: PathBuf,
    base_url: String,
    /// One download at a time, so two clients never fetch the same file twice.
    downloading: tokio::sync::Mutex<()>,
}

impl ModelStore {
    pub(crate) fn new(catalog: Catalog, dir: PathBuf, base_url: Option<String>) -> Self {
        let base_url = base_url.unwrap_or_else(|| catalog.base_url.clone());
        Self { catalog, dir, base_url, downloading: tokio::sync::Mutex::new(()) }
    }

    fn model(&self, id: &str) -> Result<&CatalogModel, ModelError> {
        self.catalog.models.iter().find(|m| m.id == id).ok_or(ModelError::Unknown)
    }

    /// The checksum is part of the name, so a new version is a new file.
    fn path_of(&self, model: &CatalogModel) -> PathBuf {
        let short = model.sha256.get(..16).unwrap_or(&model.sha256);
        self.dir.join(format!("{}-{short}.vrm", model.id))
    }

    fn matches(model: &CatalogModel, bytes: &[u8]) -> bool {
        bytes.len() as u64 == model.size_bytes && hex::encode(Sha256::digest(bytes)) == model.sha256
    }

    /// The verified model, from the cache or downloaded now.
    pub(crate) async fn load(&self, id: &str) -> Result<Vec<u8>, ModelError> {
        let model = self.model(id)?;
        let path = self.path_of(model);
        if let Ok(bytes) = tokio::fs::read(&path).await
            && Self::matches(model, &bytes)
        {
            return Ok(bytes);
        }
        let _turn = self.downloading.lock().await;
        // Someone else may have fetched it while we waited.
        if let Ok(bytes) = tokio::fs::read(&path).await
            && Self::matches(model, &bytes)
        {
            return Ok(bytes);
        }
        let bytes = self.download(model).await?;
        tokio::fs::create_dir_all(&self.dir).await?;
        let partial = path.with_extension("part");
        tokio::fs::write(&partial, &bytes).await?;
        tokio::fs::rename(&partial, &path).await?;
        Ok(bytes)
    }

    async fn download(&self, model: &CatalogModel) -> Result<Vec<u8>, ModelError> {
        let failed = |e: reqwest::Error| ModelError::Download(e.without_url().to_string());
        let url = format!("{}/{}", self.base_url.trim_end_matches('/'), model.file);
        let client = reqwest::Client::builder()
            .connect_timeout(Duration::from_secs(10))
            .timeout(Duration::from_secs(60))
            .build()
            .map_err(failed)?;
        let response = client.get(url).send().await.map_err(failed)?;
        let response = response.error_for_status().map_err(failed)?;
        let mut bytes = Vec::new();
        let mut body = response.bytes_stream();
        while let Some(chunk) = body.next().await {
            bytes.extend_from_slice(&chunk.map_err(failed)?);
            if bytes.len() as u64 > model.size_bytes {
                return Err(ModelError::Download("the file is larger than expected".into()));
            }
        }
        if !Self::matches(model, &bytes) {
            return Err(ModelError::Download("the file failed its checksum".into()));
        }
        Ok(bytes)
    }

    /// An allowlisted `.vrma` animation clip, from the cache or downloaded now.
    pub(crate) async fn load_vrma(&self, clip: &str) -> Result<Vec<u8>, ModelError> {
        let file = animation_file(clip).ok_or(ModelError::Unknown)?;
        let vrma_dir = self.dir.join("vrma");
        let path = vrma_dir.join(file);
        if let Ok(bytes) = tokio::fs::read(&path).await
            && !bytes.is_empty()
        {
            return Ok(bytes);
        }
        let _turn = self.downloading.lock().await;
        if let Ok(bytes) = tokio::fs::read(&path).await
            && !bytes.is_empty()
        {
            return Ok(bytes);
        }
        let bytes = self.download_vrma(file).await?;
        tokio::fs::create_dir_all(&vrma_dir).await?;
        let partial = path.with_extension("part");
        tokio::fs::write(&partial, &bytes).await?;
        tokio::fs::rename(&partial, &path).await?;
        Ok(bytes)
    }

    async fn download_vrma(&self, file: &str) -> Result<Vec<u8>, ModelError> {
        let failed = |e: reqwest::Error| ModelError::Download(e.without_url().to_string());
        let url = format!("{}/vrma/{file}", self.base_url.trim_end_matches('/'));
        let client = reqwest::Client::builder()
            .connect_timeout(Duration::from_secs(10))
            .timeout(Duration::from_secs(60))
            .build()
            .map_err(failed)?;
        let response = client.get(url).send().await.map_err(failed)?;
        let response = response.error_for_status().map_err(failed)?;
        let mut bytes = Vec::new();
        let mut body = response.bytes_stream();
        while let Some(chunk) = body.next().await {
            bytes.extend_from_slice(&chunk.map_err(failed)?);
            if bytes.len() as u64 > MAX_VRMA_BYTES {
                return Err(ModelError::Download("the file is larger than expected".into()));
            }
        }
        if bytes.is_empty() {
            return Err(ModelError::Download("the file is empty".into()));
        }
        Ok(bytes)
    }
}

/// The store of this daemon.
pub(crate) fn default_store() -> Option<Arc<ModelStore>> {
    static STORE: OnceLock<Option<Arc<ModelStore>>> = OnceLock::new();
    STORE
        .get_or_init(|| {
            let catalog = Catalog::built_in().ok()?;
            let dir = crate::daemon::default_data_dir().join("avatars-3d");
            let base = std::env::var(BASE_URL_ENV).ok().filter(|v| !v.is_empty());
            Some(Arc::new(ModelStore::new(catalog, dir, base)))
        })
        .clone()
}

/// The catalog id a bot's icon names, when it names a 3D character.
pub(crate) fn model_id_of_icon(icon: &str) -> Option<&str> {
    icon.trim().strip_prefix(ICON_PREFIX).filter(|id| !id.is_empty())
}

/// Starts downloading a bot's character in the background. A failure is silent:
/// the client asks again when it shows the bot.
pub(crate) fn prefetch(icon: &str) {
    let Some(id) = model_id_of_icon(icon).map(str::to_owned) else {
        return;
    };
    let (Some(store), Ok(runtime)) = (default_store(), tokio::runtime::Handle::try_current()) else {
        return;
    };
    runtime.spawn(async move {
        if let Err(error) = store.load(&id).await {
            tracing::warn!("3D character {id}: {error}");
        }
    });
}
