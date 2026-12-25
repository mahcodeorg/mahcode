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
fn antigravity_gets_deny_rules_and_no_skip_flag() {
    let list = args(
        ExternalEngineKind::Antigravity,
        &policy(BotPermissions::new_bot()),
        SessionId::new(),
        &Host { mcp_servers: vec!["other".into()], ..Host::default() },
    );
    assert_eq!(list.len(), 2);
    let settings: Value = serde_json::from_str(after(&list, "--settings")).unwrap();
    let rules = |k: &str| settings["permissions"][k].to_string();
    assert!(rules("allow").contains("write_file(/home/x/bot)"));
    assert!(!rules("allow").contains("command"));
    assert!(rules("deny").contains("command(*)") && rules("deny").contains("mcp(other/*)"));
    assert_eq!(settings["allowNonWorkspaceAccess"], false);
}

#[test]
fn codex_is_sandboxed_and_says_what_it_cannot_do() {
    let list = args(
        ExternalEngineKind::Codex,
        &policy(BotPermissions::new_bot()),
        SessionId::new(),
        &Host::default(),
    );
    assert!(list.contains(&"sandbox_mode=\"workspace-write\"".to_string()), "{list:?}");
    assert!(list.iter().all(|a| !a.contains("bypass")));
    let weak = unenforced(Some("codex/default"), &BotPermissions::new_bot());
    assert!(weak.contains_key("commands") && !weak.contains_key("files"));
    assert!(unenforced(Some("wirellm/main"), &BotPermissions::default()).is_empty());
}

#[test]
fn locked_notes_warn_without_refusing_antigravity_or_codex() {
    for model in ["antigravity/gemini-4-hydrogen-medium", "codex/default"] {
        let notes = locked_notes(Some(model));
        let note = notes
            .get("files_elsewhere")
            .unwrap_or_else(|| panic!("missing files_elsewhere note for {model}"));
        assert!(note.contains("prompt-instructed"), "{model}: {note}");
        assert!(!note.contains("can't use"), "{model}: {note}");
        assert!(notes.contains_key("commands"), "{model}: {notes:?}");
        assert!(notes.contains_key("browser"), "{model}: {notes:?}");
    }
    let claude_notes = locked_notes(Some("claude-code/sonnet"));
    assert!(!claude_notes.contains_key("files_elsewhere"));
    assert!(claude_notes.contains_key("commands"));
    assert!(claude_notes.contains_key("browser"));
}
