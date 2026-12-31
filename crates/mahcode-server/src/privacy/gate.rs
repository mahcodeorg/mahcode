//! The one place in front of every HTTP route.
//!
//! [`ROUTES`] names each route of the daemon and what a private chat means for
//! it. A route that is not listed fails the tests, and is refused while any
//! bot is private.

use axum::body::{Body, Bytes, to_bytes};
use axum::extract::{MatchedPath, RawPathParams, Request, State};
use axum::http::{Method, StatusCode, header};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use axum::{Json, RequestExt};
use chrono::Utc;
use mahcode_core::{MessageId, SessionId};
use serde_json::{Value, json};
use std::str::FromStr;

use crate::AppState;

use super::{Hidden, PLACEHOLDER, redact};

/// Largest JSON request or response that is rewritten.
const MAX_BODY: usize = 64 * 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Guard {
    /// Carries nothing of a chat, or (stop, read marks) has to keep working.
    Open,
    /// Message history: a single line saying the bot is private.
    Messages,
    /// `{id}` is a session: refused when hidden.
    Session,
    /// `{id}` is a session whose record is shown without the chat's words.
    SessionView,
    /// Session records and lists.
    Sessions,
    /// A session's background processes.
    Processes,
    /// `{id}` is a background process with a log.
    Process,
    /// Bot records.
    Bots,
    /// `{id}` is a bot: refused when private.
    Bot,
    /// `{id}` is a bot: its Bot Context, emptied.
    BotContext,
    /// `{id}` is a bot: the change log of its Bot Context.
    ContextChanges,
    /// `{id}` is a bot: what its folder lock refused, without the paths and addresses.
    Blocked,
    /// `{id}` is a bot: its folder access, without the reasons the bot gave.
    Access,
    /// `{id}` is a workspace: files, diffs and notes.
    Workspace,
    Workspaces,
    /// `{id}` is a review note.
    Note,
    /// `{id}` is a project: terminals.
    ProjectTerminals,
    /// `{id}` is a terminal.
    Terminal,
    Memories,
    /// `{id}` is a memory.
    Memory,
    Automations,
    /// `{id}` is a schedule.
    Automation,
    Combines,
    /// `{job_id}` is a combine job.
    Combine,
}

use Guard as G;

