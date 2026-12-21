//! Project ordering and nesting: `PATCH /api/projects/{id}` plus the project
//! list/get handlers that expose `sort_order` and `parent_project_id`.
//!
//! `ProjectRecord` stays a narrow struct; the sidebar-only fields live in
//! columns read here and merged into the JSON.

use std::collections::HashMap;

use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::routing::patch;
use axum::{Json, Router};
use rusqlite::params;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::routes_git_review::ApiError;
use crate::{AppState, Database, ServerError};

/// `(sort_order, parent_project_id)` of one project row.
type OrderFields = (Option<i64>, Option<String>);

#[derive(Debug, Default, Deserialize)]
pub struct PatchProjectRequest {
    #[serde(default, deserialize_with = "double_option")]
    pub sort_order: Option<Option<i64>>,
    #[serde(default, deserialize_with = "double_option")]
    pub parent_project_id: Option<Option<String>>,
}

fn double_option<'de, T, D>(d: D) -> Result<Option<Option<T>>, D::Error>
where
    T: Deserialize<'de>,
    D: serde::Deserializer<'de>,
{
    Option::<T>::deserialize(d).map(Some)
}

impl Database {
    fn project_order_fields(&self, id: &str) -> Result<Option<OrderFields>, ServerError> {
        let conn = self.lock();
        let mut stmt =
            conn.prepare("SELECT sort_order, parent_project_id FROM projects WHERE id = ?1")?;
        let mut rows = stmt.query(params![id])?;
        match rows.next()? {
            Some(row) => Ok(Some((row.get(0)?, row.get(1)?))),
            None => Ok(None),
        }
    }

    fn all_project_order_fields(&self) -> Result<HashMap<String, OrderFields>, ServerError> {
        let conn = self.lock();
        let mut stmt = conn.prepare("SELECT id, sort_order, parent_project_id FROM projects")?;
        let rows = stmt.query_map([], |r| Ok((r.get(0)?, (r.get(1)?, r.get(2)?))))?;
        rows.collect::<rusqlite::Result<HashMap<_, _>>>()
            .map_err(Into::into)
    }

    /// Whether any other project names `id` as its parent.
    fn project_has_children(&self, id: &str) -> Result<bool, ServerError> {
        let conn = self.lock();
        Ok(conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM projects WHERE parent_project_id = ?1)",
            params![id],
            |r| r.get(0),
        )?)
    }
}

fn merge(mut value: Value, fields: Option<&OrderFields>) -> Value {
    if let (Some(obj), Some((order, parent))) = (value.as_object_mut(), fields) {
        obj.insert("sort_order".into(), json!(order));
        obj.insert("parent_project_id".into(), json!(parent));
    }
    value
}

/// `GET /api/projects` — every project, oldest first, with ordering fields.
pub(crate) async fn list_projects(
    State(state): State<AppState>,
) -> Result<Json<Vec<Value>>, ServerError> {
    let fields = state.db.all_project_order_fields()?;
    let out = state
        .db
        .list_projects()?
        .into_iter()
        .map(|p| {
            let f = fields.get(&p.id);
            merge(serde_json::to_value(&p).unwrap_or_default(), f)
        })
        .collect();
    Ok(Json(out))
}

/// `GET /api/projects/{id}` — one project with ordering fields.
pub(crate) async fn get_project(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<Value>, ServerError> {
    let Some(project) = state.db.get_project_by_id(&id)? else {
        return Err(ServerError::NotFoundProject(id));
    };
    let f = state.db.project_order_fields(&id)?;
    Ok(Json(merge(
        serde_json::to_value(&project).unwrap_or_default(),
        f.as_ref(),
    )))
}

fn invalid_parent(message: &str) -> ApiError {
    ApiError::new(
        StatusCode::UNPROCESSABLE_ENTITY,
        "invalid_parent_project",
        Some(message.to_string()),
    )
}

fn validate_parent(db: &Database, id: &str, parent: &str) -> Result<(), ApiError> {
    let internal = |e: ServerError| {
        ApiError::new(
            StatusCode::INTERNAL_SERVER_ERROR,
            "internal_error",
            Some(e.to_string()),
        )
    };
    if parent == id {
        return Err(invalid_parent("a project cannot be its own parent"));
    }
    let Some((_, grandparent)) = db.project_order_fields(parent).map_err(internal)? else {
        return Err(invalid_parent("parent project does not exist"));
    };
    // Cycle: `id` is already an ancestor of `parent`.
    let mut cursor = grandparent;
    let mut hops = 0;
    while let Some(current) = cursor {
        if current == id {
            return Err(invalid_parent("nesting would create a cycle"));
        }
        hops += 1;
        if hops > 64 {
            return Err(invalid_parent("parent chain is too deep"));
        }
        cursor = db
            .project_order_fields(&current)
            .map_err(internal)?
            .and_then(|(_, p)| p);
    }
    // One level only: the parent is top-level and `id` has no children.
    if db.project_order_fields(parent).map_err(internal)?.and_then(|f| f.1).is_some() {
        return Err(invalid_parent("parent project is already nested"));
    }
    if db.project_has_children(id).map_err(internal)? {
        return Err(invalid_parent("project with sub-projects cannot be nested"));
    }
    Ok(())
}

/// `PATCH /api/projects/{id}` — set manual order and/or parent.
pub(crate) async fn patch_project(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(req): Json<PatchProjectRequest>,
) -> Result<Json<Value>, ApiError> {
    let internal = |e: ServerError| {
        ApiError::new(
            StatusCode::INTERNAL_SERVER_ERROR,
            "internal_error",
            Some(e.to_string()),
        )
    };
    let Some((mut order, mut parent)) = state.db.project_order_fields(&id).map_err(internal)?
    else {
        return Err(ApiError::new(StatusCode::NOT_FOUND, "project_not_found", None));
    };
    if let Some(new_parent) = req.parent_project_id {
        if let Some(p) = &new_parent {
            validate_parent(&state.db, &id, p)?;
        }
        parent = new_parent;
    }
    if let Some(new_order) = req.sort_order {
        order = new_order;
    }
    {
        let conn = state.db.lock();
        conn.execute(
            "UPDATE projects SET sort_order = ?1, parent_project_id = ?2 WHERE id = ?3",
            params![order, parent, id],
        )
        .map_err(|e| internal(e.into()))?;
    }
    let project = state
        .db
        .get_project_by_id(&id)
        .map_err(internal)?
        .ok_or_else(|| ApiError::new(StatusCode::NOT_FOUND, "project_not_found", None))?;
    Ok(Json(merge(
        serde_json::to_value(&project).unwrap_or_default(),
        Some(&(order, parent)),
    )))
}

pub fn router() -> Router<AppState> {
    Router::new().route("/api/projects/{id}", patch(patch_project))
}
