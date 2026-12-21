//! External git worktree discovery for a project.
//!
//! Reconciles the output of `git worktree list --porcelain -z` against the
//! project's persisted `workspaces` rows, registering any unknown worktrees as
//! [`WorkspaceKind::External`] without mutating or deleting primary/managed rows.

use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use crate::db::Database;
use crate::db_workspaces::{NewWorkspace, WorkspaceRecord, WorkspaceKind, WorkspaceSetupState};
use crate::error::ServerError;
use crate::git_runner::git_worktree_list;

/// Minimum interval between external worktree scans for a given project.
pub const DISCOVERY_CACHE_TTL: Duration = Duration::from_secs(10);

static DISCOVERY_CACHE: OnceLock<Mutex<HashMap<String, Instant>>> = OnceLock::new();

/// Summary of an external worktree reconciliation pass.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiscoveryResult {
    /// Number of newly discovered worktrees inserted as `WorkspaceKind::External`.
    pub added_external: usize,
    /// Number of reported worktrees that already matched a persisted workspace row.
    pub existing: usize,
    /// The newly inserted rows (for event publication).
    pub added: Vec<WorkspaceRecord>,
}

/// Discover git worktrees attached to `project_path` that are not yet tracked in
/// `workspaces` for `project_id` and insert them as [`WorkspaceKind::External`].
///
/// Non-git directories (or any `git worktree list` failure) return
/// `Ok(DiscoveryResult { added_external: 0, existing: 0 })` without error.
pub async fn reconcile_external_worktrees(
    db: &Database,
    project_id: &str,
    project_path: &Path,
) -> Result<DiscoveryResult, ServerError> {
    let entries = match git_worktree_list(project_path).await {
        Ok(entries) => entries,
        Err(_) => {
            return Ok(DiscoveryResult {
                added_external: 0,
                existing: 0,
                added: Vec::new(),
            });
        }
    };

    db.ensure_primary_workspace(project_id)?;
    let rows = db.list_workspaces(project_id, true, true)?;

    let mut known_paths: HashSet<String> = rows.iter().map(|r| normalize_path(&r.path)).collect();
    let mut taken_names: HashSet<String> = rows.iter().map(|r| r.name.clone()).collect();

    let mut added_external = 0usize;
    let mut existing = 0usize;
    let mut added = Vec::new();

    for entry in entries {
        if entry.bare {
            continue;
        }
        let norm = normalize_path(&entry.path);
        if known_paths.contains(&norm) {
            existing += 1;
            continue;
        }

        let base_slug = slug_from_path(&norm, "external");
        let name = unique_slug(&taken_names, &base_slug);
        let record = db.insert_workspace(&NewWorkspace {
            project_id,
            path: &norm,
            kind: WorkspaceKind::External,
            name: &name,
            display_name: None,
            base_ref: None,
            parent_workspace_id: None,
            created_by_session_id: None,
            note: "",
            setup_state: WorkspaceSetupState::None,
            sort_order: None,
        })?;

        added.push(record);
        known_paths.insert(norm);
        taken_names.insert(name);
        added_external += 1;
    }

    Ok(DiscoveryResult {
        added_external,
        existing,
        added,
    })
}

/// Cached variant of [`reconcile_external_worktrees`] that skips re-running
/// `git worktree list` if `project_id` was scanned within [`DISCOVERY_CACHE_TTL`].
pub async fn reconcile_external_worktrees_cached(
    db: &Database,
    project_id: &str,
    project_path: &Path,
) -> Result<DiscoveryResult, ServerError> {
    let cache = DISCOVERY_CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    {
        let mut guard = cache.lock().unwrap_or_else(|e| e.into_inner());
        let now = Instant::now();
        if let Some(last) = guard.get(project_id)
            && now.duration_since(*last) < DISCOVERY_CACHE_TTL
        {
            return Ok(DiscoveryResult {
                added_external: 0,
                existing: 0,
                added: Vec::new(),
            });
        }
        guard.insert(project_id.to_string(), now);
    }
    reconcile_external_worktrees(db, project_id, project_path).await
}

fn normalize_path(raw: &str) -> String {
    let trimmed = raw.trim_end_matches('/');
    let candidate = if trimmed.is_empty() { "/" } else { trimmed };
    std::fs::canonicalize(candidate)
        .ok()
        .and_then(|p| p.to_str().map(str::to_string))
        .map(|s| {
            let t = s.trim_end_matches('/');
            if t.is_empty() {
                "/".to_string()
            } else {
                t.to_string()
            }
        })
        .unwrap_or_else(|| candidate.to_string())
}

fn slug_from_path(path: &str, fallback: &str) -> String {
    let base = Path::new(path)
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or(fallback);
    let slug: String = base
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c.to_ascii_lowercase()
            } else {
                '-'
            }
        })
        .collect();
    let trimmed = slug.trim_matches('-');
    if trimmed.is_empty() {
        fallback.to_string()
    } else {
        trimmed.to_string()
    }
}

pub(crate) fn unique_slug(taken: &HashSet<String>, base: &str) -> String {
    if !taken.contains(base) {
        return base.to_string();
    }
    let mut idx = 2usize;
    loop {
        let candidate = format!("{base}-{idx}");
        if !taken.contains(&candidate) {
            return candidate;
        }
        idx += 1;
    }
}
