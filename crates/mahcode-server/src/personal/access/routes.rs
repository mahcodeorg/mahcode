//! The app's side: what a bot can use, its requests, and the owner's answers.
//! Nothing here is reachable by a model: there is no tool for it.

use std::path::Path as FsPath;

use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::{delete, get, post, put};
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::AppState;
use crate::db_bots::BotRecord;
use crate::personal::BotKind;
use crate::routes_bots::err_resp;
use crate::telegram::TelegramHandle;

use super::requests::{Answer, Refused};
use super::{announce, folders, requests};

/// Requests shown: the waiting ones and the latest answers.
const SHOWN: usize = 50;

fn invalid(message: impl Into<String>) -> Response {
    err_resp(StatusCode::UNPROCESSABLE_ENTITY, "invalid_folder", message)
}

fn internal(error: impl std::fmt::Display) -> Response {
    err_resp(
        StatusCode::INTERNAL_SERVER_ERROR,
        "internal_error",
        error.to_string(),
    )
}

fn personal(state: &AppState, id: &str) -> Result<BotRecord, Box<Response>> {
    state
        .db
        .get_bot(id)
        .map_err(|error| Box::new(internal(error)))?
        .filter(|bot| bot.kind == BotKind::Personal)
        .ok_or_else(|| {
            let missing = "no such personal bot";
            Box::new(err_resp(StatusCode::NOT_FOUND, "not_found", missing))
        })
}

/// Everything the app shows about one bot's access.
fn view(state: &AppState, bot: &BotRecord) -> Response {
    let (folders, requests) = match (
        state.db.bot_folders(&bot.id),
        state.db.access_requests(&bot.id, SHOWN),
    ) {
        (Ok(folders), Ok(requests)) => (folders, requests),
        (Err(error), _) | (_, Err(error)) => return internal(error),
    };
    let folders: Vec<Value> = folders
        .iter()
        .map(|folder| {
            let available = folders::still_there(state, folder)
                && folders::refusal(state, &bot.id, FsPath::new(&folder.path)).is_none();
            json!({
                "id": folder.id,
                "path": folder.path,
                "write": folder.write,
                "created_at": folder.created_at,
                "available": available,
            })
        })
        .collect();
    let send_to = state.db.access_via(&bot.id).unwrap_or_default();
    let options = TelegramHandle::access_options(state, &bot.id);
    // A choice that no longer works is shown as the default it falls back to.
    let send_to = send_to.filter(|id| options.iter().any(|o| o.bot_id == *id));
    Json(json!({
        "folder": folders::own_folder(state, &bot.id),
        "folders": folders,
        "requests": requests,
        "send_to": send_to,
        "send_options": options,
        "telegram": TelegramHandle::can_tell_owner(state),
    }))
    .into_response()
}

async fn show(State(state): State<AppState>, Path(id): Path<String>) -> Response {
    match personal(&state, &id) {
        Ok(bot) => view(&state, &bot),
        Err(response) => *response,
    }
}

#[derive(Debug, Deserialize)]
struct AddFolder {
    path: String,
    #[serde(default)]
    write: bool,
}

