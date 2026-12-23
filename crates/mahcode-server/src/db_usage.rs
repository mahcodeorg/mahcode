//! Persistence for provider quota usage history (`usage_samples`, E9 Q2).

use std::sync::atomic::{AtomicI64, Ordering};

use chrono::{DateTime, SecondsFormat, TimeDelta, Utc};
use rusqlite::{Connection, OptionalExtension, params};

use crate::db::Database;
use crate::error::ServerError;
use crate::usage_overview::{ProviderUsage, UsageHistoryPoint, UsageProviderId, UsageStatus};

const USAGE_SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS usage_samples (
    provider TEXT NOT NULL,
    grp TEXT NOT NULL,
    window_id TEXT NOT NULL,
    used_fraction REAL NOT NULL,
    resets_at TEXT,
    sampled_at TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_usage_samples_lookup
    ON usage_samples (provider, window_id, sampled_at);
CREATE INDEX IF NOT EXISTS idx_usage_samples_time
    ON usage_samples (sampled_at);
";

const DEDUPE_WINDOW: TimeDelta = TimeDelta::minutes(5);
const DEDUPE_EPSILON: f64 = 0.0005;
const PRUNE_INTERVAL_SECS: i64 = 3600;
const RETENTION_DAYS: i64 = 30;

static LAST_PRUNE_EPOCH: AtomicI64 = AtomicI64::new(0);

/// Idempotent schema migration for `usage_samples`.
pub(crate) fn migrate_usage(conn: &Connection) -> Result<(), ServerError> {
    conn.execute_batch(USAGE_SCHEMA)
        .map_err(ServerError::Sqlite)
}

fn format_ts(ts: DateTime<Utc>) -> String {
    ts.to_rfc3339_opts(SecondsFormat::Secs, true)
}

impl Database {
    /// Record quota samples for every window in `usage` when status is `ok` or
    /// `stale`, skipping windows whose latest sample has the same
    /// `used_fraction` (`abs diff < 0.0005`) and is `< 5 min` old.
    pub fn record_usage_samples(
        &self,
        usage: &ProviderUsage,
        now: DateTime<Utc>,
    ) -> Result<usize, ServerError> {
        if !matches!(usage.status, UsageStatus::Ok | UsageStatus::Stale) {
            return Ok(0);
        }

        let provider = usage.id.as_str();
        let now_str = format_ts(now);
        let conn = self.conn.lock().expect("db mutex poisoned");
        let mut inserted = 0usize;

        for group in &usage.groups {
            for window in &group.windows {
                let latest: Option<(f64, String)> = conn
                    .query_row(
                        "SELECT used_fraction, sampled_at
                         FROM usage_samples
                         WHERE provider = ?1 AND grp = ?2 AND window_id = ?3
                         ORDER BY sampled_at DESC, rowid DESC
                         LIMIT 1",
                        params![provider, group.label, window.id],
                        |row| Ok((row.get(0)?, row.get(1)?)),
                    )
                    .optional()
                    .map_err(ServerError::Sqlite)?;

                if let Some((prev_used, prev_at)) = latest
                    && let Ok(prev_ts) = DateTime::parse_from_rfc3339(&prev_at)
                {
                    let age = now.signed_duration_since(prev_ts.with_timezone(&Utc));
                    if age < DEDUPE_WINDOW && (prev_used - window.used_fraction).abs() < DEDUPE_EPSILON
                    {
                        continue;
                    }
                }

                conn.execute(
                    "INSERT INTO usage_samples
                        (provider, grp, window_id, used_fraction, resets_at, sampled_at)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                    params![
                        provider,
                        group.label,
                        window.id,
                        window.used_fraction,
                        window.resets_at,
                        now_str,
                    ],
                )
                .map_err(ServerError::Sqlite)?;
                inserted += 1;
            }
        }

        Ok(inserted)
    }

    /// Query ordered history points for `(provider, window_id)` since `since`.
    /// When multiple groups share `window_id`, picks `headline_group` if
    /// present in the results, otherwise the first group encountered.
    pub fn usage_history(
        &self,
        provider: UsageProviderId,
        window_id: &str,
        since: DateTime<Utc>,
        headline_group: Option<&str>,
    ) -> Result<Vec<UsageHistoryPoint>, ServerError> {
        let provider_str = provider.as_str();
        let since_str = format_ts(since);
        let conn = self.conn.lock().expect("db mutex poisoned");

        let mut grp_stmt = conn
            .prepare(
                "SELECT grp FROM usage_samples
                 WHERE provider = ?1 AND window_id = ?2 AND sampled_at >= ?3
                 GROUP BY grp
                 ORDER BY MIN(rowid) ASC",
            )
            .map_err(ServerError::Sqlite)?;
        let groups: Vec<String> = grp_stmt
            .query_map(params![provider_str, window_id, since_str], |row| row.get(0))
            .map_err(ServerError::Sqlite)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(ServerError::Sqlite)?;

        let Some(chosen_group) = headline_group
            .and_then(|hg| groups.iter().find(|g| g.as_str() == hg))
            .or_else(|| groups.first())
        else {
            return Ok(Vec::new());
        };

        let mut pts_stmt = conn
            .prepare(
                "SELECT sampled_at, used_fraction
                 FROM usage_samples
                 WHERE provider = ?1 AND window_id = ?2 AND grp = ?3 AND sampled_at >= ?4
                 ORDER BY sampled_at ASC, rowid ASC",
            )
            .map_err(ServerError::Sqlite)?;
        let points = pts_stmt
            .query_map(
                params![provider_str, window_id, chosen_group, since_str],
                |row| {
                    Ok(UsageHistoryPoint {
                        t: row.get(0)?,
                        used_fraction: row.get(1)?,
                    })
                },
            )
            .map_err(ServerError::Sqlite)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(ServerError::Sqlite)?;

        Ok(points)
    }

    /// Delete samples strictly older than `older_than`.
    pub fn prune_usage_samples(&self, older_than: DateTime<Utc>) -> Result<usize, ServerError> {
        let cutoff = format_ts(older_than);
        let conn = self.conn.lock().expect("db mutex poisoned");
        conn.execute(
            "DELETE FROM usage_samples WHERE sampled_at < ?1",
            params![cutoff],
        )
        .map_err(ServerError::Sqlite)
    }
}

/// Prune samples older than 30 days at most once per hour.
pub(crate) fn maybe_prune_usage_samples(db: &Database, now: DateTime<Utc>) {
    let now_secs = now.timestamp();
    let last = LAST_PRUNE_EPOCH.load(Ordering::Relaxed);
    if now_secs - last < PRUNE_INTERVAL_SECS {
        return;
    }
    if LAST_PRUNE_EPOCH
        .compare_exchange(last, now_secs, Ordering::Relaxed, Ordering::Relaxed)
        .is_ok()
    {
        let _ = db.prune_usage_samples(now - TimeDelta::days(RETENTION_DAYS));
    }
}

#[cfg(test)]
#[path = "db_usage_tests.rs"]
mod tests;