/// Every route of the daemon.
pub(crate) const ROUTES: &[(&str, Guard)] = &[
    ("/api/health", G::Open),
    ("/api/host", G::Open),
    ("/api/updates", G::Open), // release versions only
    ("/api/ws", G::Open), // filtered message by message, see `events`
    ("/api/mcp", G::Open), // mahcode's tools, see `tools`
    ("/api/projects", G::Open),
    ("/api/projects/{id}", G::Open),
    ("/api/projects/{project_id}/bots", G::Bots),
    ("/api/projects/{id}/workspaces", G::Workspaces),
    ("/api/projects/{id}/terminals", G::ProjectTerminals),
    ("/api/sessions", G::Sessions),
    ("/api/sessions/{id}", G::SessionView),
    ("/api/sessions/{id}/messages", G::Messages),
    ("/api/sessions/{id}/transcript", G::Session),
    ("/api/sessions/{id}/compaction/live", G::Session),
    ("/api/sessions/{id}/attachments", G::Session),
    ("/api/sessions/{id}/attachments/{name}", G::Session),
    ("/api/sessions/{id}/uploads", G::Session),
    ("/api/sessions/{id}/uploads/{upload_id}", G::Session),
    ("/api/sessions/{id}/image", G::Session),
    ("/api/sessions/{id}/fork", G::Session),
    ("/api/sessions/{id}/handoff", G::Session),
    ("/api/sessions/{id}/handoff/stream", G::Session),
    ("/api/sessions/{id}/git", G::Session),
    ("/api/sessions/{id}/git/checkout", G::Session),
    ("/api/sessions/{id}/git/worktree", G::Session),
    ("/api/sessions/{id}/processes", G::Processes),
    ("/api/sessions/{id}/browser", G::Open),
    ("/api/sessions/{id}/cancel", G::Open),
    ("/api/sessions/{id}/read", G::Open),
    ("/api/sessions/{id}/skills", G::Open),
    ("/api/sessions/{id}/mcp", G::Open),
    ("/api/sessions/{id}/migration-preview", G::Open), // counts only
    ("/api/sessions/combine", G::Combines),
    ("/api/sessions/combine/{job_id}/resume", G::Combine),
    ("/api/sessions/combine/{job_id}/cancel", G::Open),
    ("/api/v1/sessions", G::Sessions),
    ("/api/v1/sessions/{id}", G::SessionView),
    ("/api/v1/sessions/{id}/messages", G::Session),
    ("/api/v1/sessions/{id}/answer", G::Session),
    ("/api/v1/sessions/{id}/wait", G::Session),
    ("/api/v1/sessions/{id}/wait_idle", G::Session),
    ("/api/v1/sessions/{id}/browser", G::Open),
    ("/api/v1/sessions/{id}/browser/call", G::Session),
    ("/api/v1/sessions/{id}/browser/batch", G::Session),
    ("/api/processes/{id}/log", G::Process),
    ("/api/processes/{id}/kill", G::Open),
    ("/api/bots", G::Bots),
    ("/api/bots/{id}", G::Bots),
    ("/api/bots/{id}/private", G::Bots),
    ("/api/bots/{id}/blocked", G::Blocked),
    ("/api/bots/{id}/compact", G::Bots),
    ("/api/bots/{id}/fork", G::Bots),
    ("/api/bots/{id}/access", G::Access),
    ("/api/bots/{id}/access/folders", G::Access),
    ("/api/bots/{id}/access/folders/{folder_id}", G::Access),
    ("/api/bots/{id}/access/send-to", G::Access),
    ("/api/bots/{id}/access/requests/{request_id}", G::Access),
    ("/api/bots/{id}/context", G::BotContext),
    ("/api/bots/{id}/context/update", G::Open), // answers only "started"
    ("/api/bots/{id}/context/items", G::Bot),
    ("/api/bots/{id}/context/items/{item_id}", G::Bot),
    ("/api/bots/{id}/context/changes", G::ContextChanges),
    ("/api/bots/{id}/context/changes/{change_id}/undo", G::Bot),
    ("/api/bots/{id}/mailbox", G::Bot),
    ("/api/bots/{id}/mailbox/check", G::Bot),
    ("/api/personal-bots", G::Open),
    ("/api/bot-permissions", G::Open),
    ("/api/avatars-3d/{id}/model", G::Open),
    ("/api/avatars-3d/vrma/{clip}", G::Open),
    ("/api/workspaces/{id}", G::Workspaces),
    ("/api/workspaces/{id}/sessions", G::Sessions),
    ("/api/workspaces/{id}/layout", G::Open),
    ("/api/workspaces/{id}/files", G::Workspace),
    ("/api/workspaces/{id}/notes", G::Workspace),
    ("/api/workspaces/{id}/notes/send", G::Workspace),
    ("/api/workspaces/{id}/git/status", G::Workspace),
    ("/api/workspaces/{id}/git/diff", G::Workspace),
    ("/api/workspaces/{id}/git/stage", G::Workspace),
    ("/api/workspaces/{id}/git/unstage", G::Workspace),
    ("/api/workspaces/{id}/git/discard", G::Workspace),
    ("/api/workspaces/{id}/git/commit", G::Workspace),
    ("/api/workspaces/{id}/git/commit-message", G::Workspace),
    ("/api/workspaces/{id}/git/push", G::Workspace),
    ("/api/workspaces/{id}/git/pr", G::Workspace),
    ("/api/workspaces/{id}/git/checks", G::Workspace),
    ("/api/workspaces/{id}/git/checks/fix", G::Workspace),
    ("/api/notes/{id}", G::Note),
    ("/api/terminals/{id}", G::Terminal),
    ("/api/terminals/{id}/history", G::Terminal),
    ("/api/terminals/{id}/ws", G::Terminal),
    ("/api/memories", G::Memories),
    ("/api/memories/{id}", G::Memory),
    ("/api/memory/settings", G::Open),
    ("/api/memory/reflect", G::Open),
    ("/api/memory/runs", G::Open), // reflection never reads personal bots
    ("/api/automations", G::Automations),
    ("/api/automations/preview", G::Open),
    ("/api/automations/{id}", G::Automation),
    ("/api/automations/{id}/run", G::Automation),
    ("/api/automations/{id}/runs", G::Automation),
    ("/api/ui-state", G::Open),
    ("/api/handoff/model", G::Open),
    ("/api/utility-models", G::Open),
    ("/api/onboarding", G::Open),
    ("/api/onboarding/setup", G::Open),
    ("/api/onboarding/check-model", G::Open),
    ("/api/onboarding/folders", G::Open),
    ("/api/onboarding/project", G::Open),
    ("/api/models", G::Open),
    ("/api/models/refresh", G::Open),
    ("/api/models/favorites", G::Open),
    ("/api/models/engines", G::Open),
    ("/api/models/engines/check", G::Open),
    ("/api/models/engines/{id}/connect", G::Open),
    ("/api/models/engines/{id}/connect/code", G::Open),
    ("/api/agents", G::Open),
    ("/api/skills", G::Open),
    ("/api/browsers", G::Open),
    ("/api/v1/browsers", G::Open),
    ("/api/web/status", G::Open),
    ("/api/web/search", G::Open),
    ("/api/web/fetch", G::Open),
    ("/api/web/crawl", G::Open),
    ("/api/web/screenshot", G::Open),
    ("/api/usage", G::Open),
    ("/api/usage/history", G::Open),
    ("/api/usage/refresh", G::Open),
    ("/api/usage/{provider}/refresh", G::Open),
    ("/api/antigravity/quota", G::Open),
    ("/api/antigravity/quota-warmup", G::Open),
    ("/api/claude/quota", G::Open),
    ("/api/codex/quota", G::Open),
    ("/api/opencode/quota", G::Open),
    ("/api/utility/concurrency", G::Open),
    // Devices and switches only, nothing of a chat.
    ("/api/push", G::Open),
    ("/api/push/devices", G::Open),
    ("/api/push/devices/{id}", G::Open),
    ("/api/push/devices/{id}/test", G::Open),
    ("/api/v1/relay/status", G::Open),
    ("/api/v1/relay/connect", G::Open),
    ("/api/v1/relay/disconnect", G::Open),
    ("/api/v1/relay/pairings", G::Open),
    ("/api/v1/relay/pairings/{id}", G::Open),
    ("/api/v1/relay/pairings/{id}/decision", G::Open),
    ("/api/v1/relay/devices", G::Open),
    ("/api/v1/relay/devices/{id}", G::Open),
    ("/api/v1/telegram/status", G::Open),
    ("/api/v1/telegram/connect", G::Open),
    ("/api/v1/telegram/disconnect", G::Open),
    ("/api/v1/telegram/link-code", G::Open),
    ("/api/v1/telegram/links/{user_id}", G::Open),
    ("/api/v1/telegram/test", G::Open),
    ("/api/v1/telegram/enabled", G::Open),
    ("/api/v1/speech-recognition", G::Open),
    ("/api/v1/speech-recognition/model", G::Open),
    ("/api/v1/speech-recognition/test", G::Open),
    ("/api/v1/telegram/personal/status", G::Open),
    ("/api/v1/telegram/personal/connect", G::Open),
    ("/api/v1/telegram/personal/disconnect", G::Open),
    ("/api/v1/telegram/personal/enabled", G::Open),
    ("/api/v1/telegram/personal/bots/{bot_id}/invite", G::Open),
    ("/api/v1/telegram/personal/bots/{bot_id}/pairing", G::Open),
];

