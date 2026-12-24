//! `GET /api/avatars-3d/{id}/model`: the model of one catalog character.

use std::sync::Arc;

use axum::extract::Path;
use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::Router;

use super::store::{ModelError, ModelStore, default_store};
use crate::AppState;
use crate::routes_bots::err_resp;

pub(crate) async fn model_response(store: Arc<ModelStore>, id: &str) -> Response {
    match store.load(id).await {
        Ok(bytes) => (
            [
                (header::CONTENT_TYPE, "model/gltf-binary"),
                (header::CACHE_CONTROL, "private, max-age=86400"),
            ],
            bytes,
        )
            .into_response(),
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

async fn model(Path(id): Path<String>) -> Response {
    match default_store() {
        Some(store) => model_response(store, &id).await,
        None => err_resp(StatusCode::NOT_FOUND, "unknown_model", "no 3D characters"),
    }
}

pub(crate) fn router() -> Router<AppState> {
    Router::new().route("/api/avatars-3d/{id}/model", get(model))
}
