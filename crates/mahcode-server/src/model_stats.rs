//! Artificial Analysis model statistics: settings, write-only key storage,
//! disk/memory cache, background refresh, and HTTP routes.
//!
//! Endpoints:
//! - `GET /api/model-stats`
//! - `PUT /api/model-stats/settings`
//! - `POST /api/model-stats/refresh`

use std::io::{self, Write as _};
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use axum::extract::State;
use axum::routing::{get, post, put};
use axum::{Json, Router};
use chrono::{DateTime, TimeDelta, Utc};
use serde::{Deserialize, Serialize};
use tokio::sync::Mutex;

use crate::AppState;
use crate::db::Database;
use crate::error::ServerError;
use crate::model_stats_fetch::{DEFAULT_BASE_URL, FetchOutcome, ModelStatEntry, build_client, fetch_all_pages};

pub const GLOBAL_KEY_ENV: &str = "ARTIFICIAL_ANALYSIS_API_KEY";
const PREF_KEY: &str = "model_stats_settings";
const SUBDIR: &str = "model_stats";
const KEY_FILE: &str = "api_key";
const CACHE_FILE: &str = "cache.json";
const MAX_KEY_BYTES: usize = 512;
const BG_TICK: Duration = Duration::from_secs(60);
const FIRST_DELAY: Duration = Duration::from_secs(10);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum RefreshInterval {
    #[serde(rename = "1h")]
    OneHour,
    #[default]
    #[serde(rename = "6h")]
    SixHours,
    #[serde(rename = "12h")]
    TwelveHours,
    #[serde(rename = "24h")]
    TwentyFourHours,
    #[serde(rename = "manual")]
    Manual,
}

impl RefreshInterval {
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim() {
            "1h" => Some(Self::OneHour),
            "6h" => Some(Self::SixHours),
            "12h" => Some(Self::TwelveHours),
            "24h" => Some(Self::TwentyFourHours),
            "manual" => Some(Self::Manual),
            _ => None,
        }
    }

    pub fn delta(self) -> Option<TimeDelta> {
        match self {
            Self::OneHour => Some(TimeDelta::hours(1)),
            Self::SixHours => Some(TimeDelta::hours(6)),
            Self::TwelveHours => Some(TimeDelta::hours(12)),
            Self::TwentyFourHours => Some(TimeDelta::hours(24)),
            Self::Manual => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum KeySource {
    Settings,
    Global,
    None,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
struct SavedSettings {
    global_enabled: bool,
    refresh_interval: RefreshInterval,
}

impl SavedSettings {
    fn load(db: &Database) -> Self {
        db.get_preference(PREF_KEY)
            .ok()
            .flatten()
            .and_then(|json| serde_json::from_str(&json).ok())
            .unwrap_or_default()
    }

    fn save(&self, db: &Database) -> Result<(), ServerError> {
        let json = serde_json::to_string(self)?;
        db.set_preference(PREF_KEY, &json)
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
struct CachedData {
    tier: Option<String>,
    fetched_at: Option<DateTime<Utc>>,
    next_refresh_at: Option<DateTime<Utc>>,
    last_error: Option<String>,
    models: Vec<ModelStatEntry>,
}

/// Public response for `GET /api/model-stats` and `POST /api/model-stats/refresh`.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ModelStatsResponse {
    pub enabled: bool,
    pub key_source: KeySource,
    pub has_settings_key: bool,
    pub has_global_key: bool,
    pub tier: Option<String>,
    pub fetched_at: Option<DateTime<Utc>>,
    pub next_refresh_at: Option<DateTime<Utc>>,
    pub refresh_interval: RefreshInterval,
    pub last_error: Option<String>,
    pub models: Vec<ModelStatEntry>,
}

struct ResolvedKey {
    source: KeySource,
    has_settings_key: bool,
    has_global_key: bool,
    value: Option<String>,
}

impl std::fmt::Debug for ResolvedKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ResolvedKey")
            .field("source", &self.source)
            .field("has_settings_key", &self.has_settings_key)
            .field("has_global_key", &self.has_global_key)
            .field("value", &self.value.as_ref().map(|_| "[REDACTED]"))
            .finish()
    }
}

fn write_private(path: &Path, bytes: &[u8]) -> io::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            std::fs::set_permissions(parent, std::fs::Permissions::from_mode(0o700))?;
        }
    }
    let tmp = path.with_extension("tmp");
    let _ = std::fs::remove_file(&tmp);
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt as _;
        options.mode(0o600);
    }
    let mut file = options.open(&tmp)?;
    file.write_all(bytes)?;
    file.sync_all()?;
    std::fs::rename(&tmp, path)
}