fn is_full_folder_path(raw: &str) -> bool {
    #[cfg(windows)]
    {
        FsPath::new(raw).is_absolute()
            || raw == "~"
            || raw.starts_with("~/")
            || raw.starts_with(r"~\")
    }
    #[cfg(not(windows))]
    {
        raw.starts_with('/') || raw == "~" || raw.starts_with("~/")
    }
}

async fn add(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(body): Json<AddFolder>,
) -> Response {
    let bot = match personal(&state, &id) {
        Ok(bot) => bot,
        Err(response) => return *response,
    };
    let Some(own) = folders::own_folder(&state, &bot.id) else {
        return invalid("This bot's own folder is missing.");
    };
    let raw = body.path.trim();
    if !is_full_folder_path(raw) {
        return invalid("Give the folder's full path.");
    }
    let asked = requests::asked_folder(&own, raw);
    let path = match asked {
        Ok(path) => path,
        Err(message) => return invalid(format!("Can't add it: {message}.")),
    };
    if mahcode_core::platform::path_is_within(&path, &own) {
        return invalid("That is already inside its own folder.");
    }
    if let Some(why) = folders::refusal(&state, &bot.id, &path) {
        return invalid(format!("This folder can't be shared, because {why}."));
    }
    let shared = folders::usable(&state, &bot.id);
    if let Some(wider) = folders::covering(&shared, &path, body.write)
        && wider.path != path
    {
        return invalid(format!(
            "It can already use this through {}.",
            wider.path.display()
        ));
    }
    let added = folders::insert(&state.db.lock(), &bot.id, &path, body.write, true);
    if let Err(error) = added {
        return internal(error);
    }
    requests::settle_covered(&state, &bot);
    announce(&state, &bot);
    view(&state, &bot)
}

async fn remove(
    State(state): State<AppState>,
    Path((id, folder)): Path<(String, String)>,
) -> Response {
    let bot = match personal(&state, &id) {
        Ok(bot) => bot,
        Err(response) => return *response,
    };
    match folders::remove(&state, &bot.id, &folder) {
        Ok(true) => {
            announce(&state, &bot);
            view(&state, &bot)
        }
        Ok(false) => err_resp(StatusCode::NOT_FOUND, "not_found", "it was already removed"),
        Err(error) => internal(error),
    }
}

#[derive(Debug, Deserialize)]
struct SendTo {
    bot_id: Option<String>,
}

async fn send_to(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(body): Json<SendTo>,
) -> Response {
    let bot = match personal(&state, &id) {
        Ok(bot) => bot,
        Err(response) => return *response,
    };
    if let Some(via) = body.bot_id.as_deref()
        && !TelegramHandle::access_options(&state, &bot.id)
            .iter()
            .any(|o| o.bot_id == via)
    {
        return err_resp(
            StatusCode::UNPROCESSABLE_ENTITY,
            "invalid_bot",
            "That bot can't reach you on Telegram.",
        );
    }
    if let Err(error) = state.db.set_access_via(&bot.id, body.bot_id.as_deref()) {
        return internal(error);
    }
    announce(&state, &bot);
    view(&state, &bot)
}

#[derive(Debug, Deserialize)]
struct Reply {
    answer: Answer,
}

async fn answer(
    State(state): State<AppState>,
    Path((id, request)): Path<(String, String)>,
    Json(body): Json<Reply>,
) -> Response {
    let bot = match personal(&state, &id) {
        Ok(bot) => bot,
        Err(response) => return *response,
    };
    let own = state
        .db
        .access_request(&request)
        .map(|r| r.filter(|r| r.bot_id == bot.id));
    let gone = || err_resp(StatusCode::NOT_FOUND, "not_found", "no such request");
    match own {
        Ok(Some(_)) => {}
        Ok(None) => return gone(),
        Err(error) => return internal(error),
    }
    match requests::decide(&state, &request, body.answer) {
        Ok(_) => view(&state, &bot),
        Err(Refused::Unknown) => gone(),
        Err(Refused::Closed(_)) => err_resp(
            StatusCode::CONFLICT,
            "already_answered",
            "That was already answered.",
        ),
        Err(Refused::NotShareable) => err_resp(
            StatusCode::CONFLICT,
            "not_shareable",
            "That folder changed or can't be shared, so no access was given.",
        ),
        Err(Refused::Failed) => internal("could not save the answer"),
    }
}

pub(crate) fn router() -> Router<AppState> {
    Router::new()
        .route("/api/bots/{id}/access", get(show))
        .route("/api/bots/{id}/access/folders", post(add))
        .route("/api/bots/{id}/access/folders/{folder_id}", delete(remove))
        .route("/api/bots/{id}/access/send-to", put(send_to))
        .route("/api/bots/{id}/access/requests/{request_id}", post(answer))
}
