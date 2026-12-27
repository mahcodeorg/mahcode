//! Centralized canonical path resolution for workspace filesystem tools.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use mahcode_core::tool::{
    PermissionCapability, PermissionDecision, PermissionMode, PermissionRequest, ToolContext,
    ToolError,
};

/// A path as search results show it: `/` between names on every system, which
/// the file tools accept on Windows too.
pub(crate) fn shown_path(path: &Path) -> String {
    if cfg!(windows) {
        let path = mahcode_core::platform::strip_verbatim_prefix(path.to_path_buf());
        path.to_string_lossy().replace('\\', "/")
    } else {
        path.to_string_lossy().into_owned()
    }
}

/// Resolve a caller-supplied path to its canonical target, preserving the
/// workspace boundary and returning a typed permission request for paths
/// outside the workspace.
pub fn resolve_path(
    workspace: &Path,
    input: &str,
    capability: PermissionCapability,
) -> Result<PathBuf, ToolError> {
    if mahcode_core::platform::has_windows_alternate_data_stream(Path::new(input)) {
        return Err(ToolError::InvalidArguments(format!(
            "alternate data stream paths are not allowed: '{input}'"
        )));
    }
    let canonical_workspace = workspace.canonicalize().map_err(|error| {
        ToolError::ExecutionFailed(format!("workspace directory is not accessible: {error}"))
    })?;
    let expanded = expand_home(input)?;
    let candidate = if expanded.is_absolute() {
        expanded
    } else {
        canonical_workspace.join(expanded)
    };
    let canonical_target = canonicalize_allow_missing_suffix(&candidate, 0)?;

    let protected_path = is_protected_path(&canonical_target, &canonical_workspace)
        || (mahcode_core::platform::path_is_within(&canonical_target, &canonical_workspace)
            && candidate
                .file_name()
                .is_some_and(mahcode_core::platform::is_env_file_name));
    if mahcode_core::platform::path_is_within(&canonical_target, &canonical_workspace)
        && !protected_path
    {
        return Ok(canonical_target);
    }

    let suggested_directory = if protected_path {
        canonical_target
            .parent()
            .ok_or_else(|| {
                ToolError::ExecutionFailed(format!(
                    "protected target {} has no parent directory",
                    canonical_target.display()
                ))
            })?
            .to_path_buf()
    } else {
        suggested_grant_directory(&canonical_target)?
    };
    Err(ToolError::PermissionRequired {
        canonical_path: canonical_target.to_string_lossy().into_owned(),
        suggested_directory: suggested_directory.to_string_lossy().into_owned(),
        capability,
    })
}

