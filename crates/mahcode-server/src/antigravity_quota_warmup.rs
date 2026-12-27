//! Background weekly quota warm-up for Antigravity.
//!
//! A weekly quota reset only starts the next cycle when the account sends a
//! request in that quota pool. When enabled, this scheduler watches the weekly
//! reset timestamps reported by the Antigravity quota snapshot, retains pending
//! targets across refreshes/restarts (so a reset clearing `reset_time` cannot
//! drop the run), matches each resetting pool to a compatible Antigravity
//! model, and sends one tiny prompt through the `agy` CLI one minute past each
//! reset. Off by default; persisted in `app_preferences`.

use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::process::Stdio;
use std::time::Duration as StdDuration;

use chrono::{DateTime, Duration, SecondsFormat, Utc};
use serde::{Deserialize, Serialize};
use tokio::sync::Notify;
use tokio::task::JoinHandle;
use tracing::{info, warn};

use crate::AppState;
use crate::antigravity_discovery::find_agy_binary;
use crate::antigravity_quota::QuotaSnapshot;
use crate::db::Database;
use crate::dispatch_external::ExternalEngineKind;
use crate::error::ServerError;
use crate::external_turn::engine_model_args;

/// Key in `app_preferences` storing [`QuotaWarmupSettings`] as JSON.
pub const QUOTA_WARMUP_SETTINGS_KEY: &str = "antigravity.quota_warmup";

/// Key in `app_preferences` storing the JSON array of weekly reset keys that
/// were already warmed.
pub const QUOTA_WARMUP_FIRED_KEYS_KEY: &str = "antigravity.quota_warmup.fired_keys";

/// Key in `app_preferences` storing pending weekly reset targets so a reset
/// clearing `reset_time` (or a daemon restart during the catch-up window) does
/// not drop a scheduled warm-up.
pub const QUOTA_WARMUP_PENDING_TARGETS_KEY: &str = "antigravity.quota_warmup.pending_targets";

/// Prompt sent to the Antigravity CLI to start a fresh quota cycle.
pub const WARMUP_PROMPT: &str = "Respond with ok and nothing else.";

/// Delay after the weekly reset before the warm-up prompt is sent.
pub const WARMUP_DELAY: Duration = Duration::minutes(1);

/// How late after the scheduled warm-up time a missed run may still fire.
pub const CATCHUP_WINDOW: Duration = Duration::minutes(15);

/// Maximum warm-up attempts for a single reset inside the catch-up window.
pub const MAX_WARMUP_ATTEMPTS: u32 = 3;

/// Backoff before retrying a failed warm-up attempt.
pub const RETRY_BACKOFF: Duration = Duration::minutes(2);

/// Minimum sleep between scheduler ticks.
const MIN_SLEEP: StdDuration = StdDuration::from_secs(1);
/// Retry cadence when the quota snapshot is unavailable (e.g. cold startup).
const UNAVAILABLE_RETRY_INTERVAL: StdDuration = StdDuration::from_secs(60);
/// Maximum sleep between scheduler ticks; also the normal refresh cadence.
const REFRESH_INTERVAL: StdDuration = StdDuration::from_secs(600);
/// Hard timeout for the warm-up `agy` invocation.
const WARMUP_TIMEOUT: StdDuration = StdDuration::from_secs(120);
/// Max chars of stderr/stdout included in a warm-up failure message.
const MAX_ERROR_DETAIL_CHARS: usize = 400;

static WAKE: Notify = Notify::const_new();

/// Wake the quota warm-up scheduler immediately (e.g. after settings change).
pub fn wake_quota_warmup_scheduler() {
    WAKE.notify_one();
}

/// Normalize an optional model string: trim whitespace, drop empty strings, and
/// lowercase an `antigravity/` or `agy/` prefix while preserving the slug.
pub fn normalize_warmup_model(raw: Option<&str>) -> Option<String> {
    let trimmed = raw?.trim();
    if trimmed.is_empty() {
        return None;
    }
    if let Some((prefix, rest)) = trimmed.split_once('/') {
        let lower_prefix = prefix.to_ascii_lowercase();
        if lower_prefix == "antigravity" || lower_prefix == "agy" {
            return Some(format!("{lower_prefix}/{}", rest.trim()));
        }
    }
    Some(trimmed.to_string())
}

