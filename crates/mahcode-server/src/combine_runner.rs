//! Resumable SQLite-backed Map -> Reduce -> Commit -> Clean Up runner for
//! combining multiple old sessions into one Collective Knowledge session.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use async_trait::async_trait;
use mahcode_core::{Message, SessionId, SystemEvent};
use tokio::sync::Semaphore;
use tokio::task::JoinSet;
use tracing::warn;

use crate::combine_state::{
    ActiveCombine, CancelToken, clear_cancel_token, emit_combine_updated, register_cancel_token,
    register_combine_locks, release_combine_locks, update_combine_locks,
};
use crate::db_combine::{CombineItemStatus, CombineJobStatus, CombineJobWithItems};
use crate::db_memories::MemoryScope;
use crate::dispatch_handoff::{HANDOFF_MODEL_PREF_KEY, MIGRATION_SUMMARY_MODEL_PREF_KEY};
use crate::memory_settings::ReflectionSettings;
use crate::reflection::call_reflection_llm;
use crate::reflection::digest::{DEFAULT_DIGEST_MAX_CHARS, SessionDigest, build_session_digest};
use crate::reflection::extract::extract_candidates;
use crate::reflection::merge::{SessionCandidate, merge_scope_group};
use crate::session_launch::{NewSession, create_session_in_project, create_session_in_workspace};
use crate::{AppState, ServerError};

const MAP_CONCURRENCY: usize = 3;
const MAX_ITEM_RETRIES: u32 = 2;
const RETRY_BASE_BACKOFF: Duration = Duration::from_millis(250);
const STARTUP_RESUME_DELAY: Duration = Duration::from_secs(3);

const SUMMARIZE_SYSTEM_PROMPT: &str = "\
You are summarizing one past coding session so it can be combined with other sessions \
from the same project into a single Collective Knowledge briefing.
Extract only durable, concrete facts in crisp markdown:
- **What was built/changed & how** (decisions, architecture, fixes)
- **Key files & commands** (exact paths, endpoints, scripts)
- **User preferences & decisions** (style, conventions, constraints)
- **Open threads & gotchas** (bugs, TODOs, caveats)
Do not invent details. Be concise and dense.";

const SYNTHESIZE_SYSTEM_PROMPT: &str = "\
You are cross-referencing chronological summaries of multiple coding sessions from the \
same project into one unified **Collective Knowledge** briefing for a fresh session.
Rules:
- Deduplicate overlapping work cleanly.
- When two sessions disagree or changed an approach, prefer the newer session's date and \
  note what superseded what.
- Keep concrete file paths, commands, API shapes, conventions, and open threads.
- End with a compact **Source Sessions Index** listing each session title and date.";

/// Abstraction over LLM summarization, synthesis, and memory extraction so
/// unit tests can run the full pipeline deterministically without live API calls.
#[async_trait]
pub trait CombineSummarizer: Send + Sync {
    async fn summarize_session(
        &self,
        state: &AppState,
        session_id: SessionId,
        model: &str,
        title: &str,
        created_at: &str,
        transcript: &str,
    ) -> Result<String, ServerError>;

    async fn synthesize_collective(
        &self,
        state: &AppState,
        reference_session_id: SessionId,
        model: &str,
        ordered_summaries: &[(String, String, String)],
    ) -> Result<String, ServerError>;

    async fn extract_and_save_memory(
        &self,
        state: &AppState,
        project_id: &str,
        model: &str,
        reference_session_id: SessionId,
        synthesized_text: &str,
    ) -> Result<(), ServerError>;
}

/// Default production implementation using the configured native utility model
/// and the existing `reflection` extraction/merge utilities.
pub struct LlmCombineSummarizer;

