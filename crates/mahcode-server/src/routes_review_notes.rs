//! HTTP routes for per-workspace review notes (§4.2).

use std::collections::HashSet;

use axum::Json;
use axum::Router;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::routing::{get, patch, post};
use mahcode_core::SessionId;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::AppState;
use crate::db_review_notes::{
    NewReviewNote, ReviewNotePatch, ReviewNoteRecord, ReviewNoteScope, now_ts,
};
use crate::git_runner::validate_repo_relative_path;
use crate::routes_git_review::{ApiError, load_workspace};
use crate::session_launch::{NewSession, create_session_in_project, spawn_user_turn};

#[derive(Debug, Deserialize)]
pub struct CreateReviewNoteRequest {
    pub path: String,
    #[serde(default)]
    pub start_line: Option<i64>,
    pub line: i64,
    pub scope: ReviewNoteScope,
    pub body: String,
}

#[derive(Debug, Deserialize, Default)]
pub struct UpdateReviewNoteRequest {
    #[serde(default)]
    pub body: Option<String>,
    #[serde(default, deserialize_with = "deserialize_double_option")]
    pub start_line: Option<Option<i64>>,
    #[serde(default)]
    pub line: Option<i64>,
}

#[derive(Debug, Deserialize, Default)]
pub struct NewSessionSpec {
    #[serde(default)]
    pub model: Option<String>,
}