/// Strip a recognized `antigravity/` or `agy/` prefix (case-insensitive).
fn strip_antigravity_prefix(model: &str) -> Option<&str> {
    let (prefix, rest) = model.split_once('/')?;
    if prefix.eq_ignore_ascii_case("antigravity") || prefix.eq_ignore_ascii_case("agy") {
        Some(rest.trim())
    } else {
        None
    }
}

/// User-configurable settings for the Antigravity weekly quota warm-up.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct QuotaWarmupSettings {
    pub enabled: bool,
    /// Antigravity model id (`antigravity/...`); `None` uses the CLI default.
    pub model: Option<String>,
}

impl QuotaWarmupSettings {
    /// Return a copy with `model` trimmed, empty turned to `None`, and any
    /// Antigravity provider prefix lowercased.
    pub fn normalized(&self) -> Self {
        Self {
            enabled: self.enabled,
            model: normalize_warmup_model(self.model.as_deref()),
        }
    }

    /// Load settings from `app_preferences`, returning defaults if missing or corrupt.
    pub fn load(db: &Database) -> Self {
        match db.get_preference(QUOTA_WARMUP_SETTINGS_KEY) {
            Ok(Some(raw)) => match serde_json::from_str::<Self>(&raw) {
                Ok(settings) => settings.normalized(),
                Err(err) => {
                    warn!(%err, "corrupt quota warm-up settings JSON; using defaults");
                    Self::default()
                }
            },
            Ok(None) => Self::default(),
            Err(err) => {
                warn!(%err, "failed to read quota warm-up settings; using defaults");
                Self::default()
            }
        }
    }

    /// Normalize, validate, and persist settings into `app_preferences`.
    pub fn save(&self, db: &Database) -> Result<Self, ServerError> {
        let normalized = self.normalized();
        normalized.validate()?;
        let json = serde_json::to_string(&normalized)?;
        db.set_preference(QUOTA_WARMUP_SETTINGS_KEY, &json)?;
        Ok(normalized)
    }

    /// Validate that a configured model names a non-empty Antigravity model.
    pub fn validate(&self) -> Result<(), ServerError> {
        let Some(model) = self.model.as_deref().map(str::trim).filter(|m| !m.is_empty()) else {
            return Ok(());
        };
        match strip_antigravity_prefix(model) {
            Some(slug) if !slug.is_empty() => Ok(()),
            _ => Err(ServerError::BadRequest(format!(
                "warm-up model must be an Antigravity model (antigravity/<model>), got: {model}"
            ))),
        }
    }
}

/// Independent weekly quota pool reported by Antigravity.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QuotaPool {
    /// First-party Gemini models (`gemini-weekly` / "Gemini Models").
    Gemini,
    /// Third-party Claude and GPT models (`3p-weekly` / "Claude and GPT models").
    ThirdParty,
    /// Any future or unrecognized quota pool.
    Other,
}

/// Classify a quota bucket into its [`QuotaPool`].
pub fn bucket_pool(bucket_id: &str, group_name: &str) -> QuotaPool {
    let id = bucket_id.to_ascii_lowercase();
    let group = group_name.to_ascii_lowercase();
    if id.starts_with("3p") || group.contains("claude") || group.contains("gpt") {
        QuotaPool::ThirdParty
    } else if id.starts_with("gemini") || group.contains("gemini") {
        QuotaPool::Gemini
    } else {
        QuotaPool::Other
    }
}

/// Classify an Antigravity model id into the [`QuotaPool`] it consumes.
pub fn model_pool(model_id: &str) -> QuotaPool {
    let slug = strip_antigravity_prefix(model_id)
        .unwrap_or(model_id)
        .to_ascii_lowercase();
    if slug.contains("claude") || slug.contains("gpt") {
        QuotaPool::ThirdParty
    } else if slug.is_empty() || slug == "default" || slug.starts_with("gemini") {
        QuotaPool::Gemini
    } else {
        QuotaPool::Other
    }
}

fn is_default_model_id(model_id: &str) -> bool {
    strip_antigravity_prefix(model_id)
        .is_some_and(|slug| slug.is_empty() || slug.eq_ignore_ascii_case("default"))
}

