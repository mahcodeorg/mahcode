//! `GET /api/sessions/{id}/mcp`.

use axum::Json;
use axum::extract::{Path, Query, State};
use serde::Deserialize;

use crate::ServerError;
use crate::routes::{AppState, parse_session_id};

#[derive(Debug, Default, Deserialize)]
pub(crate) struct McpStatusQuery {
    /// `1`/`true`: run real discovery (connects to and spawns servers).
    refresh: Option<String>,
    /// `1`/`true`: discover only when nothing is cached or the cache is stale.
    auto: Option<String>,
}

/// `GET /api/sessions/{id}/mcp` — MCP servers and statuses for a session.
///
/// Side-effect free by default: answers from the daemon's last discovery for
/// the session's workspace (recorded by session turns and explicit refreshes)
/// or, before any discovery, from configuration parsing alone with enabled
/// servers reported as `not started`. Never connects or spawns a server.
/// `?refresh=1` runs real discovery, rate-limited per workspace to once per
/// [`crate::mcp_client::REFRESH_WINDOW`]. `?auto=1` (sent by clients when a
/// session is opened) discovers only when there is no cached result for the
/// workspace or it is older than [`crate::mcp_client::AUTO_MAX_AGE`].
pub(crate) async fn list_session_mcp(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Query(query): Query<McpStatusQuery>,
) -> Result<Json<Vec<crate::mcp_client::McpServerStatus>>, ServerError> {
    let session = parse_session_id(&id)
        .ok()
        .and_then(|sid| state.db.get_session(&sid).ok().flatten());
    // The built-in server is there for a top-level session whatever the
    // imported configuration says (subagents only when it grants them).
    let subagent = session.as_ref().is_some_and(|s| s.parent_session_id.is_some());
    let workspace = session
        .and_then(|sess| {
            state
                .db
                .get_project_by_id(&sess.project_id)
                .ok()
                .flatten()
                .map(|proj| crate::routes_git::resolve_session_workspace(&proj, &sess))
        })
        .or_else(|| std::env::current_dir().ok());
    let flag = |v: &Option<String>| {
        v.as_deref()
            .is_some_and(|v| matches!(v.to_ascii_lowercase().as_str(), "1" | "true" | "yes"))
    };
    let mode = if flag(&query.refresh) {
        crate::mcp_client::ReadMode::Refresh
    } else if flag(&query.auto) {
        crate::mcp_client::ReadMode::Auto
    } else {
        crate::mcp_client::ReadMode::Cached
    };

    let builtin = !subagent
        || workspace.as_deref().is_some_and(crate::mcp_client::self_granted);
    let mut statuses = match workspace {
        Some(path) => {
            crate::mcp_client::McpStatusCache::global()
                .statuses(
                    &path,
                    mode,
                    |path| async move { crate::mcp_client::discover_tools(&path).await.1 },
                    crate::mcp_client::configured_statuses,
                )
                .await
        }
        None => Vec::new(),
    };
    if builtin {
        statuses.insert(0, crate::native_mcp::status(&state));
    }
    Ok(Json(statuses))
}
