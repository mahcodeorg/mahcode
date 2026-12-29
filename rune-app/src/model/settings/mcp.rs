//! MCP servers settings helpers.

/// Relative API path for listing a session's workspace MCP servers.
pub fn session_mcp_path(session_id: &str, refresh: bool) -> String {
    let base = format!("/api/sessions/{}/mcp", super::api::encode(session_id));
    if refresh {
        format!("{base}?refresh=1")
    } else {
        base
    }
}
