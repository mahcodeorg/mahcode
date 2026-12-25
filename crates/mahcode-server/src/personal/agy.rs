//! Antigravity for a locked bot: its private config directory
//! ([`super::engine_home`]) and flags.
//!
//! The directory holds mahcode's MCP server, an agent without built-in tools,
//! and no hooks, rules, skills or plugins.

use std::path::Path;

use mahcode_core::SessionId;
use serde_json::{Map, json};

use super::engine_home::{Home, SERVER, clear, private_dir, share_login, write_private};
use super::permissions::Permission;
use super::policy::Policy;

const AGENT: &str = "locked";
/// What survives in `antigravity-cli/` from one launch to the next, besides the
/// conversation summaries.
const KEPT: [&str; 6] =
    ["conversations", "brain", "annotations", "implicit", "media_cas", "installation_id"];
/// Where `agy` keeps a sign-in when there is no keyring, relative to `.gemini`.
const LOGIN_FILES: [&str; 2] = ["antigravity-cli/antigravity-oauth-token", "oauth_creds.json"];

/// Write the config directory afresh. `server` is the daemon's `/api/mcp` URL
/// and the token of this turn; `user_gemini` is the user's own `.gemini`.
pub(crate) fn write(
    home: &Home,
    user_gemini: &Path,
    policy: &Policy,
    session_id: SessionId,
    server: Option<(&str, &str)>,
) -> std::io::Result<()> {
    home.reset_workspace()?;
    let gemini = home.gemini();
    let cli = gemini.join("antigravity-cli");
    clear(&gemini, |name| name == "antigravity-cli")?;
    clear(&cli, |name| KEPT.contains(&name) || name.starts_with("conversation_summaries."))?;
    for file in LOGIN_FILES {
        share_login(&user_gemini.join(file), &gemini.join(file))?;
    }
    let config = gemini.join("config");
    private_dir(&config.join("agents"))?;
    let tools = if policy.allows(Permission::Web) { "[search_web]" } else { "[]" };
    write_private(
        &config.join("agents").join(format!("{AGENT}.md")),
        &format!(
            "---\nname: {AGENT}\ndescription: A personal bot locked to its folder.\ntools: {tools}\n---\n\
             You are a personal assistant. Follow the instructions in the conversation.\n"
        ),
    )?;
    write_private(&config.join("config.json"), r#"{"plugins":{"swarm":{"enabled":false}}}"#)?;
    let mut servers = Map::new();
    if let Some((url, token)) = server {
        servers.insert(
            SERVER.into(),
            json!({ "url": url, "headers": {
                "Authorization": format!("Bearer {token}"),
                crate::external_permissions::MCP_SESSION_HEADER: session_id.to_string(),
            }}),
        );
    }
    write_private(&config.join("mcp_config.json"), &json!({ "mcpServers": servers }).to_string())
}

/// The flags of a locked launch. The agent removes `agy`'s own tools; the deny
/// rules hold should a version ignore it.
pub(crate) fn args(home: &Home) -> Vec<String> {
    let settings = json!({
        "toolPermission": "request-review",
        "agentMode": "",
        "allowNonWorkspaceAccess": false,
        "trustedWorkspaces": [home.workspace()],
        "permissions": {
            "allow": [format!("mcp({SERVER}/*)")],
            "deny": ["read_file(*)", "write_file(*)", "command(*)", "execute_url(*)", "read_url(*)"],
        },
    });
    vec![
        format!("--gemini_dir={}", home.gemini().display()),
        // A shared server has its own environment, config and sessions.
        "--no-server".into(),
        "--disable-slash-commands".into(),
        "--agent".into(),
        AGENT.into(),
        "--settings".into(),
        settings.to_string(),
    ]
}
