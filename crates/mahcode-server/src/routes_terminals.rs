//! Terminal REST and WebSocket routes for `mahcode-server`.
//!
//! - `GET    /api/projects/{id}/terminals`  -> `Json<Vec<TerminalRecord>>`
//! - `POST   /api/projects/{id}/terminals`  -> `201 Created` + `Json<TerminalRecord>`
//! - `PATCH  /api/terminals/{id}`           -> `Json<TerminalRecord>`
//! - `DELETE /api/terminals/{id}`           -> `204 No Content`
//! - `GET    /api/terminals/{id}/history`   -> `{ "text": String, "bytes": usize }`
//! - `GET    /api/terminals/{id}/ws`        -> WebSocket PTY stream

use axum::Router;
use axum::extract::ws::{Message, WebSocket};
use axum::extract::{Path, State, WebSocketUpgrade};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Json, Response};
use axum::routing::{get, patch};
use futures_util::StreamExt;
use serde::{Deserialize, Serialize};
use serde_json::json;
use tokio::sync::broadcast::error::RecvError;

use crate::AppState;
use crate::error::ServerError;
use crate::terminals::{TerminalRecord, TerminalStatus};

/// Routes merged into the main router.
pub(crate) fn terminal_routes() -> Router<AppState> {
    Router::new()
        .route(
            "/api/projects/{id}/terminals",
            get(list_terminals).post(create_terminal),
        )
        .route(
            "/api/terminals/{id}",
            patch(update_terminal).delete(delete_terminal),
        )
        .route("/api/terminals/{id}/history", get(terminal_history))
        .route("/api/terminals/{id}/ws", get(terminal_ws_handler))
}

fn not_found(message: impl Into<String>) -> Response {
    (StatusCode::NOT_FOUND, Json(json!({ "error": message.into() }))).into_response()
}

#[derive(Debug, Default, Deserialize)]
pub struct CreateTerminalRequest {
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub cols: Option<u16>,
    #[serde(default)]
    pub rows: Option<u16>,
    #[serde(default)]
    pub save_history: Option<bool>,
    /// Folder to start in: the project's, or one of its worktrees. Absent is
    /// the project's folder.
    #[serde(default)]
    pub cwd: Option<String>,
}

#[derive(Debug, Default, Deserialize)]
pub struct UpdateTerminalRequest {
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub save_history: Option<bool>,
}

#[derive(Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct TerminalHistoryResponse {
    pub text: String,
    pub bytes: usize,
}

#[derive(Debug, Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
enum TerminalWsControl {
    Resize { cols: u16, rows: u16 },
    Ping,
}

async fn list_terminals(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<Vec<TerminalRecord>>, ServerError> {
    if state.db.get_project_by_id(&id)?.is_none() {
        return Err(ServerError::NotFoundProject(id));
    }
    Ok(Json(state.terminals.list(&id)))
}

async fn create_terminal(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(payload): Json<CreateTerminalRequest>,
) -> Result<(StatusCode, Json<TerminalRecord>), ServerError> {
    let project = state
        .db
        .get_project_by_id(&id)?
        .ok_or_else(|| ServerError::NotFoundProject(id.clone()))?;
    let cwd = terminal_cwd(&state, &project, payload.cwd.as_deref())?;
    let record = state.terminals.create(
        &project.id,
        &cwd,
        payload.title,
        payload.cols.unwrap_or(80),
        payload.rows.unwrap_or(24),
        payload.save_history.unwrap_or(true),
    )?;
    Ok((StatusCode::CREATED, Json(record)))
}

/// `requested` when it is a folder this project works in.
fn terminal_cwd(
    state: &AppState,
    project: &crate::ProjectRecord,
    requested: Option<&str>,
) -> Result<String, ServerError> {
    let Some(dir) = requested.filter(|dir| !dir.is_empty() && *dir != project.path) else {
        return Ok(project.path.clone());
    };
    let workspaces = state.db.list_workspaces(&project.id, true, true)?;
    let known = workspaces.iter().any(|w| w.path == dir)
        || state
            .db
            .list_sessions(Some(&project.id))?
            .iter()
            .any(|s| s.working_dir.as_deref() == Some(dir));
    if !known {
        return Err(ServerError::BadRequest(format!(
            "'{dir}' is not a folder of this project."
        )));
    }
    if !std::path::Path::new(dir).is_dir() {
        return Err(ServerError::BadRequest(format!("The folder '{dir}' does not exist.")));
    }
    Ok(dir.to_string())
}

async fn update_terminal(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(payload): Json<UpdateTerminalRequest>,
) -> Response {
    if state.terminals.get(&id).is_none() {
        return not_found(format!("terminal not found: {id}"));
    }
    if let Some(title) = payload.title {
        if state.terminals.rename(&id, title).is_none() {
            return not_found(format!("terminal not found: {id}"));
        }
    }
    if let Some(save_history) = payload.save_history {
        if state.terminals.set_save_history(&id, save_history).is_none() {
            return not_found(format!("terminal not found: {id}"));
        }
    }
    match state.terminals.get(&id) {
        Some(record) => Json(record).into_response(),
        None => not_found(format!("terminal not found: {id}")),
    }
}

async fn delete_terminal(State(state): State<AppState>, Path(id): Path<String>) -> Response {
    if state.terminals.kill(&id) {
        StatusCode::NO_CONTENT.into_response()
    } else {
        not_found(format!("terminal not found: {id}"))
    }
}

async fn terminal_history(State(state): State<AppState>, Path(id): Path<String>) -> Response {
    let terminals = state.terminals.clone();
    let lookup = tokio::task::spawn_blocking(move || terminals.read_history(&id));
    match lookup.await {
        Ok(Some(bytes)) => {
            let len = bytes.len();
            let text = String::from_utf8_lossy(&bytes).into_owned();
            Json(TerminalHistoryResponse { text, bytes: len }).into_response()
        }
        Ok(None) => not_found("terminal not found"),
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": e.to_string() })),
        )
            .into_response(),
    }
}