pub(crate) struct ModelStatsService {
    dir: PathBuf,
    base_url: String,
    global_key_override: Option<Option<String>>,
    cache: Mutex<CachedData>,
    fetch_lock: Mutex<()>,
}

impl ModelStatsService {
    pub fn shared() -> &'static Arc<Self> {
        static SHARED: OnceLock<Arc<ModelStatsService>> = OnceLock::new();
        SHARED.get_or_init(|| {
            Arc::new(Self::new(
                crate::daemon::default_data_dir().join(SUBDIR),
                DEFAULT_BASE_URL.to_string(),
                None,
            ))
        })
    }

    pub fn new(dir: PathBuf, base_url: String, global_key_override: Option<Option<String>>) -> Self {
        let cache_path = dir.join(CACHE_FILE);
        let initial = std::fs::read_to_string(&cache_path)
            .ok()
            .and_then(|raw| serde_json::from_str::<CachedData>(&raw).ok())
            .unwrap_or_default();
        Self {
            dir,
            base_url,
            global_key_override,
            cache: Mutex::new(initial),
            fetch_lock: Mutex::new(()),
        }
    }

    fn key_path(&self) -> PathBuf {
        self.dir.join(KEY_FILE)
    }

    fn cache_path(&self) -> PathBuf {
        self.dir.join(CACHE_FILE)
    }

    fn read_settings_key(&self) -> Option<String> {
        let raw = std::fs::read_to_string(self.key_path()).ok()?;
        let trimmed = raw.trim();
        (!trimmed.is_empty()).then(|| trimmed.to_string())
    }

    fn write_settings_key(&self, key: &str) -> Result<(), ServerError> {
        write_private(&self.key_path(), key.as_bytes()).map_err(ServerError::Io)
    }

    fn remove_settings_key(&self) -> Result<(), ServerError> {
        match std::fs::remove_file(self.key_path()) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
            other => other.map_err(ServerError::Io),
        }
    }

    fn read_global_key(&self) -> Option<String> {
        if let Some(override_val) = &self.global_key_override {
            return override_val
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string);
        }
        std::env::var(GLOBAL_KEY_ENV)
            .ok()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
    }

    fn resolve_key(&self) -> ResolvedKey {
        let settings_key = self.read_settings_key();
        let global_key = self.read_global_key();
        let has_settings_key = settings_key.is_some();
        let has_global_key = global_key.is_some();
        if let Some(key) = settings_key {
            ResolvedKey {
                source: KeySource::Settings,
                has_settings_key,
                has_global_key,
                value: Some(key),
            }
        } else if let Some(key) = global_key {
            ResolvedKey {
                source: KeySource::Global,
                has_settings_key,
                has_global_key,
                value: Some(key),
            }
        } else {
            ResolvedKey {
                source: KeySource::None,
                has_settings_key,
                has_global_key,
                value: None,
            }
        }
    }

    fn is_enabled(resolved: &ResolvedKey, saved: &SavedSettings) -> bool {
        match resolved.source {
            KeySource::Settings => true,
            KeySource::Global => saved.global_enabled,
            KeySource::None => false,
        }
    }

    pub async fn response(&self, db: &Database) -> ModelStatsResponse {
        let saved = SavedSettings::load(db);
        let resolved = self.resolve_key();
        let enabled = Self::is_enabled(&resolved, &saved);
        let cache = self.cache.lock().await;
        ModelStatsResponse {
            enabled,
            key_source: resolved.source,
            has_settings_key: resolved.has_settings_key,
            has_global_key: resolved.has_global_key,
            tier: if enabled { cache.tier.clone() } else { None },
            fetched_at: if enabled { cache.fetched_at } else { None },
            next_refresh_at: if enabled { cache.next_refresh_at } else { None },
            refresh_interval: saved.refresh_interval,
            last_error: if enabled { cache.last_error.clone() } else { None },
            models: if enabled {
                cache.models.clone()
            } else {
                Vec::new()
            },
        }
    }

    fn persist_cache(&self, cache: &CachedData) {
        if let Ok(json) = serde_json::to_vec(cache) {
            let _ = write_private(&self.cache_path(), &json);
        }
    }

    pub async fn update_settings(
        &self,
        db: &Database,
        body: serde_json::Value,
    ) -> Result<(ModelStatsResponse, bool), ServerError> {
        let obj = body
            .as_object()
            .ok_or_else(|| ServerError::BadRequest("Expected a JSON object".into()))?;

        let mut saved = SavedSettings::load(db);

        if let Some(interval_val) = obj.get("refresh_interval") {
            let raw = interval_val
                .as_str()
                .ok_or_else(|| ServerError::BadRequest("refresh_interval must be a string".into()))?;
            saved.refresh_interval = RefreshInterval::parse(raw).ok_or_else(|| {
                ServerError::BadRequest(format!("Unsupported refresh_interval '{raw}'"))
            })?;
        }

        if let Some(enabled_val) = obj.get("enabled") {
            let flag = enabled_val
                .as_bool()
                .ok_or_else(|| ServerError::BadRequest("enabled must be a boolean".into()))?;
            saved.global_enabled = flag;
        }

        let mut key_changed = false;
        if let Some(key_val) = obj.get("api_key") {
            if key_val.is_null() {
                self.remove_settings_key()?;
                key_changed = true;
            } else {
                let raw = key_val
                    .as_str()
                    .ok_or_else(|| ServerError::BadRequest("api_key must be a string".into()))?;
                let trimmed = raw.trim();
                if trimmed.is_empty() {
                    self.remove_settings_key()?;
                    key_changed = true;
                } else {
                    if trimmed.len() > MAX_KEY_BYTES || trimmed.chars().any(char::is_control) {
                        return Err(ServerError::BadRequest("Invalid API key format".into()));
                    }
                    self.write_settings_key(trimmed)?;
                    key_changed = true;
                }
            }
        }

        saved.save(db)?;

        let resolved = self.resolve_key();
        let enabled = Self::is_enabled(&resolved, &saved);
        {
            let mut cache = self.cache.lock().await;
            if let Some(fetched_at) = cache.fetched_at {
                cache.next_refresh_at = saved.refresh_interval.delta().map(|d| fetched_at + d);
            }
            if key_changed {
                cache.last_error = None;
            }
            self.persist_cache(&cache);
        }

        let needs_initial_fetch = enabled && (key_changed || self.cache.lock().await.models.is_empty());
        let resp = self.response(db).await;
        Ok((resp, needs_initial_fetch))
    }

    pub async fn refresh_now(&self, db: &Database) -> Result<ModelStatsResponse, ServerError> {
        let saved = SavedSettings::load(db);
        let resolved = self.resolve_key();
        if !Self::is_enabled(&resolved, &saved) {
            return Err(ServerError::BadRequest(
                "Model stats are disabled or no API key is configured".into(),
            ));
        }
        let Some(api_key) = resolved.value else {
            return Err(ServerError::BadRequest("No API key is configured".into()));
        };

        self.run_fetch(&api_key, saved.refresh_interval).await;
        Ok(self.response(db).await)
    }

    pub async fn refresh_if_due(&self, db: &Database, now: DateTime<Utc>) -> Result<(), ServerError> {
        let saved = SavedSettings::load(db);
        let resolved = self.resolve_key();
        if !Self::is_enabled(&resolved, &saved) {
            return Ok(());
        }
        let Some(interval) = saved.refresh_interval.delta() else {
            return Ok(());
        };
        let due = {
            let cache = self.cache.lock().await;
            match (cache.fetched_at, cache.next_refresh_at) {
                (_, Some(next)) => now >= next,
                (Some(fetched), None) => now >= fetched + interval || fetched > now,
                (None, None) => true,
            }
        };
        if !due {
            return Ok(());
        }
        if let Some(api_key) = resolved.value {
            self.run_fetch(&api_key, saved.refresh_interval).await;
        }
        Ok(())
    }

    async fn run_fetch(&self, api_key: &str, interval: RefreshInterval) {
        let _guard = self.fetch_lock.lock().await;
        let client = match build_client() {
            Ok(c) => c,
            Err(err) => {
                let mut cache = self.cache.lock().await;
                cache.last_error = Some(err);
                self.persist_cache(&cache);
                return;
            }
        };

        let outcome = fetch_all_pages(&client, &self.base_url, api_key).await;
        let now = Utc::now();
        let mut cache = self.cache.lock().await;
        match outcome {
            FetchOutcome::Success { tier, models } => {
                cache.tier = Some(tier);
                cache.fetched_at = Some(now);
                cache.next_refresh_at = interval.delta().map(|d| now + d);
                cache.last_error = None;
                cache.models = models;
            }
            FetchOutcome::RateLimited {
                retry_after_secs,
                message,
            } => {
                cache.next_refresh_at = Some(now + TimeDelta::seconds(retry_after_secs as i64));
                cache.last_error = Some(message);
            }
            FetchOutcome::Error(message) => {
                cache.last_error = Some(message);
            }
        }
        self.persist_cache(&cache);
    }
}

