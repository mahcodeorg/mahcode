//! Settings for nightly memory self-reflection, persisted in `app_preferences`.

use chrono::{DateTime, Duration, FixedOffset, NaiveTime, TimeZone, Utc};
use serde::{Deserialize, Serialize};
use tracing::warn;

use crate::db::Database;
use crate::error::ServerError;

/// Key in `app_preferences` storing [`ReflectionSettings`] as JSON.
pub const REFLECTION_SETTINGS_KEY: &str = "memory.reflection";

/// Minimum allowed idle time before a session is eligible for reflection.
pub const MIN_IDLE_MINUTES: u32 = 5;
/// Maximum allowed idle time (7 days).
pub const MAX_IDLE_MINUTES: u32 = 10_080;
/// Minimum sessions per reflection run.
pub const MIN_SESSIONS_PER_RUN: u32 = 1;
/// Maximum sessions per reflection run.
pub const MAX_SESSIONS_PER_RUN: u32 = 500;

/// User-configurable settings for long-term memory reflection.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ReflectionSettings {
    pub enabled: bool,
    pub model: Option<String>,
    pub run_at: String,
    pub min_idle_minutes: u32,
    pub max_sessions_per_run: u32,
    pub expose_to_agents: bool,
}

impl Default for ReflectionSettings {
    fn default() -> Self {
        Self {
            enabled: false,
            model: None,
            run_at: "03:00".to_string(),
            min_idle_minutes: 60,
            max_sessions_per_run: 50,
            expose_to_agents: true,
        }
    }
}

pub(crate) fn parse_hh_mm(raw: &str) -> Result<(u32, u32), ServerError> {
    let bytes = raw.as_bytes();
    if bytes.len() != 5 || bytes[2] != b':' {
        return Err(ServerError::BadRequest(format!(
            "run_at must be in HH:MM format, got: {raw}"
        )));
    }
    let hour: u32 = raw[0..2]
        .parse()
        .map_err(|_| ServerError::BadRequest(format!("invalid hour in run_at: {raw}")))?;
    let minute: u32 = raw[3..5]
        .parse()
        .map_err(|_| ServerError::BadRequest(format!("invalid minute in run_at: {raw}")))?;
    if hour >= 24 || minute >= 60 {
        return Err(ServerError::BadRequest(format!(
            "run_at out of range (00:00..=23:59): {raw}"
        )));
    }
    Ok((hour, minute))
}

impl ReflectionSettings {
    /// Load settings from `app_preferences`, returning defaults if missing or corrupt.
    pub fn load(db: &Database) -> Self {
        match db.get_preference(REFLECTION_SETTINGS_KEY) {
            Ok(Some(raw)) => match serde_json::from_str::<Self>(&raw) {
                Ok(settings) => settings,
                Err(err) => {
                    warn!(%err, "corrupt reflection settings JSON; using defaults");
                    Self::default()
                }
            },
            Ok(None) => Self::default(),
            Err(err) => {
                warn!(%err, "failed to read reflection settings; using defaults");
                Self::default()
            }
        }
    }

    /// Validate and persist settings into `app_preferences`.
    pub fn save(&self, db: &Database) -> Result<(), ServerError> {
        self.validate()?;
        let json = serde_json::to_string(self)?;
        db.set_preference(REFLECTION_SETTINGS_KEY, &json)
    }

    /// Validate `run_at`, bounds, and model presence when enabled.
    pub fn validate(&self) -> Result<(), ServerError> {
        parse_hh_mm(&self.run_at)?;
        if !(MIN_IDLE_MINUTES..=MAX_IDLE_MINUTES).contains(&self.min_idle_minutes) {
            return Err(ServerError::BadRequest(format!(
                "min_idle_minutes must be between {MIN_IDLE_MINUTES} and {MAX_IDLE_MINUTES}"
            )));
        }
        if !(MIN_SESSIONS_PER_RUN..=MAX_SESSIONS_PER_RUN).contains(&self.max_sessions_per_run) {
            return Err(ServerError::BadRequest(format!(
                "max_sessions_per_run must be between {MIN_SESSIONS_PER_RUN} and {MAX_SESSIONS_PER_RUN}"
            )));
        }
        if self.enabled {
            let has_model = self
                .model
                .as_deref()
                .is_some_and(|m| !m.trim().is_empty());
            if !has_model {
                return Err(ServerError::BadRequest(
                    "model must be non-empty when reflection is enabled".into(),
                ));
            }
        }
        Ok(())
    }

    /// Compute the next daily occurrence of `run_at` strictly after `now`
    /// in the given local `offset`, returning the instant in UTC.
    pub fn next_run_after(
        &self,
        now: DateTime<Utc>,
        offset: FixedOffset,
    ) -> Result<DateTime<Utc>, ServerError> {
        let (hour, minute) = parse_hh_mm(&self.run_at)?;
        let target_time = NaiveTime::from_hms_opt(hour, minute, 0).ok_or_else(|| {
            ServerError::BadRequest(format!("invalid time in run_at: {}", self.run_at))
        })?;
        let local_now = now.with_timezone(&offset);
        let today_naive = local_now.date_naive().and_time(target_time);
        let today_utc = offset
            .from_local_datetime(&today_naive)
            .single()
            .ok_or_else(|| ServerError::BadRequest("ambiguous local time".into()))?
            .with_timezone(&Utc);
        if today_utc > now {
            return Ok(today_utc);
        }
        let tomorrow_naive = (local_now.date_naive() + Duration::days(1)).and_time(target_time);
        let tomorrow_utc = offset
            .from_local_datetime(&tomorrow_naive)
            .single()
            .ok_or_else(|| ServerError::BadRequest("ambiguous local time".into()))?
            .with_timezone(&Utc);
        Ok(tomorrow_utc)
    }
}