/// Pick the lowest-cost discovered Antigravity model belonging to `pool`.
fn pick_discovered_model_for_pool(pool: QuotaPool, available_models: &[String]) -> Option<String> {
    let mut candidates: Vec<&str> = available_models
        .iter()
        .map(String::as_str)
        .filter(|id| strip_antigravity_prefix(id).is_some_and(|s| !s.is_empty() && !s.eq_ignore_ascii_case("default")))
        .filter(|id| model_pool(id) == pool)
        .collect();
    if candidates.is_empty() {
        return None;
    }
    candidates.sort_by_key(|id| {
        let slug = strip_antigravity_prefix(id)
            .unwrap_or(id)
            .to_ascii_lowercase();
        let family_rank = match pool {
            QuotaPool::ThirdParty => {
                if slug.contains("haiku") || slug.contains("mini") {
                    0
                } else if slug.contains("sonnet") || slug.contains("gpt") {
                    1
                } else {
                    2
                }
            }
            QuotaPool::Gemini => {
                if slug.contains("flash") || slug.contains("hydrogen") {
                    0
                } else if slug.contains("carbon") || slug.contains("neon") {
                    1
                } else {
                    2
                }
            }
            QuotaPool::Other => 0,
        };
        let effort_rank = if slug.ends_with("-low") || slug.ends_with(":low") {
            0
        } else if slug.ends_with("-medium") || slug.ends_with(":medium") {
            1
        } else if slug.ends_with("-high") || slug.ends_with(":high") {
            2
        } else if slug.ends_with("-xhigh") || slug.ends_with(":xhigh") {
            3
        } else {
            1
        };
        (family_rank, effort_rank, slug)
    });
    candidates.first().map(|id| (*id).to_string())
}

/// Choose the Antigravity model to run for `target`.
///
/// Returns `Some(None)` to use the `agy` CLI default (Gemini pool),
/// `Some(Some(model_id))` to pass `--model`, or `None` when the resetting pool
/// cannot be warmed because no compatible model is available.
pub fn resolve_warmup_model(
    target: &WarmupTarget,
    configured_model: Option<&str>,
    available_models: &[String],
) -> Option<Option<String>> {
    let pool = bucket_pool(&target.bucket_id, &target.group_name);
    let explicit = configured_model
        .and_then(|m| normalize_warmup_model(Some(m)))
        .filter(|m| !is_default_model_id(m));

    if let Some(model) = explicit {
        let m_pool = model_pool(&model);
        if m_pool == pool || pool == QuotaPool::Other || m_pool == QuotaPool::Other {
            return Some(Some(model));
        }
    }

    match pool {
        QuotaPool::Gemini | QuotaPool::Other => Some(None),
        QuotaPool::ThirdParty => pick_discovered_model_for_pool(QuotaPool::ThirdParty, available_models)
            .map(Some),
    }
}

/// One weekly reset the scheduler should warm up.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WarmupTarget {
    /// Bucket id from the quota snapshot (e.g. `gemini-weekly`, `3p-weekly`).
    #[serde(default)]
    pub bucket_id: String,
    /// Quota group name (e.g. `Gemini Models`, `Claude and GPT models`).
    #[serde(default)]
    pub group_name: String,
    /// Canonical dedup key (`<bucket_id>@<fire_at RFC3339 UTC>`).
    pub reset_key: String,
    /// Instant one minute past the reset when the warm-up should fire.
    pub fire_at: DateTime<Utc>,
}

fn parse_reset_time(raw: &str) -> Option<DateTime<Utc>> {
    DateTime::parse_from_rfc3339(raw)
        .ok()
        .map(|dt| dt.with_timezone(&Utc))
}

fn make_reset_key(bucket_id: &str, fire_at: DateTime<Utc>) -> String {
    let ts = fire_at.to_rfc3339_opts(SecondsFormat::Secs, true);
    if bucket_id.is_empty() {
        ts
    } else {
        format!("{bucket_id}@{ts}")
    }
}

