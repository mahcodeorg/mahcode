//! HTTP API routes for creating, listing, resuming, and cancelling
//! multi-session combine jobs.

use std::collections::BTreeSet;

use axum::{
    Json, Router,
    extract::{Path as AxumPath, State},
    http::StatusCode,
    routing::{get, post},
};
use mahcode_core::{SessionId, SessionStatus};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::combine_runner::{resolve_combine_model, spawn_combine_job};
use crate::combine_state::{
    ActiveCombine, active_combine, cancel_and_remove_token, emit_combine_removed,
    emit_combine_updated, register_combine_locks, release_combine_locks,
};
use crate::db_combine::{CombineJobStatus, CombineJobWithItems, NewCombineJob, NewCombineJobItem};
use crate::handoff_state::active_handoff;
use crate::routes::parse_session_id;
use crate::{AppState, ServerError};

/// Request body for `POST /api/sessions/combine`.
#[derive(Debug, Deserialize)]
pub struct CreateCombineRequest {
    pub session_ids: Vec<String>,
    #[serde(default = "default_true")]
    pub delete_sources: bool,
    #[serde(default = "default_true")]
    pub save_memory: bool,
    #[serde(default)]
    pub title: Option<String>,
}

fn default_true() -> bool {
    true
}

/// JSON view returned by combine endpoints.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CombineJobView {
    pub job_id: String,
    pub project_id: String,
    pub workspace_id: Option<String>,
    pub title: Option<String>,
    pub status: CombineJobStatus,
    pub model: Option<String>,
    pub delete_sources: bool,
    pub save_memory: bool,
    pub completed: usize,
    pub total: usize,
    pub session_ids: Vec<SessionId>,
    pub target_session_id: Option<SessionId>,
    pub error: Option<String>,
    pub created_at: String,
    pub updated_at: String,
}

impl From<CombineJobWithItems> for CombineJobView {
    fn from(data: CombineJobWithItems) -> Self {
        let completed = data.completed_count();
        let total = data.total_count();
        let session_ids = data.session_ids();
        Self {
            job_id: data.job.id,
            project_id: data.job.project_id,
            workspace_id: data.job.workspace_id,
            title: data.job.title,
            status: data.job.status,
            model: data.job.model,
            delete_sources: data.job.delete_sources,
            save_memory: data.job.save_memory,
            completed,
            total,
            session_ids,
            target_session_id: data.job.target_session_id,
            error: data.job.error,
            created_at: data.job.created_at,
            updated_at: data.job.updated_at,
        }
    }
}

/// Response body for `POST /api/sessions/combine/{job_id}/cancel`.
#[derive(Debug, Serialize, Deserialize)]
pub struct CancelCombineResponse {
    pub cancelled: bool,
    pub job_id: String,
    pub unlocked_session_ids: Vec<SessionId>,
}

pub fn combine_routes() -> Router<AppState> {
    Router::new()
        .route("/api/sessions/combine", get(list_combines).post(create_combine))
        .route("/api/sessions/combine/{job_id}/resume", post(resume_combine))
        .route("/api/sessions/combine/{job_id}/cancel", post(cancel_combine))
}