#[async_trait]
impl CombineSummarizer for LlmCombineSummarizer {
    async fn summarize_session(
        &self,
        state: &AppState,
        session_id: SessionId,
        model: &str,
        title: &str,
        created_at: &str,
        transcript: &str,
    ) -> Result<String, ServerError> {
        let user_prompt = format!(
            "Session: {title}\nCreated: {created_at}\n\nTranscript:\n{transcript}"
        );
        let resp = call_reflection_llm(
            state,
            model,
            session_id,
            SUMMARIZE_SYSTEM_PROMPT,
            &user_prompt,
        )
        .await?;
        let trimmed = resp.text.trim();
        if trimmed.is_empty() {
            return Err(ServerError::BadRequest(
                "combine summarizer returned empty summary".into(),
            ));
        }
        Ok(trimmed.to_string())
    }

    async fn synthesize_collective(
        &self,
        state: &AppState,
        reference_session_id: SessionId,
        model: &str,
        ordered_summaries: &[(String, String, String)],
    ) -> Result<String, ServerError> {
        let mut combined = String::new();
        for (idx, (title, created_at, summary)) in ordered_summaries.iter().enumerate() {
            if idx > 0 {
                combined.push_str("\n\n---\n\n");
            }
            combined.push_str(&format!(
                "### Session {}: {} ({})\n\n{}",
                idx + 1,
                title,
                created_at,
                summary
            ));
        }
        let resp = call_reflection_llm(
            state,
            model,
            reference_session_id,
            SYNTHESIZE_SYSTEM_PROMPT,
            &combined,
        )
        .await?;
        let trimmed = resp.text.trim();
        if trimmed.is_empty() {
            return Err(ServerError::BadRequest(
                "combine synthesizer returned empty briefing".into(),
            ));
        }
        Ok(trimmed.to_string())
    }

    async fn extract_and_save_memory(
        &self,
        state: &AppState,
        project_id: &str,
        model: &str,
        reference_session_id: SessionId,
        synthesized_text: &str,
    ) -> Result<(), ServerError> {
        let project = state
            .db
            .get_project_by_id(project_id)?
            .ok_or_else(|| ServerError::NotFoundProject(project_id.to_string()))?;
        let digest = SessionDigest {
            session_id: reference_session_id,
            project_id: project.id.clone(),
            project_path: project.path.clone(),
            project_name: project.name.clone(),
            title: Some("Combined Sessions Briefing".to_string()),
            text: synthesized_text.to_string(),
            user_message_count: 1,
        };
        let extracted = extract_candidates(state, model, &digest).await?;
        if extracted.candidates.is_empty() {
            return Ok(());
        }
        let mut project_cands = Vec::new();
        let mut global_cands = Vec::new();
        for cand in extracted.candidates {
            let entry = SessionCandidate {
                session_id: reference_session_id,
                candidate: cand,
            };
            match entry.candidate.scope {
                MemoryScope::Project => project_cands.push(entry),
                MemoryScope::Global => global_cands.push(entry),
            }
        }
        if !project_cands.is_empty() {
            merge_scope_group(state, model, MemoryScope::Project, Some(project_id), &project_cands)
                .await?;
        }
        if !global_cands.is_empty() {
            merge_scope_group(state, model, MemoryScope::Global, None, &global_cands).await?;
        }
        Ok(())
    }
}

/// Resolve the utility model used for combine summarization/synthesis.
///
/// Checks handoff model preference, reflection model setting, migration summary
/// model preference, and finally the server's default model.
pub fn resolve_combine_model(state: &AppState) -> Option<String> {
    let handoff = state.db.get_preference(HANDOFF_MODEL_PREF_KEY).ok().flatten();
    let reflection = ReflectionSettings::load(&state.db).model;
    let migration = state
        .db
        .get_preference(MIGRATION_SUMMARY_MODEL_PREF_KEY)
        .ok()
        .flatten();
    let default_model = state.default_model.clone();

    [handoff, reflection, migration, default_model]
        .into_iter()
        .flatten()
        .map(|m| m.trim().to_string())
        .find(|m| {
            !m.is_empty()
                && crate::dispatch_external::detect_external_engine(Some(m), "coder", None)
                    .is_none()
        })
        .or_else(|| state.default_model.clone())
}

