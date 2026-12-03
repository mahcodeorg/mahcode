//! Favorite models shared between the terminal UI and the web GUI.
//!
//! Favorites live in `~/.config/mahcode/favorites.json` as a pretty-printed
//! JSON array of model id strings — the same file and format the terminal UI
//! reads and writes. `GET`/`PUT /api/models/favorites` expose it over HTTP
//! (behind the same auth layer as `/api/models`).

use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use axum::Router;
use axum::extract::rejection::JsonRejection;
use axum::response::Json;
use axum::routing::get;
use serde::{Deserialize, Serialize};

use crate::AppState;
use crate::error::ServerError;

/// Maximum number of favorites stored.
pub(crate) const MAX_FAVORITES: usize = 200;
/// Maximum length (in characters) of a single model id.
pub(crate) const MAX_MODEL_ID_CHARS: usize = 256;

/// Serializes writers so concurrent PUTs never interleave temp files.
static WRITE_LOCK: Mutex<()> = Mutex::new(());

/// Request and response body for `/api/models/favorites`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FavoritesBody {
    /// Favorite model ids in display order.
    pub models: Vec<String>,
}

/// Default favorites file: `$HOME/.config/mahcode/favorites.json`.
#[cfg(not(test))]
fn default_favorites_path() -> Option<PathBuf> {
    std::env::var("HOME")
        .ok()
        .map(PathBuf::from)
        .or_else(std::env::home_dir)
        .map(|home| home.join(".config/mahcode/favorites.json"))
}

/// In tests the default path is only what a test explicitly injected, so the
/// real `~/.config` is never touched.
#[cfg(test)]
fn default_favorites_path() -> Option<PathBuf> {
    TEST_PATH.lock().ok().and_then(|path| path.clone())
}

#[cfg(test)]
pub(crate) static TEST_PATH: Mutex<Option<PathBuf>> = Mutex::new(None);

/// Reads favorites from `path`; a missing or corrupt file yields an empty list.
pub(crate) fn load_favorites(path: &Path) -> Vec<String> {
    std::fs::read_to_string(path)
        .ok()
        .and_then(|text| serde_json::from_str::<Vec<String>>(&text).ok())
        .unwrap_or_default()
}

/// Trims entries, drops empties and duplicates (keeping first occurrence),
/// and validates the count and id length limits.
pub(crate) fn normalize_favorites(models: Vec<String>) -> Result<Vec<String>, String> {
    let mut out: Vec<String> = Vec::with_capacity(models.len());
    for raw in models {
        let id = raw.trim();
        if id.is_empty() {
            continue;
        }
        if id.chars().count() > MAX_MODEL_ID_CHARS {
            return Err(format!("model id exceeds {MAX_MODEL_ID_CHARS} characters"));
        }
        if !out.iter().any(|existing| existing == id) {
            out.push(id.to_string());
        }
    }
    if out.len() > MAX_FAVORITES {
        return Err(format!(
            "at most {MAX_FAVORITES} favorite models are allowed"
        ));
    }
    Ok(out)
}

/// Atomically writes `models` to `path` as pretty JSON (temp file + rename),
/// creating the parent directory when needed.
pub(crate) fn save_favorites(path: &Path, models: &[String]) -> std::io::Result<()> {
    let _guard = WRITE_LOCK
        .lock()
        .unwrap_or_else(|poison| poison.into_inner());
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let json = serde_json::to_string_pretty(models).map_err(std::io::Error::other)?;
    let file_name = path.file_name().map_or_else(
        || "favorites.json".into(),
        |n| n.to_string_lossy().into_owned(),
    );
    let tmp = path.with_file_name(format!(".{file_name}.tmp-{}", std::process::id()));
    let result = (|| {
        let mut file = std::fs::File::create(&tmp)?;
        file.write_all(json.as_bytes())?;
        file.sync_all()?;
        std::fs::rename(&tmp, path)
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    result
}

/// Normalizes and stores `models` at `path`, returning the stored list.
pub(crate) fn store_favorites(
    path: &Path,
    models: Vec<String>,
) -> Result<Vec<String>, ServerError> {
    let models = normalize_favorites(models).map_err(ServerError::BadRequest)?;
    save_favorites(path, &models)?;
    Ok(models)
}

fn require_path() -> Result<PathBuf, ServerError> {
    default_favorites_path().ok_or_else(|| {
        ServerError::Io(std::io::Error::new(
            std::io::ErrorKind::NotFound,
            "home directory is not available",
        ))
    })
}

/// `GET /api/models/favorites` — favorite model ids.
async fn get_favorites() -> Json<FavoritesBody> {
    let models = default_favorites_path()
        .map(|path| load_favorites(&path))
        .unwrap_or_default();
    Json(FavoritesBody { models })
}

/// `PUT /api/models/favorites` — replace the favorite model ids.
async fn put_favorites(
    body: Result<Json<FavoritesBody>, JsonRejection>,
) -> Result<Json<FavoritesBody>, ServerError> {
    let Json(body) = body.map_err(|err| ServerError::BadRequest(err.body_text()))?;
    let path = require_path()?;
    let models = tokio::task::spawn_blocking(move || store_favorites(&path, body.models))
        .await
        .map_err(|err| ServerError::Io(std::io::Error::other(err)))??;
    Ok(Json(FavoritesBody { models }))
}

/// Routes for `/api/models/favorites`.
pub(crate) fn favorites_routes() -> Router<AppState> {
    Router::new().route(
        "/api/models/favorites",
        get(get_favorites).put(put_favorites),
    )
}