/// Resolve and, when needed, await permission for a path outside the
/// workspace or targets a protected workspace file such as `.env`. `arguments`
/// should be the original tool-call JSON so the host
/// can display the exact pending operation while it is paused.
pub async fn resolve_path_with_permission(
    ctx: &ToolContext,
    call_id: &str,
    tool_name: &str,
    arguments: serde_json::Value,
    input: &str,
    capability: PermissionCapability,
) -> Result<PathBuf, ToolError> {
    if ctx.is_cancelled() {
        return Err(ToolError::Cancelled);
    }
    match resolve_path(&ctx.workspace_dir, input, capability) {
        Ok(path) => {
            if ctx.permission_mode == PermissionMode::Ask
                && capability == PermissionCapability::Write
            {
                let Some(service) = &ctx.permission_service else {
                    return Err(ToolError::PermissionDenied {
                        canonical_path: format!(
                            "no approval channel available for {}",
                            ctx.permission_mode.as_str()
                        ),
                        capability,
                    });
                };
                let workspace_root = ctx.workspace_dir.canonicalize().unwrap_or_else(|_| ctx.workspace_dir.clone());
                let canonical_str = path.display().to_string();
                let suggested = path.parent().unwrap_or(&workspace_root).display().to_string();
                let request = PermissionRequest {
                    session_id: ctx.session_id,
                    prompt_session_id: ctx.permission_prompt_session_id.unwrap_or(ctx.session_id),
                    message_id: ctx.message_id,
                    call_id: call_id.to_string(),
                    workspace_root,
                    tool_name: tool_name.to_string(),
                    arguments,
                    canonical_target: path.clone(),
                    suggested_directory: PathBuf::from(suggested),
                    capability,
                    protected_path: false,
                    detail: None,
                };
                match service
                    .request_permission(request, Arc::clone(&ctx.cancellation_flag))
                    .await?
                {
                    PermissionDecision::AllowOnce | PermissionDecision::AllowDirectory => {
                        if ctx.is_cancelled() {
                            return Err(ToolError::Cancelled);
                        }
                    }
                    PermissionDecision::Deny => {
                        return Err(ToolError::PermissionDenied {
                            canonical_path: canonical_str,
                            capability,
                        });
                    }
                }
            }
            Ok(path)
        }
        Err(ToolError::PermissionRequired {
            canonical_path,
            suggested_directory,
            capability,
        }) => {
            let Some(service) = &ctx.permission_service else {
                return Err(ToolError::PermissionRequired {
                    canonical_path,
                    suggested_directory,
                    capability,
                });
            };

            let workspace_root = ctx.workspace_dir.canonicalize().map_err(|error| {
                ToolError::ExecutionFailed(format!(
                    "workspace directory is not accessible: {error}"
                ))
            })?;
            let request = PermissionRequest {
                session_id: ctx.session_id,
                prompt_session_id: ctx.permission_prompt_session_id.unwrap_or(ctx.session_id),
                message_id: ctx.message_id,
                call_id: call_id.to_string(),
                workspace_root: workspace_root.clone(),
                tool_name: tool_name.to_string(),
                arguments,
                canonical_target: PathBuf::from(&canonical_path),
                suggested_directory: PathBuf::from(&suggested_directory),
                capability,
                protected_path: is_protected_path(Path::new(&canonical_path), &workspace_root)
                    || (mahcode_core::platform::path_is_within(
                        Path::new(&canonical_path),
                        &workspace_root,
                    ) && Path::new(input)
                        .file_name()
                        .is_some_and(mahcode_core::platform::is_env_file_name)),
                detail: None,
            };

            match service
                .request_permission(request, Arc::clone(&ctx.cancellation_flag))
                .await?
            {
                PermissionDecision::AllowOnce | PermissionDecision::AllowDirectory => {
                    if ctx.is_cancelled() {
                        Err(ToolError::Cancelled)
                    } else {
                        Ok(PathBuf::from(canonical_path))
                    }
                }
                PermissionDecision::Deny => Err(ToolError::PermissionDenied {
                    canonical_path,
                    capability,
                }),
            }
        }
        Err(error) => Err(error),
    }
}

fn expand_home(input: &str) -> Result<PathBuf, ToolError> {
    let is_home_prefix = input == "~" || input.starts_with("~/") || input.starts_with("~\\");
    if is_home_prefix {
        let home = home_directory()
            .ok_or_else(|| ToolError::InvalidArguments("home directory is unavailable".into()))?;
        return Ok(mahcode_core::platform::expand_tilde_with(
            input,
            Some(&home),
            true,
        ));
    }
    if input.starts_with('~') {
        return Err(ToolError::InvalidArguments(
            "only the current user's `~` home path is supported".into(),
        ));
    }
    Ok(PathBuf::from(input))
}

fn home_directory() -> Option<PathBuf> {
    mahcode_core::platform::home_dir()
}