fn lock_snapshot(
    job_id: &str,
    status: CombineJobStatus,
    completed: usize,
    total: usize,
    error: Option<String>,
) -> ActiveCombine {
    ActiveCombine {
        job_id: job_id.to_string(),
        stage: status.as_str().to_string(),
        completed,
        total,
        status: status.as_str().to_string(),
        error,
    }
}

#[allow(clippy::too_many_arguments)]
fn sync_stage(
    state: &AppState,
    job_id: &str,
    project_id: &str,
    session_ids: &[SessionId],
    status: CombineJobStatus,
    completed: usize,
    total: usize,
    target_session_id: Option<SessionId>,
    error: Option<String>,
) -> Result<(), ServerError> {
    state
        .db
        .update_combine_job_status(job_id, status, error.as_deref())?;
    update_combine_locks(
        session_ids,
        lock_snapshot(job_id, status, completed, total, error.clone()),
    );
    emit_combine_updated(
        state,
        job_id,
        project_id,
        status.as_str(),
        completed,
        total,
        session_ids,
        target_session_id,
        error,
    );
    Ok(())
}

/// Spawn a background task running `job_id` with the production LLM summarizer.
pub fn spawn_combine_job(state: AppState, job_id: String) {
    let cancel = register_cancel_token(&job_id);
    let summarizer: Arc<dyn CombineSummarizer> = Arc::new(LlmCombineSummarizer);
    tokio::spawn(async move {
        let res = run_combine_job_with_backoff(
            state.clone(),
            job_id.clone(),
            summarizer,
            cancel.clone(),
            RETRY_BASE_BACKOFF,
        )
        .await;
        if let Err(err) = res {
            warn!(job_id = %job_id, %err, "combine runner exited with error");
        }
        clear_cancel_token(&job_id, &cancel);
    });
}

/// Run one combine job through all remaining stages from its last SQLite checkpoint.
pub async fn run_combine_job(
    state: AppState,
    job_id: String,
    summarizer: Arc<dyn CombineSummarizer>,
    cancel: CancelToken,
) -> Result<Option<CombineJobWithItems>, ServerError> {
    run_combine_job_with_backoff(state, job_id, summarizer, cancel, RETRY_BASE_BACKOFF).await
}

