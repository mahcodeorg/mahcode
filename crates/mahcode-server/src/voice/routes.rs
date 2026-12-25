//! `/api/v1/speech-recognition`: the owner's speech model. Only the app changes
//! it (there is no tool for it). Where the audio goes is set on the computer
//! itself or over a direct connection; relay clients may look, download, delete
//! and test.

use std::sync::Arc;

use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Extension, Json, Router};
use serde_json::{Value, json};

use super::{Settings, Voice};
use crate::relay_client::RelayCaller;
use crate::routes::AppState;

type Speech = Option<Extension<Arc<dyn Voice>>>;
type Caller = Option<Extension<RelayCaller>>;

pub(crate) fn router() -> Router<AppState> {
    Router::new()
        .route("/api/v1/speech-recognition", get(status).put(configure))
        .route(
            "/api/v1/speech-recognition/model",
            post(download).delete(remove),
        )
        .route("/api/v1/speech-recognition/test", post(test))
}

fn error(status: StatusCode, code: &str, message: impl Into<String>) -> Response {
    let body = json!({ "error": code, "message": message.into() });
    (status, Json(body)).into_response()
}

fn service(speech: Speech) -> Result<Arc<dyn Voice>, Box<Response>> {
    speech.map(|Extension(speech)| speech).ok_or_else(|| {
        Box::new(error(
            StatusCode::SERVICE_UNAVAILABLE,
            "speech_unavailable",
            "speech recognition is not available",
        ))
    })
}

fn reply(speech: &dyn Voice, caller: &Caller) -> Response {
    let mut body = json!(speech.status());
    body["can_manage"] = caller.is_none().into();
    Json(body).into_response()
}

async fn status(speech: Speech, caller: Caller) -> Response {
    match service(speech) {
        Ok(speech) => reply(speech.as_ref(), &caller),
        Err(response) => *response,
    }
}

async fn configure(speech: Speech, caller: Caller, Json(body): Json<Value>) -> Response {
    if caller.is_some() {
        return error(
            StatusCode::FORBIDDEN,
            "relay_forbidden",
            "this operation is not available over the relay",
        );
    }
    let Ok(settings) = serde_json::from_value::<Settings>(body) else {
        return error(
            StatusCode::BAD_REQUEST,
            "bad_request",
            "these are not speech recognition settings",
        );
    };
    match service(speech) {
        Ok(speech) => match speech.configure(settings).await {
            Ok(()) => reply(speech.as_ref(), &caller),
            Err(why) => error(StatusCode::BAD_REQUEST, "bad_speech_settings", why),
        },
        Err(response) => *response,
    }
}

async fn download(speech: Speech, caller: Caller) -> Response {
    match service(speech) {
        Ok(speech) => {
            speech.start_download();
            reply(speech.as_ref(), &caller)
        }
        Err(response) => *response,
    }
}

async fn remove(speech: Speech, caller: Caller) -> Response {
    match service(speech) {
        Ok(speech) => match speech.delete().await {
            Ok(()) => reply(speech.as_ref(), &caller),
            Err(why) => {
                tracing::warn!(error = %why, "speech: could not delete the model");
                error(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "internal",
                    "the model could not be deleted",
                )
            }
        },
        Err(response) => *response,
    }
}

async fn test(speech: Speech) -> Response {
    match service(speech) {
        Ok(speech) => match speech.test().await {
            Ok((text, time)) => {
                Json(json!({ "text": text, "millis": time.as_millis() as u64 })).into_response()
            }
            Err(why) => error(StatusCode::CONFLICT, "speech_test_failed", why.to_string()),
        },
        Err(response) => *response,
    }
}
