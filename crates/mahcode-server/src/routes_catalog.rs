//! Mention catalogs for composer autocomplete:
//!
//! - `GET /api/skills?project_id=|session_id=` — effective skills with their
//!   origin (`builtin`, `user`, or `project`).
//! - `GET /api/agents?project_id=|session_id=` — discovered agent profiles.
//!
//! The workspace is resolved from the project (or the session's project).
//! Without either, only user-level and built-in entries are discovered, using
//! a workspace root that cannot contain project-local definitions.

use std::path::{Path, PathBuf};

use axum::Json;
use axum::extract::{Query, State};
use mahcode_agent::{AgentRegistry, SkillRegistry};
use serde::{Deserialize, Serialize};

use crate::routes::parse_session_id;
use crate::{AppState, ServerError};

/// Optional workspace selector shared by both catalog routes.
#[derive(Debug, Default, Deserialize)]
pub struct CatalogQuery {
    pub project_id: Option<String>,
    pub session_id: Option<String>,
}

/// Where a catalog entry was discovered.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum CatalogSource {
    Builtin,
    User,
    Project,
}

/// Skill metadata for `@` mentions. Bodies and paths stay server-side.
#[derive(Debug, Serialize)]
pub struct SkillEntry {
    pub name: String,
    pub description: String,
    pub source: CatalogSource,
}

/// Agent metadata for `@` mentions. Prompts and paths stay server-side.
#[derive(Debug, Serialize)]
pub struct AgentEntry {
    pub name: String,
    pub description: String,
    pub source: CatalogSource,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mode: Option<String>,
}

/// Classify a discovered definition by its location.
pub(crate) fn classify(location: &Path, workspace: Option<&Path>) -> CatalogSource {
    if location.to_string_lossy().starts_with("bundled://") {
        return CatalogSource::Builtin;
    }
    match workspace {
        Some(root) if location.starts_with(root) => CatalogSource::Project,
        _ => CatalogSource::User,
    }
}

/// Resolve the project directory selected by the query, if any.
fn resolve_workspace(state: &AppState, query: &CatalogQuery) -> Result<Option<PathBuf>, ServerError> {
    if let Some(project_id) = query.project_id.as_deref().filter(|s| !s.is_empty()) {
        let project = state
            .db
            .get_project_by_id(project_id)?
            .ok_or_else(|| ServerError::NotFoundProject(project_id.to_string()))?;
        return Ok(Some(PathBuf::from(project.path)));
    }
    if let Some(session_id) = query.session_id.as_deref().filter(|s| !s.is_empty()) {
        let id = parse_session_id(session_id)?;
        let session = state
            .db
            .get_session(&id)?
            .ok_or_else(|| ServerError::NotFoundSession(session_id.to_string()))?;
        let project = state
            .db
            .get_project_by_id(&session.project_id)?
            .ok_or_else(|| ServerError::NotFoundProject(session.project_id.clone()))?;
        return Ok(Some(crate::routes_git::resolve_session_workspace(&project, &session)));
    }
    Ok(None)
}

/// A root with no project-local definitions, for context-free discovery.
fn no_workspace_root() -> PathBuf {
    std::env::temp_dir().join("mahcode-no-workspace")
}

/// `GET /api/skills` — skills a `@name` mention resolves to in that workspace.
pub(crate) async fn list_skills(
    State(state): State<AppState>,
    Query(query): Query<CatalogQuery>,
) -> Result<Json<Vec<SkillEntry>>, ServerError> {
    let workspace = resolve_workspace(&state, &query)?;
    let root = workspace.clone().unwrap_or_else(no_workspace_root);
    let skills = tokio::task::spawn_blocking(move || SkillRegistry::discover(&root).list())
        .await
        .map_err(|error| ServerError::Io(std::io::Error::other(error)))?;
    Ok(Json(
        skills
            .into_iter()
            .map(|skill| SkillEntry {
                source: classify(&skill.source_dir, workspace.as_deref()),
                name: skill.name,
                description: skill.description,
            })
            .collect(),
    ))
}

/// `GET /api/agents` — agent profiles the `agent`/`subagent` tools can run.
pub(crate) async fn list_agents(
    State(state): State<AppState>,
    Query(query): Query<CatalogQuery>,
) -> Result<Json<Vec<AgentEntry>>, ServerError> {
    let workspace = resolve_workspace(&state, &query)?;
    let root = workspace.clone().unwrap_or_else(no_workspace_root);
    let agents = tokio::task::spawn_blocking(move || AgentRegistry::discover(&root, None).list())
        .await
        .map_err(|error| ServerError::Io(std::io::Error::other(error)))?;
    Ok(Json(
        agents
            .into_iter()
            .map(|agent| AgentEntry {
                source: classify(&agent.source_path, workspace.as_deref()),
                name: agent.name,
                description: agent.description,
                model: agent.model,
                mode: agent.mode,
            })
            .collect(),
    ))
}