/// Weekly reset targets from a quota snapshot, deduplicated and sorted.
///
/// Only buckets with `window == "weekly"` and a parseable `reset_time` count;
/// the 5-hour buckets are ignored and missing timestamps are skipped.
pub fn weekly_reset_targets(snapshot: &QuotaSnapshot) -> Vec<WarmupTarget> {
    let mut targets: Vec<WarmupTarget> = Vec::new();
    for group in &snapshot.groups {
        for bucket in &group.buckets {
            if !bucket.window.eq_ignore_ascii_case("weekly") {
                continue;
            }
            let Some(reset) = bucket.reset_time.as_deref().and_then(parse_reset_time) else {
                continue;
            };
            let fire_at = reset + WARMUP_DELAY;
            let reset_key = make_reset_key(&bucket.bucket_id, fire_at);
            if !targets.iter().any(|target| target.reset_key == reset_key) {
                targets.push(WarmupTarget {
                    bucket_id: bucket.bucket_id.clone(),
                    group_name: group.display_name.clone(),
                    reset_key,
                    fire_at,
                });
            }
        }
    }
    targets.sort_by(|a, b| a.fire_at.cmp(&b.fire_at).then_with(|| a.bucket_id.cmp(&b.bucket_id)));
    targets
}

/// Merge previously tracked weekly targets with a newly fetched quota snapshot.
///
/// Retains non-expired, un-fired targets when `snapshot` is unavailable or when
/// a bucket's `reset_time` cleared after resetting to 100%, while dropping old
/// targets whose bucket already started a new future weekly cycle.
pub fn merge_targets(
    existing: &[WarmupTarget],
    snapshot: &QuotaSnapshot,
    now: DateTime<Utc>,
    fired_keys: &HashSet<String>,
) -> Vec<WarmupTarget> {
    let fresh = if snapshot.available {
        weekly_reset_targets(snapshot)
    } else {
        Vec::new()
    };

    let mut merged: Vec<WarmupTarget> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();

    for old in existing {
        if fired_keys.contains(&old.reset_key) || now > old.fire_at + CATCHUP_WINDOW {
            continue;
        }
        // If this bucket already has a newer future weekly reset, the next cycle
        // has already been started (e.g. by a manual prompt) — no warm-up needed.
        let already_restarted = snapshot.available
            && !old.bucket_id.is_empty()
            && fresh
                .iter()
                .any(|f| f.bucket_id == old.bucket_id && f.fire_at > old.fire_at + CATCHUP_WINDOW);
        if already_restarted {
            continue;
        }
        if seen.insert(old.reset_key.clone()) {
            merged.push(old.clone());
        }
    }

    for target in fresh {
        if fired_keys.contains(&target.reset_key) || now > target.fire_at + CATCHUP_WINDOW {
            continue;
        }
        if seen.insert(target.reset_key.clone()) {
            merged.push(target);
        }
    }

    merged.sort_by(|a, b| a.fire_at.cmp(&b.fire_at).then_with(|| a.bucket_id.cmp(&b.bucket_id)));
    merged
}

/// Per-reset retry backoff state held in memory across ticks.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct RetryState {
    pub attempts: u32,
    pub next_try_at: DateTime<Utc>,
}

/// Return the target that is due at `now`, respecting fired keys and retry backoff.
pub(crate) fn due_target_with_retries(
    targets: &[WarmupTarget],
    now: DateTime<Utc>,
    fired_keys: &HashSet<String>,
    retries: &HashMap<String, RetryState>,
) -> Option<WarmupTarget> {
    targets
        .iter()
        .find(|target| {
            if fired_keys.contains(&target.reset_key)
                || now < target.fire_at
                || now > target.fire_at + CATCHUP_WINDOW
            {
                return false;
            }
            retries
                .get(&target.reset_key)
                .is_none_or(|state| now >= state.next_try_at)
        })
        .cloned()
}

/// Return the target that is due at `now`, if any.
///
/// A target is due when `fire_at <= now <= fire_at + CATCHUP_WINDOW` and its
/// reset key is not in `fired_keys`.
pub fn due_target(
    targets: &[WarmupTarget],
    now: DateTime<Utc>,
    fired_keys: &[String],
) -> Option<WarmupTarget> {
    let fired_set: HashSet<String> = fired_keys.iter().cloned().collect();
    due_target_with_retries(targets, now, &fired_set, &HashMap::new())
}