/// Same as [`run_combine_job`] with a configurable retry backoff (used by tests).
pub async fn run_combine_job_with_backoff(
    state: AppState,
    job_id: String,
    summarizer: Arc<dyn CombineSummarizer>,
    cancel: CancelToken,
    retry_backoff: Duration,
) -> Result<Option<CombineJobWithItems>, ServerError> {
    let Some(mut data) = state.db.get_combine_job(&job_id)? else {
        return Ok(None);
    };
    if data.job.status == CombineJobStatus::Done {
        return Ok(Some(data));
    }

    let project_id = data.job.project_id.clone();
    let session_ids = data.session_ids();
    let total = data.total_count();
    let model = match data.job.model.clone().or_else(|| resolve_combine_model(&state)) {
        Some(m) => {
            if data.job.model.is_none() {
                let _ = state.db.set_combine_job_model(&job_id, &m);
            }
            m
        }
        None => {
            let msg = "No utility model configured for session combine".to_string();
            sync_stage(
                &state,
                &job_id,
                &project_id,
                &session_ids,
                CombineJobStatus::Paused,
                data.completed_count(),
                total,
                data.job.target_session_id,
                Some(msg),
            )?;
            return state.db.get_combine_job(&job_id);
        }
    };

    // Ensure locks are registered (idempotent on resume/recovery).
    register_combine_locks(
        &session_ids,
        lock_snapshot(
            &job_id,
            data.job.status,
            data.completed_count(),
            total,
            data.job.error.clone(),
        ),
    );

    if cancel.is_cancelled() {
        return state.db.get_combine_job(&job_id);
    }

    // Stage 1: summarizing (Map, bounded concurrency = 3)
    if data.job.synthesized_text.is_none() && data.job.target_session_id.is_none() {
        let completed_before = data.completed_count();
        sync_stage(
            &state,
            &job_id,
            &project_id,
            &session_ids,
            CombineJobStatus::Summarizing,
            completed_before,
            total,
            data.job.target_session_id,
            None,
        )?;

        let pending_items: Vec<_> = data
            .items
            .iter()
            .filter(|i| i.status != CombineItemStatus::Done)
            .cloned()
            .collect();

        if !pending_items.is_empty() {
            let sem = Arc::new(Semaphore::new(MAP_CONCURRENCY));
            let completed_counter = Arc::new(AtomicUsize::new(completed_before));
            let mut join_set = JoinSet::new();

            for item in pending_items {
                let state = state.clone();
                let summarizer = Arc::clone(&summarizer);
                let cancel = cancel.clone();
                let sem = Arc::clone(&sem);
                let completed_counter = Arc::clone(&completed_counter);
                let job_id = job_id.clone();
                let project_id = project_id.clone();
                let session_ids = session_ids.clone();
                let model = model.clone();

                join_set.spawn(async move {
                    let _permit = match sem.acquire_owned().await {
                        Ok(p) => p,
                        Err(_) => return Ok::<Option<String>, ServerError>(None),
                    };
                    if cancel.is_cancelled() {
                        return Ok(None);
                    }

                    let transcript = match build_session_digest(
                        &state.db,
                        item.session_id,
                        DEFAULT_DIGEST_MAX_CHARS,
                    ) {
                        Ok(d) => d.text,
                        Err(err) => {
                            let msg = format!("failed to read session {}: {err}", item.session_id);
                            let _ = state.db.update_combine_item_checkpoint(
                                &job_id,
                                &item.session_id,
                                CombineItemStatus::Failed,
                                None,
                                item.attempts + 1,
                                Some(&msg),
                            );
                            return Ok(Some(msg));
                        }
                    };

                    let mut attempts = item.attempts;
                    let mut last_err = String::new();
                    let mut summary = None;
                    for retry in 0..=MAX_ITEM_RETRIES {
                        if cancel.is_cancelled() {
                            return Ok(None);
                        }
                        if retry > 0 && !retry_backoff.is_zero() {
                            tokio::select! {
                                _ = cancel.cancelled() => return Ok(None),
                                _ = tokio::time::sleep(retry_backoff * retry) => {}
                            }
                        }
                        attempts += 1;
                        match summarizer
                            .summarize_session(
                                &state,
                                item.session_id,
                                &model,
                                &item.session_title,
                                &item.session_created_at,
                                &transcript,
                            )
                            .await
                        {
                            Ok(text) => {
                                summary = Some(text);
                                break;
                            }
                            Err(err) => {
                                last_err = err.to_string();
                            }
                        }
                    }

                    if let Some(text) = summary {
                        state.db.update_combine_item_checkpoint(
                            &job_id,
                            &item.session_id,
                            CombineItemStatus::Done,
                            Some(&text),
                            attempts,
                            None,
                        )?;
                        let done_count = completed_counter.fetch_add(1, Ordering::SeqCst) + 1;
                        update_combine_locks(
                            &session_ids,
                            lock_snapshot(
                                &job_id,
                                CombineJobStatus::Summarizing,
                                done_count,
                                total,
                                None,
                            ),
                        );
                        emit_combine_updated(
                            &state,
                            &job_id,
                            &project_id,
                            CombineJobStatus::Summarizing.as_str(),
                            done_count,
                            total,
                            &session_ids,
                            None,
                            None,
                        );
                        Ok(None)
                    } else {
                        let msg = format!(
                            "session {} failed after retries: {last_err}",
                            item.session_id
                        );
                        state.db.update_combine_item_checkpoint(
                            &job_id,
                            &item.session_id,
                            CombineItemStatus::Failed,
                            None,
                            attempts,
                            Some(&msg),
                        )?;
                        Ok(Some(msg))
                    }
                });
            }

            let mut errors = Vec::new();
            while let Some(res) = join_set.join_next().await {
                match res {
                    Ok(Ok(Some(err))) => errors.push(err),
                    Ok(Ok(None)) => {}
                    Ok(Err(err)) => errors.push(err.to_string()),
                    Err(join_err) => errors.push(format!("combine worker panicked: {join_err}")),
                }
            }

            if cancel.is_cancelled() {
                return state.db.get_combine_job(&job_id);
            }

            if !errors.is_empty() {
                let refreshed = state.db.get_combine_job(&job_id)?;
                let done_count = refreshed.as_ref().map_or(completed_before, |d| d.completed_count());
                let combined_err = errors.join("; ");
                sync_stage(
                    &state,
                    &job_id,
                    &project_id,
                    &session_ids,
                    CombineJobStatus::Paused,
                    done_count,
                    total,
                    None,
                    Some(combined_err),
                )?;
                return state.db.get_combine_job(&job_id);
            }
        }
    }

    if cancel.is_cancelled() {
        return state.db.get_combine_job(&job_id);
    }

    data = match state.db.get_combine_job(&job_id)? {
        Some(d) => d,
        None => return Ok(None),
    };
    let done_count = data.completed_count();
    let reference_session_id = session_ids.first().copied().unwrap_or_else(SessionId::new);

    // Stage 2: synthesizing (Reduce)
    let synthesized_text = if let Some(existing) = data.job.synthesized_text.clone() {
        existing
    } else {
        sync_stage(
            &state,
            &job_id,
            &project_id,
            &session_ids,
            CombineJobStatus::Synthesizing,
            done_count,
            total,
            data.job.target_session_id,
            None,
        )?;
        let ordered: Vec<(String, String, String)> = data
            .items
            .iter()
            .map(|i| {
                (
                    i.session_title.clone(),
                    i.session_created_at.clone(),
                    i.summary_text.clone().unwrap_or_default(),
                )
            })
            .collect();
        match summarizer
            .synthesize_collective(&state, reference_session_id, &model, &ordered)
            .await
        {
            Ok(text) => {
                state.db.set_combine_job_synthesized_text(&job_id, &text)?;
                text
            }
            Err(err) => {
                sync_stage(
                    &state,
                    &job_id,
                    &project_id,
                    &session_ids,
                    CombineJobStatus::Paused,
                    done_count,
                    total,
                    None,
                    Some(format!("synthesis failed: {err}")),
                )?;
                return state.db.get_combine_job(&job_id);
            }
        }
    };

    if cancel.is_cancelled() {
        return state.db.get_combine_job(&job_id);
    }

    // Stage 3: saving_memory (optional, best-effort)
    if data.job.save_memory && data.job.target_session_id.is_none() {
        sync_stage(
            &state,
            &job_id,
            &project_id,
            &session_ids,
            CombineJobStatus::SavingMemory,
            done_count,
            total,
            None,
            None,
        )?;
        if let Err(err) = summarizer
            .extract_and_save_memory(
                &state,
                &project_id,
                &model,
                reference_session_id,
                &synthesized_text,
            )
            .await
        {
            warn!(job_id = %job_id, %err, "combine memory extraction failed; continuing");
        }
    }

    if cancel.is_cancelled() {
        return state.db.get_combine_job(&job_id);
    }

    // Stage 4: committing (idempotent)
    let target_session_id = if let Some(existing_target) = data.job.target_session_id {
        existing_target
    } else {
        sync_stage(
            &state,
            &job_id,
            &project_id,
            &session_ids,
            CombineJobStatus::Committing,
            done_count,
            total,
            None,
            None,
        )?;
        let project = state
            .db
            .get_project_by_id(&project_id)?
            .ok_or_else(|| ServerError::NotFoundProject(project_id.clone()))?;
        let title = data
            .job
            .title
            .clone()
            .filter(|t| !t.trim().is_empty())
            .unwrap_or_else(|| format!("Combined session ({total} sessions)"));
        let target_ws = data
            .job
            .workspace_id
            .as_deref()
            .and_then(|wid| state.db.get_workspace(wid).ok().flatten());
        let new_session = if let Some(ws) = target_ws.as_ref() {
            create_session_in_workspace(&state, &project, ws, "coder", Some(title), None)?
        } else {
            create_session_in_project(
                &state,
                NewSession {
                    project: &project,
                    agent: "coder",
                    title: Some(title),
                    model: None,
                    ttl_seconds: None,
                    automation_id: None,
                    owner_session_id: None,
                    hidden: false,
                },
            )?
        };
        let seed_prompt = format!(
            "Combined Collective Knowledge briefing from {total} sessions:"
        );
        state
            .db
            .insert_message(&Message::user(new_session.id, seed_prompt))?;
        state
            .db
            .insert_message(&Message::assistant(new_session.id, synthesized_text.clone()))?;
        state
            .db
            .set_combine_job_target_session(&job_id, &new_session.id)?;
        let _ = state.event_bus.publish(SystemEvent::SessionHistoryChanged {
            session_id: new_session.id,
        });
        new_session.id
    };

    if cancel.is_cancelled() {
        return state.db.get_combine_job(&job_id);
    }

    // Stage 5: cleaning_up (only when target_session_id is committed)
    sync_stage(
        &state,
        &job_id,
        &project_id,
        &session_ids,
        CombineJobStatus::CleaningUp,
        done_count,
        total,
        Some(target_session_id),
        None,
    )?;
    for source_id in &session_ids {
        if *source_id == target_session_id {
            continue;
        }
        if data.job.delete_sources {
            match crate::session_delete::delete_idle_session_tree(&state, *source_id).await {
                Ok(_) | Err(ServerError::NotFoundSession(_)) => {}
                Err(err) => {
                    warn!(job_id = %job_id, session_id = %source_id, %err, "failed to delete combined source session");
                }
            }
        } else {
            match state.db.update_session_flags(source_id, None, Some(true)) {
                Ok(flags) => {
                    let workspace_id = state
                        .db
                        .get_session(source_id)
                        .ok()
                        .flatten()
                        .and_then(|s| s.workspace_id);
                    let _ = state.event_bus.publish(SystemEvent::SessionMetadataChanged {
                        session_id: *source_id,
                        pinned_at: flags.pinned_at,
                        archived_at: flags.archived_at,
                        workspace_id,
                    });
                }
                Err(ServerError::NotFoundSession(_)) => {}
                Err(err) => {
                    warn!(job_id = %job_id, session_id = %source_id, %err, "failed to archive combined source session");
                }
            }
        }
    }

    // Stage 6: done (prune intermediate payloads + unlock)
    state.db.complete_and_prune_combine_job(&job_id)?;
    release_combine_locks(&session_ids);
    emit_combine_updated(
        &state,
        &job_id,
        &project_id,
        CombineJobStatus::Done.as_str(),
        total,
        total,
        &session_ids,
        Some(target_session_id),
        None,
    );

    state.db.get_combine_job(&job_id)
}

/// Re-register locks for all non-terminal combine jobs on daemon startup, and
/// auto-resume any jobs that were mid-flight after a short delay.
pub fn recover_combine_jobs(state: AppState) {
    let jobs = match state.db.list_active_combine_jobs() {
        Ok(jobs) => jobs,
        Err(err) => {
            warn!(%err, "failed to load active combine jobs on startup");
            return;
        }
    };
    for data in jobs {
        let session_ids = data.session_ids();
        let completed = data.completed_count();
        let total = data.total_count();
        register_combine_locks(
            &session_ids,
            lock_snapshot(
                &data.job.id,
                data.job.status,
                completed,
                total,
                data.job.error.clone(),
            ),
        );
        if data.job.status.is_in_flight() {
            let state = state.clone();
            let job_id = data.job.id.clone();
            tokio::spawn(async move {
                tokio::time::sleep(STARTUP_RESUME_DELAY).await;
                if state
                    .db
                    .get_combine_job(&job_id)
                    .ok()
                    .flatten()
                    .is_some_and(|j| j.job.status.is_in_flight())
                {
                    spawn_combine_job(state, job_id);
                }
            });
        }
    }
}

#[cfg(test)]
#[path = "combine_runner_tests.rs"]
mod combine_runner_tests;