/// Background refresh loop; a no-op under tests.
pub(crate) fn spawn_refresh(db: Arc<Database>) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        if cfg!(test) {
            return;
        }
        tokio::time::sleep(FIRST_DELAY).await;
        loop {
            if let Err(error) = ModelStatsService::shared().refresh_if_due(&db, Utc::now()).await {
                tracing::debug!(%error, "model stats refresh check failed");
            }
            tokio::time::sleep(BG_TICK).await;
        }
    })
}

async fn get_stats(State(state): State<AppState>) -> Json<ModelStatsResponse> {
    Json(ModelStatsService::shared().response(&state.db).await)
}

async fn put_settings(
    State(state): State<AppState>,
    Json(body): Json<serde_json::Value>,
) -> Result<Json<ModelStatsResponse>, ServerError> {
    let db = Arc::clone(&state.db);
    let (resp, should_refresh) = ModelStatsService::shared().update_settings(&db, body).await?;
    if should_refresh && !cfg!(test) {
        tokio::spawn(async move {
            let _ = ModelStatsService::shared().refresh_now(&db).await;
        });
    }
    Ok(Json(resp))
}

async fn post_refresh(State(state): State<AppState>) -> Result<Json<ModelStatsResponse>, ServerError> {
    let resp = ModelStatsService::shared().refresh_now(&state.db).await?;
    Ok(Json(resp))
}

pub(crate) fn router() -> Router<AppState> {
    Router::new()
        .route("/api/model-stats", get(get_stats))
        .route("/api/model-stats/settings", put(put_settings))
        .route("/api/model-stats/refresh", post(post_refresh))
}

#[cfg(test)]
#[path = "model_stats_tests.rs"]
mod tests;
