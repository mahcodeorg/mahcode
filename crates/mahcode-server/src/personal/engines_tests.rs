//! The flags each CLI engine gets.

use mahcode_core::SessionId;
use serde_json::Value;

use crate::dispatch_external::ExternalEngineKind;

use super::engines::{Host, args, locked_notes, unenforced};
use super::permissions::BotPermissions;
use super::policy::Policy;

fn policy(permissions: BotPermissions) -> Policy {
    Policy {
        bot_id: "b".into(),
        bot_session: None,
        project_id: "p".into(),
        folder: "/home/x/bot".into(),
        permissions,
        bot_turn: None,
    }
}

fn after<'a>(args: &'a [String], flag: &str) -> &'a str {
    let at = args.iter().position(|a| a == flag).unwrap_or_else(|| panic!("{flag} in {args:?}"));
    &args[at + 1]
}

fn claude(permissions: BotPermissions) -> Vec<String> {
    let host = Host { mcp_servers: vec!["other".into()], ..Host::default() };
    args(ExternalEngineKind::ClaudeCode, &policy(permissions), SessionId::new(), &host)
}

#[test]
fn claude_gets_only_the_switched_on_tools() {
    let all_off = claude(BotPermissions { files_elsewhere: true, files: true, ..Default::default() });
    assert!(!after(&all_off, "--tools").contains("Bash"));

    assert_eq!(after(&all_off, "--setting-sources"), "");
    assert!(all_off.contains(&"--strict-mcp-config".to_string()));
    assert!(!all_off.iter().any(|a| a == "--dangerously-skip-permissions"));

    // Locked: none of its own tools that touch this computer, whatever is on.
    let locked = claude(BotPermissions {
        commands: true,
        browser: true,
        mcp: true,
        ..BotPermissions::new_bot()
    });
    assert_eq!(after(&locked, "--tools"), "TodoWrite,WebSearch");
    assert_eq!(after(&locked, "--allowedTools"), "mcp__local-mahcode,WebSearch");
    assert!(locked.contains(&"--restricted".to_string()));
    assert!(locked.contains(&"--no-chrome".to_string()));
    assert_eq!(after(&locked, "--permission-mode"), "default");

    let full = claude(BotPermissions {
        files: true,
        files_elsewhere: true,
        commands: true,
        mcp: true,
        ..Default::default()
    });
    let allowed = after(&full, "--allowedTools");
    assert!(allowed.contains("Read") && allowed.contains("Bash") && allowed.contains("mcp__other"));
}

#[test]
fn unlocked_antigravity_gets_rules_its_own_server_and_no_skip_flag() {
    let list = args(
        ExternalEngineKind::Antigravity,
        &policy(BotPermissions { files: true, files_elsewhere: true, ..Default::default() }),
        SessionId::new(),
        &Host { mcp_servers: vec!["other".into()], ..Host::default() },
    );
    assert_eq!(list.len(), 3);
    assert_eq!(list[0], "--no-server");
    let settings: Value = serde_json::from_str(after(&list, "--settings")).unwrap();
    let rules = |k: &str| settings["permissions"][k].to_string();
    assert!(rules("allow").contains("write_file(*)") && !rules("allow").contains("command"));
    assert!(rules("deny").contains("command(*)") && rules("deny").contains("mcp(other/*)"));
}

#[test]
fn locked_antigravity_has_its_own_config_and_no_tool_of_its_own() {
    let session = SessionId::new();
    let everything =
        BotPermissions { commands: true, browser: true, mcp: true, ..BotPermissions::new_bot() };
    let list = args(ExternalEngineKind::Antigravity, &policy(everything), session, &Host::default());
    let dir = list.iter().find_map(|a| a.strip_prefix("--gemini_dir=")).unwrap();
    let normalized = dir.replace('\\', "/");
    assert!(normalized.ends_with(&format!("locked-engines/{session}/gemini")), "{dir}");
    assert!(list.contains(&"--no-server".to_string()));
    assert_eq!(after(&list, "--agent"), "locked");
    assert!(!list.iter().any(|a| a == "--dangerously-skip-permissions"));
    let settings: Value = serde_json::from_str(after(&list, "--settings")).unwrap();
    assert_eq!(settings["allowNonWorkspaceAccess"], false);
    assert_eq!(settings["permissions"]["allow"], serde_json::json!(["mcp(local-mahcode/*)"]));
    let deny = settings["permissions"]["deny"].to_string();
    for rule in ["read_file(*)", "write_file(*)", "command(*)", "execute_url(*)", "read_url(*)"] {
        assert!(deny.contains(rule), "{rule}");
    }
    assert!(!deny.contains("/home/x/bot"));
}

#[test]
fn codex_locked_takes_no_sandbox_flag_and_unlocked_stays_as_it_was() {
    let locked = args(
        ExternalEngineKind::Codex,
        &policy(BotPermissions::new_bot()),
        SessionId::new(),
        &Host::default(),
    );
    assert_eq!(locked, ["--strict-config", "--ignore-rules"]);
    let open = BotPermissions { files: true, files_elsewhere: true, ..Default::default() };
    let unlocked =
        args(ExternalEngineKind::Codex, &policy(open), SessionId::new(), &Host::default());
    assert!(unlocked.contains(&"sandbox_mode=\"danger-full-access\"".to_string()), "{unlocked:?}");
}

#[test]
fn a_locked_bot_is_held_the_same_on_every_engine() {
    for model in ["antigravity/gemini-4-hydrogen-medium", "codex/default", "claude-code/sonnet"] {
        assert!(unenforced(Some(model), &BotPermissions::new_bot()).is_empty(), "{model}");
    }
    let open = BotPermissions { files_elsewhere: true, files: true, ..Default::default() };
    assert!(unenforced(Some("codex/default"), &open).contains_key("commands"));
    assert!(unenforced(Some("wirellm/main"), &BotPermissions::default()).is_empty());
    let notes = locked_notes();
    assert!(!notes.contains_key("files_elsewhere"));
    assert!(notes.contains_key("commands") && notes.contains_key("browser"));
}
