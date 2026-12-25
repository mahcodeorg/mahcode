//! A personal bot's folder.

use std::path::{Path, PathBuf};

/// Where new bot folders go: `MAHCODE_BOTS_DIR`, else `~/mahcode-bots`.
pub(crate) fn default_root() -> Option<PathBuf> {
    if let Some(dir) = std::env::var_os("MAHCODE_BOTS_DIR").filter(|d| !d.is_empty()) {
        return Some(PathBuf::from(dir));
    }
    std::env::var_os("HOME")
        .filter(|h| !h.is_empty())
        .map(|home| PathBuf::from(home).join("mahcode-bots"))
}

/// Where a new personal bot's chat is compacted.
const COMPACT_TOKENS: i64 = 200_000;

/// [`COMPACT_TOKENS`], or four fifths of a smaller model window.
pub(crate) fn compact_tokens(state: &crate::AppState, model: Option<&str>) -> i64 {
    let window = crate::dispatch::resolve_configured_model(state, model)
        .ok()
        .and_then(|id| state.model_context_window(crate::routes::strip_model_effort_suffix(&id)));
    match window.and_then(|w| i64::try_from(w).ok()) {
        Some(window) if window < COMPACT_TOKENS => window * 4 / 5,
        _ => COMPACT_TOKENS,
    }
}

/// The bot's name as a folder name.
fn folder_name(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .map(|c| if c.is_control() || "/\\:*?\"<>|".contains(c) { '-' } else { c })
        .collect();
    let cleaned = cleaned.trim().trim_start_matches('.').trim();
    if cleaned.is_empty() { "bot".to_string() } else { cleaned.to_string() }
}

/// Create a folder for `name` under `root` that did not exist before.
pub(crate) fn create_new(root: &Path, name: &str) -> std::io::Result<PathBuf> {
    std::fs::create_dir_all(root)?;
    let base = folder_name(name);
    for attempt in 1..1000 {
        let candidate = if attempt == 1 {
            root.join(&base)
        } else {
            root.join(format!("{base} {attempt}"))
        };
        match std::fs::create_dir(&candidate) {
            Ok(()) => return candidate.canonicalize(),
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(error) => return Err(error),
        }
    }
    Err(std::io::Error::other("no free folder name"))
}
