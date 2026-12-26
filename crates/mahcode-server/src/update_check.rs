//! Tell the user a newer release exists: at most one request a day to the
//! release source, carrying nothing about this machine or its user. Settings >
//! About shows the result and can turn the check off.

use std::sync::Arc;
use std::time::Duration;

use axum::extract::State;
use axum::routing::get;
use axum::{Json, Router};
use chrono::{DateTime, Utc};
use mahcode_core::release::{InstallKind, is_newer, latest_release_url, parse_version};
use serde::{Deserialize, Serialize};

use crate::AppState;
use crate::db::Database;
use crate::error::ServerError;

const PREF_KEY: &str = "update_check";
/// `0` or `false` disables the check whatever the saved setting says.
pub const UPDATE_CHECK_ENV: &str = "MAHCODE_UPDATE_CHECK";
const INTERVAL_HOURS: i64 = 24;
const FIRST_DELAY: Duration = Duration::from_secs(60);
const TICK: Duration = Duration::from_secs(3600);

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
struct Saved {
    enabled: bool,
    /// Last attempt, successful or not.
    checked_at: Option<DateTime<Utc>>,
    latest: Option<String>,
}

impl Default for Saved {
    fn default() -> Self {
        Self {
            enabled: true,
            checked_at: None,
            latest: None,
        }
    }
}

impl Saved {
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

    fn due(&self, now: DateTime<Utc>) -> bool {
        self.enabled
            && self.checked_at.is_none_or(|at| {
                // A clock set back must not stop the checks for good.
                (now - at).num_hours() >= INTERVAL_HOURS || at > now
            })
    }
}

/// What Settings > About shows.
#[derive(Debug, Serialize, PartialEq, Eq)]
pub struct UpdateStatus {
    pub enabled: bool,
    pub current: &'static str,
    /// The newer release, only when there is one and the check is on.
    pub available: Option<String>,
    /// Command that updates this installation.
    pub command: &'static str,
}

fn status(saved: &Saved, current: &'static str, kind: InstallKind) -> UpdateStatus {
    let available = saved
        .latest
        .as_deref()
        .filter(|latest| saved.enabled && is_newer(latest, current))
        .map(|latest| latest.trim_start_matches('v').to_string());
    UpdateStatus {
        enabled: saved.enabled,
        current,
        available,
        command: kind.update_command(),
    }
}

fn disabled_by_env(value: Option<&str>) -> bool {
    matches!(value.map(str::trim), Some("0" | "false" | "off"))
}

async fn fetch_latest(url: &str) -> Option<String> {
    let client = reqwest::Client::builder()
        .user_agent("mahcode")
        .timeout(Duration::from_secs(20))
        .build()
        .ok()?;
    let response = client.get(url).send().await.ok()?.error_for_status().ok()?;
    let body = response.bytes().await.ok()?;
    let tag = serde_json::from_slice::<serde_json::Value>(&body).ok()?["tag_name"]
        .as_str()?
        .to_string();
    parse_version(&tag).is_some().then_some(tag)
}

/// Ask once if a day has passed. The attempt is recorded first, so a failing
/// or restarting daemon does not ask again.
async fn check_if_due(db: &Database, url: &str, now: DateTime<Utc>) -> Result<(), ServerError> {
    let mut saved = Saved::load(db);
    if !saved.due(now) {
        return Ok(());
    }
    saved.checked_at = Some(now);
    saved.save(db)?;
    if let Some(latest) = fetch_latest(url).await {
        // The setting may have changed while waiting.
        let mut saved = Saved::load(db);
        saved.latest = Some(latest);
        saved.save(db)?;
    }
    Ok(())
}

/// Background loop; a no-op under tests or when disabled by environment.
pub(crate) fn spawn_update_check(db: Arc<Database>) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        if cfg!(test) || disabled_by_env(std::env::var(UPDATE_CHECK_ENV).ok().as_deref()) {
            return;
        }
        tokio::time::sleep(FIRST_DELAY).await;
        loop {
            if let Err(error) = check_if_due(&db, &latest_release_url(), Utc::now()).await {
                tracing::debug!(%error, "update check failed");
            }
            tokio::time::sleep(TICK).await;
        }
    })
}

async fn get_status(State(state): State<AppState>) -> Json<UpdateStatus> {
    Json(status(
        &Saved::load(&state.db),
        mahcode_core::VERSION,
        InstallKind::current(),
    ))
}

#[derive(Deserialize)]
struct Settings {
    enabled: bool,
}

async fn put_settings(
    State(state): State<AppState>,
    Json(settings): Json<Settings>,
) -> Result<Json<UpdateStatus>, ServerError> {
    let mut saved = Saved::load(&state.db);
    saved.enabled = settings.enabled;
    saved.save(&state.db)?;
    Ok(get_status(State(state)).await)
}

/// Routes for `/api/updates`.
pub(crate) fn update_routes() -> Router<AppState> {
    Router::new().route("/api/updates", get(get_status).put(put_settings))
}

#[cfg(test)]
#[path = "update_check_tests.rs"]
mod tests;