/// Weekly reset keys that were already warmed.
pub fn load_fired_keys(db: &Database) -> Vec<String> {
    db.get_preference(QUOTA_WARMUP_FIRED_KEYS_KEY)
        .ok()
        .flatten()
        .and_then(|raw| serde_json::from_str::<Vec<String>>(&raw).ok())
        .unwrap_or_default()
}

fn record_fired_key(db: &Database, reset_key: &str) -> Result<(), ServerError> {
    let mut keys = load_fired_keys(db);
    if !keys.iter().any(|key| key == reset_key) {
        keys.push(reset_key.to_string());
    }
    // Keep the list bounded: weeks of resets are not useful history.
    const MAX_FIRED_KEYS: usize = 16;
    if keys.len() > MAX_FIRED_KEYS {
        let excess = keys.len() - MAX_FIRED_KEYS;
        keys.drain(0..excess);
    }
    let json = serde_json::to_string(&keys)?;
    db.set_preference(QUOTA_WARMUP_FIRED_KEYS_KEY, &json)
}

/// Pending weekly reset targets persisted across restarts.
pub fn load_pending_targets(db: &Database) -> Vec<WarmupTarget> {
    db.get_preference(QUOTA_WARMUP_PENDING_TARGETS_KEY)
        .ok()
        .flatten()
        .and_then(|raw| serde_json::from_str::<Vec<WarmupTarget>>(&raw).ok())
        .unwrap_or_default()
}

fn save_pending_targets(db: &Database, targets: &[WarmupTarget]) -> Result<(), ServerError> {
    let json = serde_json::to_string(targets)?;
    db.set_preference(QUOTA_WARMUP_PENDING_TARGETS_KEY, &json)
}

/// Arguments passed to `agy` for the warm-up prompt.
pub fn warmup_args(model: Option<&str>) -> Vec<String> {
    let normalized = normalize_warmup_model(model);
    let mut args = vec!["--dangerously-skip-permissions".to_string()];
    args.extend(engine_model_args(
        ExternalEngineKind::Antigravity,
        normalized.as_deref(),
    ));
    args.push("-p".to_string());
    args.push(WARMUP_PROMPT.to_string());
    args
}

fn truncate_detail(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.chars().count() <= MAX_ERROR_DETAIL_CHARS {
        return trimmed.to_string();
    }
    let mut out: String = trimmed.chars().take(MAX_ERROR_DETAIL_CHARS).collect();
    out.push('…');
    out
}

/// Run the warm-up prompt through a specific `agy` binary and model.
pub(crate) async fn run_warmup_with_bin(
    bin: &Path,
    model: Option<&str>,
) -> Result<(), String> {
    if !crate::antigravity_discovery::is_antigravity_signed_in(bin).await {
        return Err("Antigravity is not signed in".into());
    }
    let workdir = std::env::home_dir().unwrap_or_else(std::env::temp_dir);
    let mut cmd = crate::cli_command::command_for(bin);
    cmd.current_dir(workdir);
    cmd.args(warmup_args(model));
    cmd.stdin(Stdio::null());
    cmd.stdout(Stdio::piped());
    cmd.stderr(Stdio::piped());
    cmd.kill_on_drop(true);
    match tokio::time::timeout(WARMUP_TIMEOUT, crate::child_tree::output(&mut cmd)).await {
        Ok(Ok(output)) if output.status.success() => Ok(()),
        Ok(Ok(output)) => {
            let stderr = truncate_detail(&String::from_utf8_lossy(&output.stderr));
            let stdout = truncate_detail(&String::from_utf8_lossy(&output.stdout));
            let detail = if !stderr.is_empty() { stderr } else { stdout };
            if detail.is_empty() {
                Err(format!("agy exited with status {}", output.status))
            } else {
                Err(format!("agy exited with status {}: {detail}", output.status))
            }
        }
        Ok(Err(err)) => Err(format!("failed to run agy: {err}")),
        Err(_) => Err(format!(
            "agy timed out after {}s",
            WARMUP_TIMEOUT.as_secs()
        )),
    }
}

/// Send the warm-up prompt using the installed `agy` binary.
pub(crate) async fn run_warmup(model: Option<&str>) -> Result<(), String> {
    let Some(bin) = find_agy_binary() else {
        return Err("agy CLI binary not found".into());
    };
    run_warmup_with_bin(&bin, model).await
}

