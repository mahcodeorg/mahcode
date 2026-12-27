use super::flow::auth_attempts;
use super::parse_engine;
use crate::dispatch_external::ExternalEngineKind;

#[test]
fn parse_engine_maps_known_slugs() {
    assert_eq!(
        parse_engine("claude-code"),
        Some((ExternalEngineKind::ClaudeCode, "claude-code"))
    );
    assert_eq!(parse_engine("codex"), Some((ExternalEngineKind::Codex, "codex")));
    assert_eq!(
        parse_engine("antigravity"),
        Some((ExternalEngineKind::Antigravity, "antigravity"))
    );
    assert_eq!(parse_engine("unknown"), None);
}

#[test]
fn auth_attempts_prefers_claude_setup_token_then_auth_login() {
    assert_eq!(
        auth_attempts(ExternalEngineKind::ClaudeCode, false),
        &[&["setup-token"][..], &["auth", "login"][..]]
    );
    assert_eq!(
        auth_attempts(ExternalEngineKind::Antigravity, false),
        &[&["login"][..]]
    );
    assert_eq!(auth_attempts(ExternalEngineKind::Codex, false), &[&["login"][..]]);
    assert_eq!(
        auth_attempts(ExternalEngineKind::Codex, true),
        &[&["login", "--device-auth"][..]]
    );
}
