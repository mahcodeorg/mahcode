//! `GET /api/avatars-3d/{id}/model`: the model of one catalog character.
//! `GET /api/avatars-3d/vrma/{clip}`: one allowlisted `.vrma` animation clip.

use std::sync::Arc;

use axum::extract::Path;
use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::Router;

use super::store::{ModelError, ModelStore, default_store};
use crate::AppState;
use crate::routes_bots::err_resp;

fn binary_response(bytes: Vec<u8>) -> Response {
    (
        [
            (header::CONTENT_TYPE, "model/gltf-binary"),
            (header::CACHE_CONTROL, "private, max-age=86400"),
        ],
        bytes,
    )
        .into_response()
}

pub(crate) async fn model_response(store: Arc<ModelStore>, id: &str) -> Response {
    match store.load(id).await {
        Ok(bytes) => binary_response(bytes),
        Err(error @ ModelError::Unknown) => {
            err_resp(StatusCode::NOT_FOUND, "unknown_model", error.to_string())
        }
        Err(error @ ModelError::Download(_)) => {
            err_resp(StatusCode::BAD_GATEWAY, "download_failed", error.to_string())
        }
        Err(error) => {
            err_resp(StatusCode::INTERNAL_SERVER_ERROR, "internal_error", error.to_string())
        }
    }
}

pub(crate) async fn vrma_response(store: Arc<ModelStore>, clip: &str) -> Response {
    match store.load_vrma(clip).await {
        Ok(bytes) => binary_response(bytes),
        Err(ModelError::Unknown) => {
            err_resp(StatusCode::NOT_FOUND, "unknown_animation", "unknown 3D animation")
        }
        Err(error @ ModelError::Download(_)) => {
            err_resp(StatusCode::BAD_GATEWAY, "download_failed", error.to_string())
        }
        Err(error) => {
            err_resp(StatusCode::INTERNAL_SERVER_ERROR, "internal_error", error.to_string())
        }
    }
}

async fn model(Path(id): Path<String>) -> Response {
    match default_store() {
        Some(store) => model_response(store, &id).await,
        None => err_resp(StatusCode::NOT_FOUND, "unknown_model", "no 3D characters"),
    }
}

async fn vrma(Path(clip): Path<String>) -> Response {
    match default_store() {
        Some(store) => vrma_response(store, &clip).await,
        None => err_resp(StatusCode::NOT_FOUND, "unknown_animation", "no 3D animations"),
    }
}

pub(crate) fn router() -> Router<AppState> {
    Router::new()
        .route("/api/avatars-3d/{id}/model", get(model))
        .route("/api/avatars-3d/vrma/{clip}", get(vrma))
}
