//! The folder path given when a project is added.

use std::path::{Path, PathBuf};

use crate::ServerError;

/// `raw` without surrounding space and one pair of quotes. Windows "Copy as
/// path" wraps the path in double quotes.
pub(crate) fn unquote(raw: &str) -> &str {
    let text = raw.trim();
    ['"', '\'']
        .iter()
        .find_map(|quote| text.strip_prefix(*quote)?.strip_suffix(*quote))
        .map_or(text, str::trim)
}

/// The path to store for a new project: absolute, and an existing folder.
/// Projects already registered are never checked again.
pub(crate) fn new_project_path(raw: &str) -> Result<String, ServerError> {
    let text = unquote(raw);
    if text.is_empty() {
        return Err(ServerError::BadRequest("Enter the folder of the project.".into()));
    }
    let path = Path::new(text);
    if !path.is_absolute() {
        return Err(ServerError::BadRequest(format!(
            "'{text}' is not a full path. Enter one that starts with {}.",
            if cfg!(windows) { r"a drive letter, like C:\, or \\server\share" } else { "/" }
        )));
    }
    match std::fs::metadata(path) {
        Ok(meta) if meta.is_dir() => {}
        Ok(_) => return Err(ServerError::BadRequest(format!("'{text}' is a file, not a folder."))),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return Err(ServerError::BadRequest(format!("The folder '{text}' does not exist.")));
        }
        Err(error) => {
            return Err(ServerError::BadRequest(format!("Cannot open the folder '{text}': {error}")));
        }
    }
    // Windows accepts both separators: store one spelling of a folder.
    if cfg!(windows) {
        let normal: PathBuf = path.components().collect();
        return Ok(normal.to_string_lossy().into_owned());
    }
    Ok(text.to_string())
}

#[cfg(test)]
#[path = "project_path_tests.rs"]
mod tests;