/// Canonicalize the longest existing ancestor and append the missing suffix.
/// Resolving the existing ancestor follows symlinks, so symlink escapes are
/// checked against the final canonical target.
fn canonicalize_allow_missing_suffix(
    candidate: &Path,
    symlink_depth: usize,
) -> Result<PathBuf, ToolError> {
    if symlink_depth > 40 {
        return Err(ToolError::ExecutionFailed(format!(
            "too many symbolic links while resolving '{}'",
            candidate.display()
        )));
    }

    let mut existing = candidate.to_path_buf();
    let mut suffix = Vec::new();
    loop {
        match fs::symlink_metadata(&existing) {
            Ok(_) => break,
            Err(error)
                if matches!(
                    error.kind(),
                    std::io::ErrorKind::NotFound | std::io::ErrorKind::NotADirectory
                ) => {}
            Err(error) => {
                return Err(ToolError::ExecutionFailed(format!(
                    "failed to inspect path '{}': {error}",
                    existing.display()
                )));
            }
        }
        let Some(parent) = existing.parent() else {
            break;
        };
        // The last component, which may be `..` or `.` (no `file_name`);
        // the suffix is normalized lexically after the existing prefix
        // resolves.
        let name = existing.components().next_back().map(|c| c.as_os_str().to_os_string()).ok_or_else(|| {
            ToolError::InvalidArguments(format!("path '{}' has no file name", candidate.display()))
        })?;
        suffix.push(name);
        existing = parent.to_path_buf();
    }

    if let Ok(metadata) = fs::symlink_metadata(&existing) {
        if metadata.file_type().is_symlink() {
            let link_target = fs::read_link(&existing).map_err(|error| {
                ToolError::ExecutionFailed(format!(
                    "failed to read symbolic link '{}': {error}",
                    existing.display()
                ))
            })?;
            let resolved_link = if link_target.is_absolute() {
                link_target
            } else {
                existing
                    .parent()
                    .unwrap_or_else(|| Path::new("/"))
                    .join(link_target)
            };
            let mut redirected = resolved_link;
            for component in suffix.iter().rev() {
                redirected.push(component);
            }
            return canonicalize_allow_missing_suffix(&redirected, symlink_depth + 1);
        }
    }

    let mut resolved = existing.canonicalize().map_err(|error| {
        ToolError::ExecutionFailed(format!(
            "failed to resolve path '{}': {error}",
            candidate.display()
        ))
    })?;
    for component in suffix.iter().rev() {
        match component.to_str() {
            Some(".") => {}
            Some("..") => {
                resolved.pop();
            }
            _ => resolved.push(component),
        }
    }
    // `..` can step back out of the missing part onto something that exists,
    // a link included, so what it arrives at is resolved again.
    if suffix.iter().any(|component| component == "..") {
        return canonicalize_allow_missing_suffix(&resolved, symlink_depth + 1);
    }
    Ok(resolved)
}

/// Protected files require an explicit decision even when they are inside the workspace.
fn is_protected_path(target: &Path, workspace: &Path) -> bool {
    mahcode_core::platform::path_is_within(target, workspace)
        && target
            .file_name()
            .is_some_and(mahcode_core::platform::is_env_file_name)
}

/// True for directories too broad to offer as a directory grant: the
/// filesystem root, a top-level directory (`/Users`, `/home`, `/private`) or
/// the user's home directory.
fn is_too_broad_for_grant(dir: &Path) -> bool {
    let depth = dir.components().filter(|c| matches!(c, std::path::Component::Normal(_))).count();
    depth <= 1 || home_directory().is_some_and(|home| Path::new(&home) == dir)
}

/// Suggest the deepest existing canonical directory that contains a target.
/// Existing directories suggest themselves; file and create targets suggest
/// their nearest existing parent directory. When that is too broad (a
/// mistyped path such as `/Users/work/x` only exists up to `/Users`), the
/// target's own parent directory is suggested instead, even though it does
/// not exist yet, so "Allow directory" never grants a whole top-level tree.
fn suggested_grant_directory(target: &Path) -> Result<PathBuf, ToolError> {
    let existing = nearest_existing_directory(target)?;
    if !is_too_broad_for_grant(&existing) || target.is_dir() {
        return Ok(existing);
    }
    Ok(target.parent().map(Path::to_path_buf).unwrap_or(existing))
}

fn nearest_existing_directory(target: &Path) -> Result<PathBuf, ToolError> {
    let start = if target.is_dir() {
        target
    } else {
        target.parent().unwrap_or(target)
    };
    let mut candidate = start.to_path_buf();
    loop {
        if candidate.is_dir() {
            return candidate.canonicalize().map_err(|error| {
                ToolError::ExecutionFailed(format!(
                    "failed to resolve permission directory '{}': {error}",
                    candidate.display()
                ))
            });
        }
        if !candidate.pop() {
            break;
        }
    }
    Err(ToolError::ExecutionFailed(format!(
        "no existing parent directory for permission target '{}'",
        target.display()
    )))
}

#[cfg(test)]
#[path = "path_tests.rs"]
mod tests;
