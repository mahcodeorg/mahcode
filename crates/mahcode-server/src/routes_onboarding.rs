//! HTTP routes of the first-launch flow.

use std::time::Duration;

use axum::extract::{Query, State};
use axum::routing::{get, post};
use axum::{Json, Router};
use chrono::Utc;
use mahcode_agent::RetryPolicy;
use mahcode_agent::utility_queue::Urgency;
use mahcode_core::{Message, SessionId};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::dispatch_handoff::HANDOFF_MODEL_PREF_KEY;
use crate::engine_status::STATUSES;
use crate::error::ServerError;
use crate::onboarding::{self, Engine, Listing, Progress};
use crate::utility_model::{require_api_model, utility_call};
use crate::{AppState, ProjectRecord};

const CHECK_TIMEOUT: Duration = Duration::from_secs(45);
const MAX_ERROR_CHARS: usize = 300;

pub(crate) fn onboarding_routes() -> Router<AppState> {
    Router::new()
        .route("/api/onboarding", get(read).put(write))
        .route("/api/onboarding/setup", get(setup))
        .route("/api/onboarding/check-model", post(check_model))
        .route("/api/onboarding/folders", get(folders))
        .route("/api/onboarding/project", post(create_project))
}

async fn read(State(state): State<AppState>) -> Result<Json<Progress>, ServerError> {
    Ok(Json(onboarding::progress(&state.db)?))
}

#[derive(Debug, Deserialize)]
struct SaveRequest {
    state: String,
}

async fn write(
    State(state): State<AppState>,
    Json(payload): Json<SaveRequest>,
) -> Result<Json<Progress>, ServerError> {
    onboarding::save(&state.db, &payload.state)?;
    Ok(Json(onboarding::progress(&state.db)?))
}

#[derive(Debug, Serialize)]
struct Setup {
    engines: Vec<Engine>,
    /// The model new chats use when none is picked.
    default_model: Option<String>,
    utility_model: Option<String>,
    free_models: Vec<String>,
}

async fn setup(State(state): State<AppState>) -> Result<Json<Setup>, ServerError> {
    let check = STATUSES.begin();
    let engines = onboarding::engines().await;
    STATUSES.record(check.ticket, &engines);
    Ok(Json(Setup {
        engines,
        default_model: state.default_model.clone(),
        utility_model: state.db.get_preference(HANDOFF_MODEL_PREF_KEY)?,
        free_models: onboarding::free_models(|id| state.model_is_available(id)),
    }))
}

#[derive(Debug, Deserialize)]
struct CheckRequest {
    model: String,
}

#[derive(Debug, Serialize)]
struct CheckResult {
    ok: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<String>,
}

/// Ask `model` for one word, to show whether it answers before it is chosen.
async fn check_model(
    State(state): State<AppState>,
    Json(payload): Json<CheckRequest>,
) -> Result<Json<CheckResult>, ServerError> {
    let model = payload.model.trim();
    require_api_model(model, "The utility model")?;
    if !state.model_is_available(model) {
        return Err(ServerError::BadRequest(format!(
            "model '{model}' is not configured"
        )));
    }
    let message = Message::user(SessionId(Uuid::new_v4()), "Reply with the word ok.");
    let reply = utility_call(&state, model, vec![message])?
        .effort(None)
        .retry(RetryPolicy::new(0))
        .urgency(Urgency::waiting())
        .idle_timeout(CHECK_TIMEOUT)
        .attempt_timeout(CHECK_TIMEOUT)
        .run(|_| {})
        .await;
    let error = reply.err().map(|error| {
        let text = match error {
            mahcode_agent::utility::UtilityError::Provider(error) => error.to_string(),
            mahcode_agent::utility::UtilityError::Empty => "it sent an empty reply".into(),
            mahcode_agent::utility::UtilityError::Cancelled => "the check was stopped".into(),
        };
        text.chars().take(MAX_ERROR_CHARS).collect()
    });
    Ok(Json(CheckResult {
        ok: error.is_none(),
        error,
    }))
}

#[derive(Debug, Deserialize)]
struct FoldersQuery {
    path: Option<String>,
}

async fn folders(Query(query): Query<FoldersQuery>) -> Result<Json<Listing>, ServerError> {
    let listing = tokio::task::spawn_blocking(move || {
        let home = onboarding::home_dir()?;
        let path = match query.path.as_deref() {
            #[cfg(windows)]
            Some("") => std::path::PathBuf::new(),
            Some(typed) if !typed.trim().is_empty() => onboarding::existing_folder(typed, &home)?,
            _ => home,
        };
        onboarding::list_folders(&path)
    })
    .await
    .map_err(|error| ServerError::Io(std::io::Error::other(error)))??;
    Ok(Json(listing))
}

#[derive(Debug, Deserialize)]
struct ProjectRequest {
    name: String,
    /// An existing folder; absent makes a new one in `~/mahcode-projects`.
    path: Option<String>,
}

#[derive(Debug, Serialize)]
struct ProjectResponse {
    project: ProjectRecord,
    is_git: bool,
}

/// Register the first project. A folder that is one already is reused.
async fn create_project(
    State(state): State<AppState>,
    Json(payload): Json<ProjectRequest>,
) -> Result<Json<ProjectResponse>, ServerError> {
    let typed = payload
        .path
        .as_deref()
        .filter(|p| !p.trim().is_empty())
        .map(|p| crate::project_path::unquote(p).to_string());
    let name_for_folder = payload.name.clone();
    let (path, created_new) = tokio::task::spawn_blocking(move || -> Result<_, ServerError> {
        let home = onboarding::home_dir()?;
        match typed {
            Some(typed) => Ok((onboarding::existing_folder(&typed, &home)?, false)),
            None => {
                let path = onboarding::new_folder(&home.join("mahcode-projects"), &name_for_folder)?;
                Ok((onboarding::strip_verbatim_prefix(path), true))
            }
        }
    })
    .await
    .map_err(|error| ServerError::Io(std::io::Error::other(error)))??;
    if created_new {
        onboarding::git_init(&path).await;
    }
    let path_for_git = path.clone();
    let is_git = tokio::task::spawn_blocking(move || onboarding::has_git(&path_for_git))
        .await
        .map_err(|error| ServerError::Io(std::io::Error::other(error)))?;
    let text = path.to_string_lossy().into_owned();
    let existing = state
        .db
        .list_projects()?
        .into_iter()
        .find(|p| p.path == text);
    let project = match existing {
        Some(project) => {
            if state.db.is_personal_project(&project.id)? {
                return Err(ServerError::BadRequest(
                    "That folder belongs to a personal bot. Choose another one.".into(),
                ));
            }
            project
        }
        None => {
            let name = match payload.name.trim() {
                "" => path
                    .file_name()
                    .map_or_else(|| text.clone(), |n| n.to_string_lossy().into_owned()),
                name => name.to_string(),
            };
            let project = ProjectRecord {
                id: Uuid::new_v4().to_string(),
                path: text,
                name,
                created_at: Utc::now(),
            };
            state.db.insert_project(&project)?;
            project
        }
    };
    Ok(Json(ProjectResponse { project, is_git }))
}

#[cfg(test)]
#[path = "routes_onboarding_tests.rs"]
mod tests;
