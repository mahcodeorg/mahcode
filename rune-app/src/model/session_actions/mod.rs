//! Session context-menu HTTP actions and helpers.

pub mod api;

/// Terminal command that resumes `session_id` in the TUI.
pub fn resume_command(session_id: &str, base_url: Option<&str>) -> String {
    let base = format!("mahcode tui --session {session_id}");
    match base_url {
        Some(url) => format!("{base} --address {url}"),
        _ => base,
    }
}