#[derive(Debug, Deserialize, Default)]
pub struct SendReviewNotesRequest {
    #[serde(default)]
    pub session_id: Option<String>,
    #[serde(default)]
    pub new_session: Option<NewSessionSpec>,
    #[serde(default)]
    pub note_ids: Option<Vec<String>>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SendReviewNotesResponse {
    pub session_id: String,
    pub sent_count: usize,
}

fn deserialize_double_option<'de, T, D>(deserializer: D) -> Result<Option<Option<T>>, D::Error>
where
    T: Deserialize<'de>,
    D: serde::Deserializer<'de>,
{
    Deserialize::deserialize(deserializer).map(Some)
}

fn validate_lines(start_line: Option<i64>, line: i64) -> Result<(), ApiError> {
    if line < 1 {
        return Err(ApiError::new(
            StatusCode::UNPROCESSABLE_ENTITY,
            "invalid_note",
            Some("line must be >= 1".to_string()),
        ));
    }
    if let Some(sl) = start_line
        && (sl < 1 || sl > line)
    {
        return Err(ApiError::new(
            StatusCode::UNPROCESSABLE_ENTITY,
            "invalid_note",
            Some("start_line must be >= 1 and <= line".to_string()),
        ));
    }
    Ok(())
}

pub(crate) fn format_review_notes(notes: &[ReviewNoteRecord]) -> String {
    let mut blocks = Vec::with_capacity(notes.len());
    for note in notes {
        let line_line = match note.start_line {
            Some(start) if start != note.line => format!("Lines: {start}-{}", note.line),
            _ => format!("Line: {}", note.line),
        };
        blocks.push(format!(
            "File: {}\n{line_line}\nNote: \"{}\"",
            note.path,
            note.body.trim()
        ));
    }
    format!("Review notes on the current changes:\n\n{}", blocks.join("\n\n"))
}

/// `GET /api/workspaces/{id}/notes`
pub async fn list_workspace_notes(
    State(state): State<AppState>,
    Path(workspace_id): Path<String>,
) -> Result<Json<Vec<ReviewNoteRecord>>, ApiError> {
    let _ws = load_workspace(&state, &workspace_id)?;
    let notes = state.db.list_review_notes(&workspace_id).map_err(|e| {
        ApiError::new(
            StatusCode::INTERNAL_SERVER_ERROR,
            "internal_error",
            Some(e.to_string()),
        )
    })?;
    Ok(Json(notes))
}

/// `POST /api/workspaces/{id}/notes`
pub async fn create_workspace_note(
    State(state): State<AppState>,
    Path(workspace_id): Path<String>,
    Json(req): Json<CreateReviewNoteRequest>,
) -> Result<Json<ReviewNoteRecord>, ApiError> {
    let _ws = load_workspace(&state, &workspace_id)?;
    let path = validate_repo_relative_path(&req.path)?;
    validate_lines(req.start_line, req.line)?;
    let body = req.body.trim();
    if body.is_empty() {
        return Err(ApiError::new(
            StatusCode::UNPROCESSABLE_ENTITY,
            "invalid_note",
            Some("body must not be empty".to_string()),
        ));
    }
    let note = state
        .db
        .create_review_note(&NewReviewNote {
            workspace_id: &workspace_id,
            path,
            start_line: req.start_line,
            line: req.line,
            scope: req.scope,
            body,
        })
        .map_err(|e| {
            ApiError::new(
                StatusCode::INTERNAL_SERVER_ERROR,
                "internal_error",
                Some(e.to_string()),
            )
        })?;
    Ok(Json(note))
}

/// `PATCH /api/notes/{id}`
pub async fn update_note(
    State(state): State<AppState>,
    Path(note_id): Path<String>,
    Json(req): Json<UpdateReviewNoteRequest>,
) -> Result<Json<ReviewNoteRecord>, ApiError> {
    let existing = state
        .db
        .get_review_note(&note_id)
        .map_err(|e| {
            ApiError::new(
                StatusCode::INTERNAL_SERVER_ERROR,
                "internal_error",
                Some(e.to_string()),
            )
        })?
        .ok_or_else(|| ApiError::new(StatusCode::NOT_FOUND, "note_not_found", None))?;

    let new_line = req.line.unwrap_or(existing.line);
    let new_start_line = req.start_line.unwrap_or(existing.start_line);
    validate_lines(new_start_line, new_line)?;

    let trimmed_body = match req.body.as_deref() {
        Some(raw) => {
            let t = raw.trim();
            if t.is_empty() {
                return Err(ApiError::new(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "invalid_note",
                    Some("body must not be empty".to_string()),
                ));
            }
            Some(t)
        }
        None => None,
    };

    let updated = state
        .db
        .update_review_note(
            &note_id,
            &ReviewNotePatch {
                body: trimmed_body,
                start_line: req.start_line,
                line: req.line,
            },
        )
        .map_err(|e| {
            ApiError::new(
                StatusCode::INTERNAL_SERVER_ERROR,
                "internal_error",
                Some(e.to_string()),
            )
        })?
        .ok_or_else(|| ApiError::new(StatusCode::NOT_FOUND, "note_not_found", None))?;

    Ok(Json(updated))
}

/// `DELETE /api/notes/{id}`
pub async fn delete_note(
    State(state): State<AppState>,
    Path(note_id): Path<String>,
) -> Result<Json<Value>, ApiError> {
    let deleted = state.db.delete_review_note(&note_id).map_err(|e| {
        ApiError::new(
            StatusCode::INTERNAL_SERVER_ERROR,
            "internal_error",
            Some(e.to_string()),
        )
    })?;
    if !deleted {
        return Err(ApiError::new(StatusCode::NOT_FOUND, "note_not_found", None));
    }
    Ok(Json(json!({ "deleted": true })))
}

/// `POST /api/workspaces/{id}/notes/send`
pub async fn send_workspace_notes(
    State(state): State<AppState>,
    Path(workspace_id): Path<String>,
    Json(req): Json<SendReviewNotesRequest>,
) -> Result<Json<SendReviewNotesResponse>, ApiError> {
    let (resp, _formatted) = send_workspace_notes_with(&state, &workspace_id, req, true).await?;
    Ok(Json(resp))
}

pub(crate) async fn send_workspace_notes_with(
    state: &AppState,
    workspace_id: &str,
    req: SendReviewNotesRequest,
    dispatch_turn: bool,
) -> Result<(SendReviewNotesResponse, String), ApiError> {
    let ws = load_workspace(state, workspace_id)?;
    let all_notes = state.db.list_review_notes(workspace_id).map_err(|e| {
        ApiError::new(
            StatusCode::INTERNAL_SERVER_ERROR,
            "internal_error",
            Some(e.to_string()),
        )
    })?;

    let notes_to_send: Vec<ReviewNoteRecord> = match &req.note_ids {
        Some(ids) => {
            let requested: HashSet<&str> = ids.iter().map(String::as_str).collect();
            let selected: Vec<ReviewNoteRecord> = all_notes
                .into_iter()
                .filter(|n| requested.contains(n.id.as_str()))
                .collect();
            if selected.len() != requested.len() {
                return Err(ApiError::new(
                    StatusCode::NOT_FOUND,
                    "note_not_found",
                    None,
                ));
            }
            selected
        }
        None => all_notes
            .into_iter()
            .filter(|n| n.sent_at.is_none())
            .collect(),
    };

    let (target_session_id, model) = if let Some(raw_id) = req.session_id.as_deref() {
        let sid = raw_id.parse::<SessionId>().map_err(|_| {
            ApiError::new(
                StatusCode::UNPROCESSABLE_ENTITY,
                "invalid_session_id",
                Some(format!("invalid session_id: {raw_id}")),
            )
        })?;
        let exists = state.db.get_session(&sid).map_err(|e| {
            ApiError::new(
                StatusCode::INTERNAL_SERVER_ERROR,
                "internal_error",
                Some(e.to_string()),
            )
        })?;
        if exists.is_none() {
            return Err(ApiError::new(
                StatusCode::NOT_FOUND,
                "session_not_found",
                None,
            ));
        }
        (sid, None)
    } else if let Some(spec) = req.new_session {
        let project = state
            .db
            .get_project_by_id(&ws.project_id)
            .map_err(|e| {
                ApiError::new(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "internal_error",
                    Some(e.to_string()),
                )
            })?
            .ok_or_else(|| ApiError::new(StatusCode::NOT_FOUND, "project_not_found", None))?;
        let session = create_session_in_project(
            state,
            NewSession {
                project: &project,
                agent: "coder",
                title: Some("Review notes".to_string()),
                model: spec.model.clone(),
                ttl_seconds: None,
                automation_id: None,
                owner_session_id: None,
            },
        )
        .map_err(|e| {
            ApiError::new(
                StatusCode::INTERNAL_SERVER_ERROR,
                "internal_error",
                Some(e.to_string()),
            )
        })?;
        (session.id, spec.model)
    } else {
        return Err(ApiError::new(
            StatusCode::UNPROCESSABLE_ENTITY,
            "session_required",
            Some("either session_id or new_session must be provided".to_string()),
        ));
    };

    if notes_to_send.is_empty() {
        return Ok((
            SendReviewNotesResponse {
                session_id: target_session_id.to_string(),
                sent_count: 0,
            },
            String::new(),
        ));
    }

    let formatted = format_review_notes(&notes_to_send);
    let sent_ids: Vec<String> = notes_to_send.iter().map(|n| n.id.clone()).collect();
    let sent_count = state
        .db
        .mark_review_notes_sent(workspace_id, &sent_ids, &now_ts())
        .map_err(|e| {
            ApiError::new(
                StatusCode::INTERNAL_SERVER_ERROR,
                "internal_error",
                Some(e.to_string()),
            )
        })?;

    if dispatch_turn {
        spawn_user_turn(state, target_session_id, formatted.clone(), model);
    }

    Ok((
        SendReviewNotesResponse {
            session_id: target_session_id.to_string(),
            sent_count,
        },
        formatted,
    ))
}

pub fn router() -> Router<AppState> {
    Router::new()
        .route(
            "/api/workspaces/{id}/notes",
            get(list_workspace_notes).post(create_workspace_note),
        )
        .route("/api/notes/{id}", patch(update_note).delete(delete_note))
        .route("/api/workspaces/{id}/notes/send", post(send_workspace_notes))
}
