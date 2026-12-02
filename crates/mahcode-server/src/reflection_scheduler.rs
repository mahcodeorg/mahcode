//! Background daily scheduler for long-term memory reflection.

use std::time::Duration as StdDuration;

use chrono::{DateTime, Duration, FixedOffset, Local, NaiveDate, NaiveTime, Offset, TimeZone, Utc};
use tokio::sync::Notify;
use tokio::task::JoinHandle;
use tracing::{error, info, warn};

use crate::AppState;
use crate::db_memories::{ReflectionRunStatus, ReflectionTrigger};
use crate::memory_settings::{ReflectionSettings, parse_hh_mm};
use crate::reflection::run_reflection;

const MAX_SLEEP: StdDuration = StdDuration::from_secs(60);
const MIN_SLEEP: StdDuration = StdDuration::from_secs(1);
const CATCHUP_WINDOW_HOURS: i64 = 6;

static WAKE: Notify = Notify::const_new();

/// Wake the reflection scheduler immediately (e.g. after settings change).
pub fn wake_reflection_scheduler() {
    WAKE.notify_one();
}

/// Pure scheduling decision for a single tick.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScheduleDecision {
    /// Reflection is disabled, unconfigured, or has an invalid `run_at`.
    Disabled,
    /// A reflection run is due for `slot`.
    RunDue { slot: DateTime<Utc> },
    /// No run is due now; wait until `next_slot`.
    SleepUntil { next_slot: DateTime<Utc> },
}

fn slot_utc(date: NaiveDate, time: NaiveTime, offset: FixedOffset) -> Option<DateTime<Utc>> {
    offset
        .from_local_datetime(&date.and_time(time))
        .single()
        .map(|dt| dt.with_timezone(&Utc))
}

/// Determine whether a scheduled reflection run is due at `now` for `offset`.
pub fn evaluate_schedule(
    settings: &ReflectionSettings,
    now: DateTime<Utc>,
    offset: FixedOffset,
    last_fired_slot: Option<DateTime<Utc>>,
    last_succeeded_started_at: Option<DateTime<Utc>>,
) -> ScheduleDecision {
    if !settings.enabled {
        return ScheduleDecision::Disabled;
    }
    let has_model = settings
        .model
        .as_deref()
        .is_some_and(|m| !m.trim().is_empty());
    if !has_model {
        return ScheduleDecision::Disabled;
    }
    let Ok((hour, minute)) = parse_hh_mm(&settings.run_at) else {
        return ScheduleDecision::Disabled;
    };
    let Some(target_time) = NaiveTime::from_hms_opt(hour, minute, 0) else {
        return ScheduleDecision::Disabled;
    };

    let local_date = now.with_timezone(&offset).date_naive();
    let Some(today_slot) = slot_utc(local_date, target_time, offset) else {
        return ScheduleDecision::Disabled;
    };
    let (most_recent_slot, next_future_slot) = if now < today_slot {
        let Some(yesterday) = slot_utc(local_date - Duration::days(1), target_time, offset) else {
            return ScheduleDecision::Disabled;
        };
        (yesterday, today_slot)
    } else {
        let Some(tomorrow) = slot_utc(local_date + Duration::days(1), target_time, offset) else {
            return ScheduleDecision::Disabled;
        };
        (today_slot, tomorrow)
    };

    if now - most_recent_slot > Duration::hours(CATCHUP_WINDOW_HOURS) {
        return ScheduleDecision::SleepUntil {
            next_slot: next_future_slot,
        };
    }
    if last_fired_slot == Some(most_recent_slot) {
        return ScheduleDecision::SleepUntil {
            next_slot: next_future_slot,
        };
    }
    if last_succeeded_started_at.is_some_and(|started| started >= most_recent_slot) {
        return ScheduleDecision::SleepUntil {
            next_slot: next_future_slot,
        };
    }

    ScheduleDecision::RunDue {
        slot: most_recent_slot,
    }
}

fn last_succeeded_start(state: &AppState) -> Option<DateTime<Utc>> {
    match state.db.list_reflection_runs(20) {
        Ok(runs) => runs
            .into_iter()
            .find(|r| r.status == ReflectionRunStatus::Succeeded)
            .map(|r| r.started_at),
        Err(err) => {
            warn!(%err, "failed to inspect recent reflection runs");
            None
        }
    }
}

/// Spawn the background reflection scheduler loop; abort the handle on shutdown.
pub fn spawn_reflection_scheduler(state: AppState) -> JoinHandle<()> {
    tokio::spawn(async move {
        if let Err(err) = state.db.fail_stale_running_runs() {
            warn!(%err, "failed to fail stale running reflection runs on startup");
        }
        let mut last_fired_slot: Option<DateTime<Utc>> = None;

        loop {
            let now = Utc::now();
            let offset = Local::now().offset().fix();
            let settings = ReflectionSettings::load(&state.db);
            let last_succeeded = last_succeeded_start(&state);

            let sleep_for = match evaluate_schedule(
                &settings,
                now,
                offset,
                last_fired_slot,
                last_succeeded,
            ) {
                ScheduleDecision::Disabled => MAX_SLEEP,
                ScheduleDecision::RunDue { slot } => {
                    last_fired_slot = Some(slot);
                    info!(%slot, "starting scheduled memory reflection run");
                    match run_reflection(&state, ReflectionTrigger::Schedule).await {
                        Ok(run) => {
                            info!(
                                run_id = %run.id,
                                status = run.status.as_str(),
                                sessions_seen = run.sessions_seen,
                                added = run.added,
                                updated = run.updated,
                                superseded = run.superseded,
                                "scheduled memory reflection finished"
                            );
                        }
                        Err(err) => {
                            error!(%err, "scheduled memory reflection failed");
                        }
                    }
                    MIN_SLEEP
                }
                ScheduleDecision::SleepUntil { next_slot } => {
                    let remaining = (next_slot - now).to_std().unwrap_or(MIN_SLEEP);
                    remaining.clamp(MIN_SLEEP, MAX_SLEEP)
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
#[path = "reflection_scheduler_tests.rs"]
mod tests;