fn refused() -> Response {
    (
        StatusCode::FORBIDDEN,
        Json(json!({ "error": "bot_private", "message": PLACEHOLDER })),
    )
        .into_response()
}

fn query_has(request: &Request, key: &str) -> bool {
    request.uri().query().is_some_and(|query| {
        query
            .split('&')
            .any(|pair| pair.split_once('=').is_some_and(|(k, v)| k == key && !v.is_empty()))
    })
}

/// The history of a hidden session: one line any client can show.
fn placeholder(session_id: SessionId, older: bool) -> Response {
    let messages = if older {
        json!([])
    } else {
        json!([{
            "id": MessageId::new(),
            "session_id": session_id,
            "role": "assistant",
            "content": PLACEHOLDER,
            "thinking": null,
            "token_usage": null,
            "tool_calls": [],
            "created_at": Utc::now(),
        }])
    };
    ([("x-has-more", "false")], Json(messages)).into_response()
}

/// Rewrite a successful JSON response. One that cannot be read is withheld.
async fn rewrite(response: Response, edit: impl FnOnce(&mut Value)) -> Response {
    let json = response
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .is_some_and(|value| value.starts_with("application/json"));
    if !response.status().is_success() || !json {
        return response;
    }
    let (mut parts, body) = response.into_parts();
    let Ok(bytes) = to_bytes(body, MAX_BODY).await else {
        return refused();
    };
    let Ok(mut value) = serde_json::from_slice::<Value>(&bytes) else {
        return refused();
    };
    edit(&mut value);
    parts.headers.remove(header::CONTENT_LENGTH);
    Response::from_parts(parts, Body::from(value.to_string()))
}

