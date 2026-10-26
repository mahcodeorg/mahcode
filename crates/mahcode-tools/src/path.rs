//! Centralized path resolution for `mahcode-tools`.
//!
//! Every tool that takes a caller-supplied path (`read`, `write`, `edit`,
//! `patch`) resolves it through [`resolve_path`] so the path-traversal guard
//! and the non-existent-ancestor handling live in exactly one place.

use std::path::{Path, PathBuf};

/// Resolve `input` relative to `workspace` and confirm it stays inside the
/// workspace, rejecting path traversal attempts.
///
/// Handles both relative and absolute paths. When the target (or some of its
/// ancestors) does not exist yet — exactly what `write` and `patch` need
/// before creating new files — the longest existing ancestor is canonicalized
/// and the non-existent suffix is re-attached, so callers can still create
/// parent directories afterward. Nothing is created on disk by this function.
pub fn resolve_path(workspace: &Path, input: &str) -> Result<PathBuf, String> {
    let workspace = workspace
        .canonicalize()
        .map_err(|e| format!("workspace directory is not accessible: {e}"))?;

    let candidate = if Path::new(input).is_absolute() {
        PathBuf::from(input)
    } else {
        workspace.join(input)
    };

    // Walk up to the longest existing ancestor so it can be canonicalized,
    // collecting the non-existent suffix components to re-attach afterward.
    let mut existing = candidate.clone();
    let mut suffix: Vec<std::ffi::OsString> = Vec::new();
    while !existing.exists() {
        let Some(parent) = existing.parent() else {
            break;
        };
        let file_name = existing
            .file_name()
            .ok_or_else(|| format!("path '{input}' has no file name"))?
            .to_owned();
        existing = parent.to_path_buf();
        suffix.push(file_name);
    }

    let canonical = existing
        .canonicalize()
        .map_err(|e| format!("failed to resolve path '{input}': {e}"))?;

    let mut normalized = canonical;
    for component in suffix.iter().rev() {
        normalized.push(component);
    }

    // `Path::starts_with` compares path components, so a sibling such as
    // `/workspace2/file` cannot masquerade as being inside `/workspace`.
    if !normalized.starts_with(&workspace) {
        return Err(format!("path '{input}' escapes the workspace directory"));
    }

    Ok(normalized)
}
