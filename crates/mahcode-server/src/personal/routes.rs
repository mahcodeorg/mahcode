//! HTTP routes that only personal bots need. Everything else goes through the
//! bot routes.

use std::path::{Path, PathBuf};

use axum::extract::{Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use chrono::Utc;
use serde::Deserialize;
use serde_json::json;
use uuid::Uuid;

use crate::AppState;
use crate::db::ProjectRecord;
use crate::db_bots::BotRecord;
use crate::error::ServerError;
use crate::routes_bots::{CreateBotRequest, create_bot_in, err_resp, validate_name};

use super::permissions::{ALL, BotPermissions, Permission};

#[derive(Debug, Deserialize)]
pub struct CreatePersonalBotRequest {
    #[serde(flatten)]
    pub bot: CreateBotRequest,
    /// An existing folder; absent makes a new one.
    pub folder: Option<String>,
    pub permissions: Option<BotPermissions>,
    /// Who it belongs to, e.g. "Dad".
    pub belongs_to: Option<String>,
}

fn invalid(code: &str, message: impl Into<String>) -> Response {
    err_resp(StatusCode::UNPROCESSABLE_ENTITY, code, message)
}

/// `~/x` and absolute paths to an existing directory.
fn existing_folder(raw: &str) -> Result<PathBuf, String> {
    let expanded = match raw.strip_prefix("~/") {
        Some(rest) => std::env::var_os("HOME")
            .map(|home| PathBuf::from(home).join(rest))
            .ok_or("no home directory")?,
        None => PathBuf::from(raw),
    };
    if !expanded.is_absolute() {
        return Err("give the folder's full path".into());
    }
    let path = expanded.canonicalize().map_err(|_| "that folder does not exist".to_string())?;
    if !path.is_dir() {
        return Err("that is not a folder".into());
    }
    Ok(path)
}

async fn create(
    State(state): State<AppState>,
    Json(req): Json<CreatePersonalBotRequest>,
) -> Response {
    let name = match validate_name(&req.bot.name) {
        Ok(name) => name,
        Err((code, message)) => return invalid(code, message),
    };
    if let Some(owner) = req.belongs_to.as_deref()
        && let Err(message) = super::messages::validate_owner(owner)
    {
        return invalid("invalid_belongs_to", message);
    }
    let chosen = req.folder.as_deref().map(str::trim).filter(|f| !f.is_empty());
    let (folder, created) = match chosen {
        Some(raw) => match existing_folder(raw) {
            Ok(path) => (path, false),
            Err(message) => return invalid("invalid_folder", message),
        },
        None => {
            let Some(root) = super::home::default_root() else {
                return invalid("invalid_folder", "no home directory; choose a folder");
            };
            match super::home::create_new(&root, &name) {
                Ok(path) => (path, true),
                Err(error) => return invalid("invalid_folder", error.to_string()),
            }
        }
    };
    let response = create_in(&state, &name, &folder, created, req);
    // A folder made for a bot that was never created would only pile up.
    if created && response.status() != StatusCode::CREATED {
        let _ = std::fs::remove_dir(&folder);
    }
    response
}

fn create_in(
    state: &AppState,
    name: &str,
    folder: &Path,
    created: bool,
    req: CreatePersonalBotRequest,
) -> Response {
    let path = folder.to_string_lossy().into_owned();
    if matches!(state.db.find_project_by_directory(&path), Ok(Some(_))) {
        return err_resp(
            StatusCode::CONFLICT,
            "folder_in_use",
            "that folder is already a project or another bot's folder",
        );
    }
    let project = ProjectRecord {
        id: Uuid::new_v4().to_string(),
        path,
        name: name.to_string(),
        created_at: Utc::now(),
    };
    match state.db.insert_personal_project(&project) {
        Ok(()) => {}
        Err(ServerError::DuplicatePath(_)) => {
            return err_resp(
                StatusCode::CONFLICT,
                "folder_in_use",
                "that folder is already another bot's folder",
            );
        }
        Err(error) => {
            return err_resp(StatusCode::INTERNAL_SERVER_ERROR, "internal_error", error.to_string());
        }
    }
    let permissions = req.permissions.unwrap_or_else(BotPermissions::new_bot);
    super::lock::git::register(folder);
    let owner = req.belongs_to.as_deref().map(super::messages::validate_owner);
    let mut response = create_bot_in(state, &project, req.bot, Some((permissions, created)));
    if response.status() != StatusCode::CREATED {
        let _ = state.db.delete_project(&project.id);
    } else if let Some(Ok(owner)) = owner
        && !owner.is_empty()
        && let Ok(bots) = state.db.list_bots(Some(&project.id))
        && let Some(bot) = bots.into_iter().next()
    {
        if let Err(error) = state.db.set_bot_owner(&bot.id, &owner) {
            tracing::warn!(%error, "could not save who the bot belongs to");
        }
        // Answered with the name in it.
        let stats = state.db.session_message_stats().unwrap_or_default();
        let view = crate::routes_bots::build_bot_view(state, bot, &stats);
        response = (StatusCode::CREATED, Json(view)).into_response();
    }
    response
}

/// Delete a personal bot with its project. The folder stays unless the user
/// asked to delete it and mahcode made it.
pub(crate) async fn delete(state: &AppState, bot: &BotRecord, delete_folder: bool) -> Response {
    let folder = state.db.get_project_by_id(&bot.project_id).ok().flatten().map(|p| p.path);
    match crate::routes_projects::delete_project_sessions(state, &bot.project_id).await {
        Ok(_) => {}
        Err(ServerError::RunningSession(_)) => {
            return err_resp(
                StatusCode::CONFLICT,
                "bot_running",
                "cannot delete a bot while its session is running",
            );
        }
        Err(error) => {
            return err_resp(StatusCode::INTERNAL_SERVER_ERROR, "internal_error", error.to_string());
        }
    }
    if let Some(telegram) = crate::telegram::TelegramHandle::for_state(state) {
        telegram.personal().forget_bot(&bot.id);
    }
    if let Err(error) = state.db.delete_lock_blocks(&bot.id) {
        tracing::warn!(bot_id = %bot.id, %error, "failed to delete the refused-attempt list");
    }
    if let Err(error) = state.db.delete_bot_access(&bot.id) {
        tracing::warn!(bot_id = %bot.id, %error, "failed to delete the bot's folder access");
    }
    if let Err(error) = state.db.delete_schedules_for_bot(&bot.id) {
        tracing::warn!(bot_id = %bot.id, %error, "failed to delete bot-targeted schedules");
    }
    let _ = state.db.delete_bot(&bot.id);
    let _ = state.db.set_bot_owner(&bot.id, "");
    if let Err(error) = state.db.delete_project(&bot.project_id) {
        tracing::warn!(bot_id = %bot.id, %error, "failed to delete the bot's project");
    }
    state.terminals.kill_for_project(&bot.project_id);
    let mut folder_deleted = false;
    if delete_folder
        && bot.folder_created
        && let Some(folder) = folder.as_deref()
    {
        match std::fs::remove_dir_all(folder) {
            Ok(()) => folder_deleted = true,
            Err(error) => tracing::warn!(%folder, %error, "failed to delete the bot's folder"),
        }
    }
    (
        StatusCode::OK,
        Json(json!({ "deleted": true, "id": bot.id, "folder_deleted": folder_deleted, "folder": folder })),
    )
        .into_response()
}

#[derive(Debug, Default, Deserialize)]
pub struct PermissionsQuery {
    /// The model the notes are for.
    pub model: Option<String>,
}

/// The switches, their defaults, and what `model`'s engine cannot enforce.
async fn permissions(
    State(state): State<AppState>,
    Query(query): Query<PermissionsQuery>,
) -> Response {
    let model = crate::dispatch::resolve_configured_model(&state, query.model.as_deref())
        .ok()
        .or(query.model);
    let notes = super::engines::notes(model.as_deref());
    let locked_notes = super::engines::locked_notes(model.as_deref());
    let defaults = BotPermissions::new_bot();
    let list: Vec<_> = ALL
        .iter()
        .map(|p| {
            json!({
                "key": p.key(),
                "label": p.label(),
                "help": p.help(),
                "default": defaults.allows(*p),
                "requires": (*p == Permission::FilesElsewhere).then_some("files"),
                "note": notes.get(p.key()),
                "locked_note": locked_notes.get(p.key()),
                "needs_unlock": matches!(p, Permission::Mahcode | Permission::Mcp),
            })
        })
        .collect();
    Json(list).into_response()
}

pub(crate) fn router() -> Router<AppState> {
    Router::new()
        .route("/api/personal-bots", post(create))
        .route("/api/bot-permissions", get(permissions))
        .route("/api/bots/{id}/blocked", get(super::lock::blocks::list))
        .merge(super::access::routes::router())
}
