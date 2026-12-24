//! HTTP routes for a bot's agent mailbox (`/api/bots/{id}/mailbox`).

use std::time::Instant;

use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde_json::json;

use crate::AppState;
use crate::db_bots::BotRecord;
use crate::mailbox::{self, MailboxError, MailboxInput};
use crate::mailbox_check::{self, Source};

fn err_resp(status: StatusCode, code: &str, message: impl Into<String>) -> Response {
    (
        status,
        Json(json!({ "error": code, "message": message.into() })),
    )
        .into_response()
}

fn mailbox_error(error: MailboxError) -> Response {
    match error {
        MailboxError::Invalid(code, message) => {
            err_resp(StatusCode::UNPROCESSABLE_ENTITY, code, message)
        }
        MailboxError::InUse(message) => err_resp(StatusCode::CONFLICT, "mailbox_in_use", message),
        MailboxError::Internal(message) => {
            err_resp(StatusCode::INTERNAL_SERVER_ERROR, "internal_error", message)
        }
    }
}

fn bot(state: &AppState, id: &str) -> Result<BotRecord, Box<Response>> {
    match state.db.get_bot(id) {
        Ok(Some(bot)) => Ok(bot),
        Ok(None) => Err(Box::new(err_resp(
            StatusCode::NOT_FOUND,
            "bot_not_found",
            "bot not found",
        ))),
        Err(error) => Err(Box::new(mailbox_error(error.into()))),
    }
}

async fn respond(state: &AppState, bot: &BotRecord) -> Response {
    match mailbox::info(state, bot).await {
        Ok(info) => Json(info).into_response(),
        Err(error) => mailbox_error(error),
    }
}

async fn read(State(state): State<AppState>, Path(id): Path<String>) -> Response {
    match bot(&state, &id) {
        Ok(bot) => respond(&state, &bot).await,
        Err(response) => *response,
    }
}

async fn write(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(input): Json<MailboxInput>,
) -> Response {
    let bot = match bot(&state, &id) {
        Ok(bot) => bot,
        Err(response) => return *response,
    };
    match mailbox::save(&state, &bot, input).await {
        Ok(()) => respond(&state, &bot).await,
        Err(error) => mailbox_error(error),
    }
}

async fn delete(State(state): State<AppState>, Path(id): Path<String>) -> Response {
    let bot = match bot(&state, &id) {
        Ok(bot) => bot,
        Err(response) => return *response,
    };
    match mailbox::remove(&state, &bot) {
        Ok(_) => respond(&state, &bot).await,
        Err(error) => mailbox_error(error),
    }
}

async fn check_now(State(state): State<AppState>, Path(id): Path<String>) -> Response {
    let bot = match bot(&state, &id) {
        Ok(bot) => bot,
        Err(response) => return *response,
    };
    let record = match state.db.mailbox_of_bot(&bot.id) {
        Ok(Some(record)) => record,
        Ok(None) => {
            return err_resp(
                StatusCode::NOT_FOUND,
                "no_mailbox",
                "this bot has no mailbox",
            );
        }
        Err(error) => return mailbox_error(error.into()),
    };
    // Its own task: a client that stops waiting must not abandon the check.
    let task_state = state.clone();
    let task = tokio::spawn(async move {
        let source = Source::Fetch {
            since: Instant::now(),
            scheduled: false,
        };
        mailbox_check::check(&task_state, &record.id, source).await
    });
    let report = match task.await {
        Ok(report) => report,
        Err(error) => return mailbox_error(MailboxError::Internal(error.to_string())),
    };
    match mailbox::info(&state, &bot).await {
        Ok(info) => Json(json!({ "summary": report.summary(), "info": info })).into_response(),
        Err(error) => mailbox_error(error),
    }
}

pub(crate) fn router() -> Router<AppState> {
    Router::new()
        .route(
            "/api/bots/{id}/mailbox",
            get(read).put(write).delete(delete),
        )
        .route("/api/bots/{id}/mailbox/check", post(check_now))
}