/// Read the request body and put it back.
async fn take_body(request: Request) -> Option<(Request, Bytes)> {
    let (parts, body) = request.into_parts();
    let bytes = to_bytes(body, MAX_BODY).await.ok()?;
    Some((Request::from_parts(parts, Body::from(bytes.clone())), bytes))
}

pub(crate) async fn gate(State(state): State<AppState>, mut request: Request, next: Next) -> Response {
    let hidden = Hidden::from_app(&state.db);
    if hidden.is_empty() {
        return next.run(request).await;
    }
    let pattern = request
        .extensions()
        .get::<MatchedPath>()
        .map(|path| path.as_str().to_string());
    let Some(guard) = pattern.and_then(|p| ROUTES.iter().find(|(r, _)| *r == p).map(|(_, g)| *g))
    else {
        return refused();
    };
    if guard == G::Open {
        return next.run(request).await;
    }
    // The first parameter, decoded as the handler will see it.
    let id = match request.extract_parts::<RawPathParams>().await {
        Ok(params) => params.iter().next().map(|(_, value)| value.to_string()),
        Err(_) => None,
    };
    let id = id.unwrap_or_default();
    let get = request.method() == Method::GET;
    let session = SessionId::from_str(&id).ok();
    let session_hidden = session.is_some_and(|s| hidden.session(s));

    match guard {
        G::Open => next.run(request).await,
        G::Messages => match session.filter(|_| session_hidden) {
            Some(session) if get => placeholder(session, query_has(&request, "before")),
            Some(_) => refused(),
            None => {
                let response = next.run(request).await;
                rewrite(response, |v| redact::messages_from_hidden(&hidden, v)).await
            }
        },
        G::Session if session_hidden => refused(),
        G::Processes if session_hidden => Json(json!([])).into_response(),
        G::Process => {
            let owned = state.db.get_background_process(&id).ok().flatten();
            if owned.is_some_and(|p| hidden.session(p.session_id)) {
                return refused();
            }
            next.run(request).await
        }
        G::SessionView => {
            let response = next.run(request).await;
            rewrite(response, |v| redact::sessions(&hidden, v)).await
        }
        G::Sessions => {
            let searching = query_has(&request, "search");
            let response = next.run(request).await;
            rewrite(response, |v| {
                if searching && let Some(list) = v.as_array_mut() {
                    list.retain(|entry| !redact::is_hidden_session(&hidden, entry));
                }
                redact::sessions(&hidden, v);
            })
            .await
        }
        G::Bots => {
            let private = hidden.bot(&id);
            let response = next.run(request).await;
            rewrite(response, |v| {
                redact::bots(&hidden, v);
                if private {
                    redact::summaries(v);
                }
            })
            .await
        }
        G::Bot if hidden.bot(&id) => refused(),
        G::BotContext if hidden.bot(&id) => {
            if !get {
                return refused();
            }
            let response = next.run(request).await;
            rewrite(response, redact::context).await
        }
        G::ContextChanges if hidden.bot(&id) => {
            Json(json!({ "changes": [], "next_cursor": null })).into_response()
        }
        G::Blocked if hidden.bot(&id) => {
            let response = next.run(request).await;
            rewrite(response, redact::blocked).await
        }
        G::Access if hidden.bot(&id) => {
            let response = next.run(request).await;
            rewrite(response, redact::access).await
        }
        G::Workspace if hidden.workspace(&id) => refused(),
        G::Workspaces => {
            let response = next.run(request).await;
            rewrite(response, |v| redact::workspaces(&hidden, v)).await
        }
        G::Note => {
            let note = state.db.get_review_note(&id).ok().flatten();
            if note.is_some_and(|n| hidden.workspace(&n.workspace_id)) {
                return refused();
            }
            next.run(request).await
        }
        G::ProjectTerminals if hidden.project(&id) => {
            if get {
                Json(json!([])).into_response()
            } else {
                refused()
            }
        }
        G::Terminal => {
            let terminal = state.terminals.get(&id);
            if terminal.is_some_and(|t| hidden.project(&t.project_id)) {
                return refused();
            }
            next.run(request).await
        }
        G::Memories => {
            let response = next.run(request).await;
            rewrite(response, |v| {
                if let Some(list) = v.get_mut("memories").and_then(Value::as_array_mut) {
                    list.retain(|m| !m["id"].as_str().is_some_and(|id| hidden.memory(id)));
                }
            })
            .await
        }
        G::Memory if hidden.memory(&id) => refused(),
        G::Automations => {
            let response = next.run(request).await;
            rewrite(response, |v| redact::automations(&hidden, v)).await
        }
        G::Automation if hidden.automation(&id) => {
            let Some((mut request, body)) = take_body(request).await else {
                return refused();
            };
            if request.method() == Method::PATCH
                && let Ok(mut patch) = serde_json::from_slice::<Value>(&body)
            {
                redact::drop_schedule_stand_ins(&mut patch);
                // A new name or prompt would replace words the owner cannot see.
                if patch.get("prompt").is_some() || patch.get("name").is_some() {
                    return refused();
                }
                request.headers_mut().remove(header::CONTENT_LENGTH);
                *request.body_mut() = Body::from(patch.to_string());
            }
            let response = next.run(request).await;
            rewrite(response, |v| {
                redact::automations(&hidden, v);
                redact::walk(v, &mut |map| {
                    if let Some(error) = map.get_mut("error") {
                        *error = Value::Null;
                    }
                });
            })
            .await
        }
        G::Combines => {
            if !get {
                let Some((request, body)) = take_body(request).await else {
                return refused();
            };
                if combine_touches(&hidden, &serde_json::from_slice(&body).unwrap_or_default()) {
                    return refused();
                }
                return next.run(request).await;
            }
            let response = next.run(request).await;
            rewrite(response, |v| {
                if let Some(jobs) = v.as_array_mut() {
                    jobs.retain(|job| !combine_touches(&hidden, job));
                }
            })
            .await
        }
        G::Combine => {
            let job = state.db.get_combine_job(&id).ok().flatten();
            if job.is_some_and(|j| j.session_ids().into_iter().any(|s| hidden.session(s))) {
                return refused();
            }
            next.run(request).await
        }
        _ => next.run(request).await,
    }
}

/// Whether a combine request or job reads from or writes to a hidden session.
fn combine_touches(hidden: &Hidden, job: &Value) -> bool {
    let sources = job["session_ids"].as_array().into_iter().flatten();
    sources
        .chain(std::iter::once(&job["target_session_id"]))
        .filter_map(Value::as_str)
        .any(|id| hidden.session_text(id))
}
