//! Orchestration of a full memory reflection run.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

use chrono::{Duration, Utc};
use mahcode_agent::utility_queue::Urgency;
use mahcode_core::{SessionId, SystemEvent};
use tracing::warn;

use crate::AppState;
use crate::db_memories::{
    MemoryScope, ReflectionRunCounters, ReflectionRunRecord, ReflectionRunStatus,
    ReflectionTrigger,
};
use crate::error::ServerError;
use crate::memory_settings::ReflectionSettings;
use crate::reflection::digest::{DEFAULT_DIGEST_MAX_CHARS, build_session_digest};
use crate::reflection::extract::extract_candidates;
use crate::reflection::merge::{SessionCandidate, merge_scope_group};

const MIN_DIGEST_CHARS: usize = 200;

static REFLECTION_RUNNING: AtomicBool = AtomicBool::new(false);
/// The urgency of the run that is going.
static CURRENT_RUN: Mutex<Option<Urgency>> = Mutex::new(None);

/// Returns `true` if a reflection run is currently executing in this process.
pub fn is_reflection_running() -> bool {
    REFLECTION_RUNNING.load(Ordering::SeqCst)
}

struct RunGuard;

impl RunGuard {
    fn try_acquire() -> Result<Self, ServerError> {
        if REFLECTION_RUNNING
            .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
            .is_err()
        {
            return Err(ServerError::BadRequest(
                "reflection run already in progress".into(),
            ));
        }
        Ok(Self)
    }
}

impl Drop for RunGuard {
    fn drop(&mut self) {
        REFLECTION_RUNNING.store(false, Ordering::SeqCst);
    }
}

fn add_tokens(acc: &mut Option<i64>, delta: Option<i64>) {
    if let Some(d) = delta {
        *acc = Some(acc.unwrap_or(0) + d);
    }
}

type GroupKey = (u8, Option<String>);

fn group_key(scope: MemoryScope, project_id: &str) -> GroupKey {
    match scope {
        MemoryScope::Global => (0, None),
        MemoryScope::Project => (1, Some(project_id.to_string())),
    }
}

/// Execute one memory reflection pass over idle, unreflected sessions.
pub async fn run_reflection(
    state: &AppState,
    trigger: ReflectionTrigger,
) -> Result<ReflectionRunRecord, ServerError> {
    let urgency = match trigger {
        ReflectionTrigger::Manual => Urgency::waiting(),
        ReflectionTrigger::Schedule => Urgency::background(),
    }
    .outliving_stop();
    urgency.clone().scope(reflect(state, trigger, urgency)).await
}

/// Someone asked for a run while one is going: move it up.
pub(crate) fn hurry_reflection() {
    if let Some(urgency) = CURRENT_RUN.lock().unwrap_or_else(|e| e.into_inner()).as_ref() {
        urgency.raise();
    }
}