async fn create_combine(
    State(state): State<AppState>,
    Json(req): Json<CreateCombineRequest>,
) -> Result<(StatusCode, Json<CombineJobView>), ServerError> {
    let mut unique_ids = Vec::new();
    let mut seen = BTreeSet::new();
    for raw in &req.session_ids {
        let sid = parse_session_id(raw)?;
        if seen.insert(sid.0) {
            unique_ids.push(sid);
        }
    }
    if unique_ids.len() < 2 {
        return Err(ServerError::BadRequest(
            "combining sessions requires at least 2 unique session_ids".into(),
        ));
    }

    let mut records = Vec::with_capacity(unique_ids.len());
    for sid in &unique_ids {
        let rec = state
            .db
            .get_session(sid)?
            .ok_or_else(|| ServerError::NotFoundSession(sid.to_string()))?;
        if state.db.get_bot_by_session_id(sid)?.is_some() {
            return Err(ServerError::BadRequest(format!(
                "session {sid} is a persistent bot backing session and cannot be combined"
            )));
        }
        if rec.status == SessionStatus::Running {
            return Err(ServerError::RunningSession(sid.to_string()));
        }
        if active_handoff(sid).is_some() {
            return Err(ServerError::SessionBusy(format!(
                "session {sid} has an active handoff"
            )));
        }
        if let Some(existing) = active_combine(sid) {
            return Err(ServerError::SessionLocked(format!(
                "session {sid} is already locked by combine job {}",
                existing.job_id
            )));
        }
        records.push(rec);
    }

    let project_id = records[0].project_id.clone();
    if records.iter().any(|r| r.project_id != project_id) {
        return Err(ServerError::BadRequest(
            "all sessions to combine must belong to the same project".into(),
        ));
    }

    // Target workspace: shared workspace if all sources share one; otherwise primary workspace.
    let distinct_ws: BTreeSet<Option<&str>> = records
        .iter()
        .map(|r| r.workspace_id.as_deref())
        .collect();
    let workspace_id = if distinct_ws.len() == 1 {
        records[0].workspace_id.clone()
    } else {
        state
            .db
            .ensure_primary_workspace(&project_id)
            .ok()
            .map(|ws| ws.id)
    };

    // Sort source sessions chronologically by created_at (tie-break by UUID).
    records.sort_by(|a, b| a.created_at.cmp(&b.created_at).then_with(|| a.id.0.cmp(&b.id.0)));
    let ordered_ids: Vec<SessionId> = records.iter().map(|r| r.id).collect();
    let items: Vec<NewCombineJobItem> = records
        .iter()
        .enumerate()
        .map(|(pos, rec)| NewCombineJobItem {
            session_id: rec.id,
            position: pos as i64,
            session_title: rec
                .title
                .as_deref()
                .map(str::trim)
                .filter(|t| !t.is_empty())
                .unwrap_or("Untitled session")
                .to_string(),
            session_created_at: rec.created_at.to_rfc3339(),
        })
        .collect();

    let title = req
        .title
        .map(|t| t.trim().to_string())
        .filter(|t| !t.is_empty());
    let model = resolve_combine_model(&state, &ordered_ids);
    if model.is_none() {
        return Err(crate::utility_choice::needed(&state, &ordered_ids));
    }
    let job_id = Uuid::new_v4().to_string();

    let created = state.db.create_combine_job(
        &NewCombineJob {
            id: job_id.clone(),
            project_id: project_id.clone(),
            workspace_id,
            title,
            model,
            delete_sources: req.delete_sources,
            save_memory: req.save_memory,
        },
        &items,
    )?;

    let total = created.total_count();
    register_combine_locks(
        &ordered_ids,
        ActiveCombine {
            job_id: job_id.clone(),
            stage: CombineJobStatus::Summarizing.as_str().to_string(),
            completed: 0,
            total,
            status: CombineJobStatus::Summarizing.as_str().to_string(),
            error: None,
        },
    );
    emit_combine_updated(
        &state,
        &job_id,
        &project_id,
        CombineJobStatus::Summarizing.as_str(),
        0,
        total,
        &ordered_ids,
        None,
        None,
    );

    spawn_combine_job(state, job_id);

    Ok((StatusCode::CREATED, Json(CombineJobView::from(created))))
}

async fn list_combines(State(state): State<AppState>) -> Result<Json<Vec<CombineJobView>>, ServerError> {
    let jobs = state
        .db
        .list_active_combine_jobs()?
        .into_iter()
        .map(CombineJobView::from)
        .collect();
    Ok(Json(jobs))
}

async fn resume_combine(
    State(state): State<AppState>,
    AxumPath(job_id): AxumPath<String>,
) -> Result<Json<CombineJobView>, ServerError> {
    let data = state
        .db
        .get_combine_job(&job_id)?
        .ok_or_else(|| ServerError::BadRequest(format!("combine job not found: {job_id}")))?;
    if !data.job.status.is_resumable() {
        return Err(ServerError::BadRequest(format!(
            "combine job {job_id} is in status '{}' and cannot be resumed",
            data.job.status.as_str()
        )));
    }
    spawn_combine_job(state.clone(), job_id.clone());
    let updated = state
        .db
        .get_combine_job(&job_id)?
        .ok_or_else(|| ServerError::BadRequest(format!("combine job not found: {job_id}")))?;
    Ok(Json(CombineJobView::from(updated)))
}

async fn cancel_combine(
    State(state): State<AppState>,
    AxumPath(job_id): AxumPath<String>,
) -> Result<Json<CancelCombineResponse>, ServerError> {
    cancel_and_remove_token(&job_id);
    let existing = state.db.get_combine_job(&job_id)?;
    let session_ids = existing
        .as_ref()
        .map(CombineJobWithItems::session_ids)
        .unwrap_or_default();
    let deleted = state.db.delete_combine_job(&job_id)?;
    release_combine_locks(&session_ids);
    if deleted || !session_ids.is_empty() {
        emit_combine_removed(&state, &job_id, &session_ids);
    }
    Ok(Json(CancelCombineResponse {
        cancelled: deleted,
        job_id,
        unlocked_session_ids: session_ids,
    }))
}

#[cfg(test)]
#[path = "routes_combine_tests.rs"]
mod routes_combine_tests;
