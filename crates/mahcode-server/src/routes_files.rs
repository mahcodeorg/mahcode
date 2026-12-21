//! HTTP route for workspace file mentions (`GET /api/workspaces/{id}/files`, §4.6).

use std::path::PathBuf;
use std::sync::LazyLock;

use axum::Json;
use axum::Router;
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::routing::get;
use serde::Deserialize;

use crate::AppState;
use crate::files_index::{FileMatch, FilesIndexCache, clamp_limit, search_entries};
use crate::routes_git_review::{ApiError, load_workspace};

static FILES_CACHE: LazyLock<FilesIndexCache> = LazyLock::new(FilesIndexCache::new);

#[derive(Debug, Deserialize)]
pub struct FilesQuery {
    #[serde(default)]
    pub q: Option<String>,
    #[serde(default)]
    pub limit: Option<usize>,
}

/// `GET /api/workspaces/{id}/files`
pub async fn get_workspace_files(
    State(state): State<AppState>,
    Path(workspace_id): Path<String>,
    Query(query): Query<FilesQuery>,
) -> Result<Json<Vec<FileMatch>>, ApiError> {
    let ws = load_workspace(&state, &workspace_id)?;
    let root = PathBuf::from(&ws.path);
    if !root.is_dir() {
        return Err(ApiError::new(
            StatusCode::NOT_FOUND,
            "workspace_path_missing",
            Some(format!("workspace directory does not exist: {}", ws.path)),
        ));
    }

    let limit = clamp_limit(query.limit);
    let q = query.q;
    let matches = tokio::task::spawn_blocking(move || {
        let entries = FILES_CACHE.get_or_build(&workspace_id, &root);
        search_entries(&entries, q.as_deref(), limit)
    })
    .await
    .map_err(|err| {
        ApiError::new(
            StatusCode::INTERNAL_SERVER_ERROR,
            "internal_error",
            Some(format!("file index task failed: {err}")),
        )
    })?;

    Ok(Json(matches))
}

pub fn router() -> Router<AppState> {
    Router::new().route("/api/workspaces/{id}/files", get(get_workspace_files))
}
