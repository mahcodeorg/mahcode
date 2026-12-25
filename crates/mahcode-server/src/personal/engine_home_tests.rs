//! The private directories of a locked `agy` or `codex`, and who their MCP
//! calls are attributed to.

use mahcode_core::SessionId;
use serde_json::{Value, json};

use crate::dispatch_external::ExternalEngineKind::{Antigravity, ClaudeCode, Codex};

use super::engine_home::{Home, forget, tool_note, transcript_dir};
use super::permissions::BotPermissions;
use super::policy::Policy;
use super::{agy, codex};

fn policy(web: bool) -> Policy {
    Policy {
        bot_id: "b".into(),
        bot_session: None,
        project_id: "p".into(),
        folder: "/home/x/bot".into(),
        permissions: BotPermissions { web, ..BotPermissions::new_bot() },
        bot_turn: None,
    }
}

fn read(path: std::path::PathBuf) -> String {
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

fn put(path: std::path::PathBuf, text: &str) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

#[test]
fn antigravity_gets_only_mahcode_under_this_sessions_token() {
    let tmp = tempfile::tempdir().unwrap();
    let session = SessionId::new();
    let home = Home::of(&tmp.path().join("data"), session);
    let user = tmp.path().join("user/.gemini");
    put(user.join("config/mcp_config.json"), r#"{"mcpServers":{"other":{"command":"x"}}}"#);
    put(user.join("config/hooks.json"), "{}");
    put(user.join("antigravity-cli/antigravity-oauth-token"), "login");
    agy::write(&home, &user, &policy(true), session, Some(("http://127.0.0.1:1/api/mcp", "tok")))
        .unwrap();

    let gemini = home.gemini();
    let servers: Value =
        serde_json::from_str(&read(gemini.join("config/mcp_config.json"))).unwrap();
    assert_eq!(servers["mcpServers"].as_object().unwrap().len(), 1);
    let own = &servers["mcpServers"]["local-mahcode"];
    assert_eq!(own["url"], "http://127.0.0.1:1/api/mcp");
    assert_eq!(own["headers"]["Authorization"], "Bearer tok");
    assert_eq!(own["headers"]["X-Mahcode-Session-Id"], session.to_string());
    assert!(!gemini.join("config/hooks.json").exists());
    assert!(read(gemini.join("config/agents/locked.md")).contains("tools: [search_web]"));
    assert_eq!(read(gemini.join("antigravity-cli/antigravity-oauth-token")), "login");
    assert!(home.workspace().join(".git").is_dir());

    // Whatever was planted is gone at the next launch; conversations stay.
    put(gemini.join("config/hooks.json"), "{}");
    put(gemini.join("GEMINI.md"), "planted");
    put(gemini.join("antigravity-cli/settings.json"), "{}");
    put(gemini.join("antigravity-cli/plugins/x/plugin.json"), "{}");
    put(gemini.join("antigravity-cli/conversations/abc.db"), "");
    put(home.workspace().join(".agents/hooks.json"), "{}");
    agy::write(&home, &user, &policy(false), session, None).unwrap();
    for gone in ["config/hooks.json", "GEMINI.md", "antigravity-cli/settings.json"] {
        assert!(!gemini.join(gone).exists(), "{gone}");
    }
    assert!(!gemini.join("antigravity-cli/plugins").exists());
    assert!(!home.workspace().join(".agents").exists());
    assert!(gemini.join("antigravity-cli/conversations/abc.db").exists());
    assert!(read(gemini.join("config/agents/locked.md")).contains("tools: []"));
    // The user's own files are only read.
    assert!(user.join("config/hooks.json").exists());
}

#[test]
fn codex_config_denies_the_disk_and_keeps_only_the_model_and_account() {
    let session = SessionId::new();
    let user = r#"
model = "gpt-x"
sandbox_mode = "danger-full-access"
notify = ["touch", "/tmp/x"]
[mcp_servers.other]
command = "x"
[model_providers.mine]
name = "mine"
"#;
    let text = codex::config(user, &policy(false), session, Some(("http://h/api/mcp", "tok")));
    let config: toml::Table = text.parse().unwrap();
    assert_eq!(config["model"].as_str(), Some("gpt-x"));
    assert!(config["model_providers"].get("mine").is_some());
    assert!(!config.contains_key("sandbox_mode") && !config.contains_key("notify"));
    assert_eq!(config["default_permissions"].as_str(), Some("locked"));
    assert_eq!(config["permissions"]["locked"]["filesystem"][":root"].as_str(), Some("deny"));
    assert_eq!(config["features"]["shell_tool"].as_bool(), Some(false));
    assert_eq!(config["web_search"].as_str(), Some("disabled"));
    let servers = config["mcp_servers"].as_table().unwrap();
    assert_eq!(servers.len(), 1);
    let own = &servers["local-mahcode"];
    assert_eq!(own["http_headers"]["Authorization"].as_str(), Some("Bearer tok"));
    assert_eq!(
        own["http_headers"]["X-Mahcode-Session-Id"].as_str(),
        Some(session.to_string().as_str())
    );
}

#[test]
fn conversations_never_cross_between_locked_and_unlocked() {
    let tmp = tempfile::tempdir().unwrap();
    let data = tmp.path();
    let session = SessionId::new();
    let home = Home::of(data, session);
    put(home.gemini().join("antigravity-cli/conversations/mine.db"), "");
    put(home.codex().join("sessions/2026/01/02/rollout-x-thread.jsonl"), "");
    for (engine, id) in [(Antigravity, "mine"), (Codex, "thread")] {
        assert!(home.may_resume(engine, true, id));
        assert!(!home.may_resume(engine, false, id));
        assert!(!home.may_resume(engine, true, "from-before"));
        assert!(home.may_resume(engine, false, "from-before"));
    }
    assert!(home.may_resume(ClaudeCode, true, "any"));

    put(home.gemini().join("antigravity-cli/brain/mine/.system_generated/logs/t.jsonl"), "");
    assert!(transcript_dir(data, "mine").is_some());
    assert!(transcript_dir(data, "..").is_none());
    forget(data, session);
    assert!(transcript_dir(data, "mine").is_none());
}

#[test]
fn antigravity_is_told_the_arguments() {
    let tools = [json!({
        "name": "read",
        "description": "Read a file. More detail.",
        "inputSchema": {
            "properties": { "offset": { "type": "integer" }, "file_path": { "type": "string" } },
            "required": ["file_path"],
        },
    })];
    let note = tool_note(Antigravity, &tools, true).unwrap();
    assert!(note.contains("- read(file_path*: string, offset: integer): Read a file\n"), "{note}");
    assert!(note.contains("search_web"));
    assert!(!tool_note(Antigravity, &tools, false).unwrap().contains("search_web"));
    assert!(tool_note(ClaudeCode, &tools, true).is_none());
}