/// Compute the next sleep duration for an enabled scheduler.
pub(crate) fn next_sleep_with_retries(
    targets: &[WarmupTarget],
    now: DateTime<Utc>,
    fired_keys: &HashSet<String>,
    retries: &HashMap<String, RetryState>,
    max_sleep: StdDuration,
) -> StdDuration {
    let until_next_fire = targets
        .iter()
        .filter(|target| !fired_keys.contains(&target.reset_key))
        .filter_map(|target| {
            if now > target.fire_at + CATCHUP_WINDOW {
                return None;
            }
            let effective_at = retries
                .get(&target.reset_key)
                .map_or(target.fire_at, |retry| retry.next_try_at.max(target.fire_at));
            if effective_at > target.fire_at + CATCHUP_WINDOW {
                return None;
            }
            if now >= effective_at {
                Some(StdDuration::ZERO)
            } else {
                (effective_at - now).to_std().ok()
            }
        })
        .min();
    match until_next_fire {
        Some(wait) => wait.clamp(MIN_SLEEP, max_sleep),
        None => max_sleep,
    }
}

/// Compute the next sleep duration for an enabled scheduler (without retry state).
#[cfg(test)]
fn next_sleep(targets: &[WarmupTarget], now: DateTime<Utc>, fired_keys: &[String]) -> StdDuration {
    let fired_set: HashSet<String> = fired_keys.iter().cloned().collect();
    next_sleep_with_retries(targets, now, &fired_set, &HashMap::new(), REFRESH_INTERVAL)
}

/// Mutable state owned by the quota warm-up scheduler loop.
pub(crate) struct SchedulerState {
    pub targets: Vec<WarmupTarget>,
    pub last_refresh: Option<DateTime<Utc>>,
    pub last_snapshot_available: bool,
    pub in_memory_fired: HashSet<String>,
    pub retries: HashMap<String, RetryState>,
}

impl SchedulerState {
    pub fn load(db: &Database) -> Self {
        Self {
            targets: load_pending_targets(db),
            last_refresh: None,
            last_snapshot_available: true,
            in_memory_fired: load_fired_keys(db).into_iter().collect(),
            retries: HashMap::new(),
        }
    }

    pub fn needs_refresh(&self, now: DateTime<Utc>) -> bool {
        let cadence = if self.last_snapshot_available {
            REFRESH_INTERVAL
        } else {
            UNAVAILABLE_RETRY_INTERVAL
        };
        let delta = chrono::TimeDelta::from_std(cadence).unwrap_or_default();
        self.last_refresh
            .is_none_or(|at| now.signed_duration_since(at) >= delta)
    }

    pub fn apply_snapshot(&mut self, db: &Database, snapshot: &QuotaSnapshot, now: DateTime<Utc>) {
        let fired = self.combined_fired_keys(db);
        let merged = merge_targets(&self.targets, snapshot, now, &fired);
        let changed = merged != self.targets;
        self.targets = merged;
        self.last_refresh = Some(now);
        self.last_snapshot_available = snapshot.available;
        self.retries.retain(|k, _| self.targets.iter().any(|t| &t.reset_key == k));
        if changed {
            if let Err(err) = save_pending_targets(db, &self.targets) {
                warn!(%err, "failed to persist pending quota warm-up targets");
            }
        }
    }

    pub fn combined_fired_keys(&self, db: &Database) -> HashSet<String> {
        let mut fired = self.in_memory_fired.clone();
        fired.extend(load_fired_keys(db));
        fired
    }

    pub fn mark_fired(&mut self, db: &Database, reset_key: &str) {
        self.in_memory_fired.insert(reset_key.to_string());
        self.retries.remove(reset_key);
        self.targets.retain(|t| t.reset_key != reset_key);
        if let Err(err) = record_fired_key(db, reset_key) {
            warn!(%err, "failed to record quota warm-up run");
        }
        if let Err(err) = save_pending_targets(db, &self.targets) {
            warn!(%err, "failed to update pending quota warm-up targets");
        }
    }