async fn reflect(
    state: &AppState,
    trigger: ReflectionTrigger,
    urgency: Urgency,
) -> Result<ReflectionRunRecord, ServerError> {
    let settings = ReflectionSettings::load(&state.db);
    let model = settings
        .model
        .as_deref()
        .map(str::trim)
        .filter(|m| !m.is_empty())
        .ok_or_else(|| ServerError::BadRequest("reflection model is not configured".into()))?
        .to_string();
    crate::utility_model::require_api_model(&model, "Memory reflection")?;

    let _guard = RunGuard::try_acquire()?;
    *CURRENT_RUN.lock().unwrap_or_else(|e| e.into_inner()) = Some(urgency);
    let run = state.db.start_reflection_run(trigger, &model)?;
    let _ = state.event_bus.publish(SystemEvent::ReflectionStarted {
        run_id: run.id.clone(),
    });

    let idle_before = Utc::now() - Duration::minutes(i64::from(settings.min_idle_minutes));
    let pending = state
        .db
        .sessions_pending_reflection(idle_before, settings.max_sessions_per_run)?;

    let mut counters = ReflectionRunCounters::default();
    let mut input_tokens: Option<i64> = None;
    let mut output_tokens: Option<i64> = None;
    let mut errors: Vec<String> = Vec::new();
    let mut groups: BTreeMap<GroupKey, Vec<SessionCandidate>> = BTreeMap::new();
    let mut session_groups: HashMap<SessionId, (chrono::DateTime<Utc>, Vec<GroupKey>)> =
        HashMap::new();

    for item in pending {
        // A Private bot's text never goes to the reflection model. It is marked
        // as read so it does not hold the queue.
        if state.db.sessions_section(&[item.session_id]) == crate::db_utility::Section::Private {
            state.db.mark_session_reflected(
                item.session_id,
                item.last_message_at,
                Some(&run.id),
            )?;
            continue;
        }
        let digest = match build_session_digest(&state.db, item.session_id, DEFAULT_DIGEST_MAX_CHARS)
        {
            Ok(d) => d,
            Err(err) => {
                warn!(session_id = %item.session_id, %err, "reflection digest failed");
                errors.push(format!("session {}: {err}", item.session_id));
                continue;
            }
        };

        if digest.user_message_count == 0 || digest.text.trim().len() < MIN_DIGEST_CHARS {
            counters.sessions_seen += 1;
            state.db.mark_session_reflected(
                item.session_id,
                item.last_message_at,
                Some(&run.id),
            )?;
            continue;
        }

        match extract_candidates(state, &model, &digest).await {
            Ok(out) => {
                counters.sessions_seen += 1;
                add_tokens(&mut input_tokens, out.input_tokens);
                add_tokens(&mut output_tokens, out.output_tokens);
                if out.candidates.is_empty() {
                    state.db.mark_session_reflected(
                        item.session_id,
                        item.last_message_at,
                        Some(&run.id),
                    )?;
                } else {
                    let mut keys = Vec::new();
                    for cand in out.candidates {
                        let key = group_key(cand.scope, &item.project_id);
                        keys.push(key.clone());
                        groups.entry(key).or_default().push(SessionCandidate {
                            session_id: item.session_id,
                            candidate: cand,
                        });
                    }
                    session_groups.insert(item.session_id, (item.last_message_at, keys));
                }
            }
            Err(err) => {
                warn!(session_id = %item.session_id, %err, "reflection extraction failed");
                errors.push(format!("session {}: {err}", item.session_id));
            }
        }
    }

    let mut failed_groups: BTreeSet<GroupKey> = BTreeSet::new();
    for (key, mut cands) in groups {
        // A chat may have turned Private since it was read.
        cands.retain(|c| {
            state.db.sessions_section(&[c.session_id]) != crate::db_utility::Section::Private
        });
        let scope = if key.0 == 0 {
            MemoryScope::Global
        } else {
            MemoryScope::Project
        };
        let pid = key.1.as_deref();
        match merge_scope_group(state, &model, scope, pid, &cands, false).await {
            Ok(stats) => {
                counters.added += stats.added;
                counters.updated += stats.updated;
                counters.superseded += stats.superseded;
                add_tokens(&mut input_tokens, stats.input_tokens);
                add_tokens(&mut output_tokens, stats.output_tokens);
            }
            Err(err) => {
                warn!(?scope, project_id = ?pid, %err, "reflection merge failed");
                errors.push(format!("merge {}: {err}", scope.as_str()));
                failed_groups.insert(key);
            }
        }
    }

    for (session_id, (last_msg_at, keys)) in session_groups {
        if keys.iter().all(|k| !failed_groups.contains(k)) {
            state
                .db
                .mark_session_reflected(session_id, last_msg_at, Some(&run.id))?;
        }
    }

    let status = if !errors.is_empty() && counters.sessions_seen == 0 {
        ReflectionRunStatus::Failed
    } else {
        ReflectionRunStatus::Succeeded
    };
    let error_summary = (!errors.is_empty()).then(|| errors.join("; "));

    state.db.finish_reflection_run(
        &run.id,
        status,
        counters,
        input_tokens,
        output_tokens,
        error_summary.as_deref(),
    )?;
    let _ = state.event_bus.publish(SystemEvent::ReflectionFinished {
        run_id: run.id.clone(),
        status: status.as_str().to_string(),
        added: counters.added,
        updated: counters.updated,
        superseded: counters.superseded,
        sessions_seen: counters.sessions_seen,
    });

    let runs = state.db.list_reflection_runs(1)?;
    Ok(runs.into_iter().find(|r| r.id == run.id).unwrap_or(run))
}