async fn terminal_ws_handler(
    ws: WebSocketUpgrade,
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Response {
    if state.terminals.get(&id).is_none() {
        return not_found(format!("terminal not found: {id}"));
    }
    ws.protocols([crate::cors::WS_PROTOCOL])
        .max_message_size(crate::ws::MAX_WS_MESSAGE_BYTES)
        .max_frame_size(crate::ws::MAX_WS_MESSAGE_BYTES)
        .on_upgrade(move |socket| terminal_ws_task(socket, state, id))
        .into_response()
}

async fn terminal_ws_task(mut socket: WebSocket, state: AppState, id: String) {
    let Some((snapshot, mut rx, initial_status)) = state.terminals.subscribe(&id) else {
        return;
    };
    let Some(mut status_rx) = state.terminals.watch_status(&id) else {
        return;
    };

    if !snapshot.is_empty() && socket.send(Message::Binary(snapshot.into())).await.is_err() {
        return;
    }

    if let TerminalStatus::Exited { code } = initial_status {
        let exit_frame = json!({ "type": "exit", "code": code }).to_string();
        let _ = socket.send(Message::Text(exit_frame.into())).await;
        return;
    }

    loop {
        tokio::select! {
            chunk = rx.recv() => {
                match chunk {
                    Ok(bytes) => {
                        if socket.send(Message::Binary(bytes.into())).await.is_err() {
                            break;
                        }
                    }
                    Err(RecvError::Lagged(_)) => continue,
                    Err(RecvError::Closed) => break,
                }
            }
            changed = status_rx.changed() => {
                if changed.is_err() {
                    break;
                }
                let status = status_rx.borrow().clone();
                if let TerminalStatus::Exited { code } = status {
                    while let Ok(bytes) = rx.try_recv() {
                        if socket.send(Message::Binary(bytes.into())).await.is_err() {
                            return;
                        }
                    }
                    let exit_frame = json!({ "type": "exit", "code": code }).to_string();
                    let _ = socket.send(Message::Text(exit_frame.into())).await;
                    break;
                }
            }
            inbound = socket.next() => {
                match inbound {
                    Some(Ok(Message::Binary(data))) => {
                        let _ = state.terminals.write(&id, &data);
                    }
                    Some(Ok(Message::Text(text))) => {
                        let s = text.as_str();
                        if s.starts_with('{') {
                            match serde_json::from_str::<TerminalWsControl>(s) {
                                Ok(TerminalWsControl::Resize { cols, rows }) => {
                                    let _ = state.terminals.resize(&id, cols, rows);
                                    continue;
                                }
                                Ok(TerminalWsControl::Ping) => {
                                    if socket.send(Message::Text(r#"{"type":"pong"}"#.into())).await.is_err() {
                                        break;
                                    }
                                    continue;
                                }
                                Err(_) => {}
                            }
                        }
                        let _ = state.terminals.write(&id, s.as_bytes());
                    }
                    Some(Ok(Message::Ping(payload))) => {
                        if socket.send(Message::Pong(payload)).await.is_err() {
                            break;
                        }
                    }
                    Some(Ok(Message::Pong(_))) => {}
                    Some(Ok(Message::Close(_))) | None | Some(Err(_)) => break,
                }
            }
        }
    }
}