    /// Record a failed warm-up attempt. Returns `true` if retries are exhausted
    /// and the reset key was marked done.
    pub fn record_failure(&mut self, db: &Database, target: &WarmupTarget, now: DateTime<Utc>) -> bool {
        let attempts = self
            .retries
            .get(&target.reset_key)
            .map_or(0, |s| s.attempts)
            + 1;
        let next_try_at = now + RETRY_BACKOFF;
        if attempts >= MAX_WARMUP_ATTEMPTS || next_try_at > target.fire_at + CATCHUP_WINDOW {
            self.mark_fired(db, &target.reset_key);
            true
        } else {
            self.retries.insert(
                target.reset_key.clone(),
                RetryState {
                    attempts,
                    next_try_at,
                },
            );
            false
        }
    }

    pub fn reset_disabled(&mut self) {
        self.targets.clear();
        self.last_refresh = None;
        self.last_snapshot_available = true;
        self.retries.clear();
    }

    pub fn next_sleep(&self, db: &Database, now: DateTime<Utc>) -> StdDuration {
        let fired = self.combined_fired_keys(db);
        let max_sleep = if self.last_snapshot_available {
            REFRESH_INTERVAL
        } else {
            UNAVAILABLE_RETRY_INTERVAL
        };
        next_sleep_with_retries(&self.targets, now, &fired, &self.retries, max_sleep)
    }
}

fn available_antigravity_models(state: &AppState) -> Vec<String> {
    let mut ids: Vec<String> = state
        .discovered_models
        .read()
        .map(|map| map.keys().cloned().collect())
        .unwrap_or_default();
    ids.extend(state.models.keys().cloned());
    ids
}

/// Spawn the background quota warm-up scheduler; abort the handle on shutdown.
pub fn spawn_quota_warmup_scheduler(state: AppState) -> JoinHandle<()> {
    tokio::spawn(async move {
        let mut sched = SchedulerState::load(&state.db);

        loop {
            let now = Utc::now();
            let settings = QuotaWarmupSettings::load(&state.db);
            let sleep_for = if !settings.enabled {
                sched.reset_disabled();
                REFRESH_INTERVAL
            } else {
                if sched.needs_refresh(now) {
                    let snapshot = state.antigravity_quota.get().await;
                    sched.apply_snapshot(&state.db, &snapshot, now);
                }
                let fired = sched.combined_fired_keys(&state.db);
                match due_target_with_retries(&sched.targets, now, &fired, &sched.retries) {
                    Some(target) => {
                        let available = available_antigravity_models(&state);
                        match resolve_warmup_model(&target, settings.model.as_deref(), &available) {
                            Some(model) => {
                                info!(
                                    reset = %target.reset_key,
                                    group = %target.group_name,
                                    model = model.as_deref().unwrap_or("default"),
                                    "sending Antigravity weekly quota warm-up prompt"
                                );
                                match run_warmup(model.as_deref()).await {
                                    Ok(()) => {
                                        info!(
                                            reset = %target.reset_key,
                                            group = %target.group_name,
                                            "Antigravity quota warm-up prompt completed"
                                        );
                                        sched.mark_fired(&state.db, &target.reset_key);
                                        sched.last_refresh = None;
                                    }
                                    Err(err) => {
                                        let exhausted = sched.record_failure(&state.db, &target, Utc::now());
                                        if exhausted {
                                            warn!(
                                                %err,
                                                reset = %target.reset_key,
                                                group = %target.group_name,
                                                "Antigravity quota warm-up prompt failed; giving up for this reset"
                                            );
                                        } else {
                                            warn!(
                                                %err,
                                                reset = %target.reset_key,
                                                group = %target.group_name,
                                                retry_in_secs = RETRY_BACKOFF.num_seconds(),
                                                "Antigravity quota warm-up prompt failed; will retry"
                                            );
                                        }
                                    }
                                }
                            }
                            None => {
                                warn!(
                                    reset = %target.reset_key,
                                    group = %target.group_name,
                                    "no Antigravity model available for resetting quota group; skipping warm-up"
                                );
                                sched.mark_fired(&state.db, &target.reset_key);
                            }
                        }
                        sched.next_sleep(&state.db, Utc::now())
                    }
                    None => sched.next_sleep(&state.db, now),
                }
            };

            tokio::select! {
                () = tokio::time::sleep(sleep_for) => {}
                () = WAKE.notified() => {}
            }
        }
    })
}

#[cfg(test)]
#[path = "antigravity_quota_warmup_tests.rs"]
mod tests;
