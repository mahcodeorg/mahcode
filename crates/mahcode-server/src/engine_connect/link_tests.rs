//! The samples are what the real CLIs printed on Linux (parameters shortened).

use super::*;
use ExternalEngineKind::{Antigravity, ClaudeCode, Codex};

const CLAUDE_LOGIN: &str = "Opening browser to sign in…\r\nIf the browser didn't open, visit:\r\n\
\x1b]8;;https://claude.ai/oauth/authorize?z-abc\x07\x1b[94mhttps://claude.ai/oauth/authorize?z-abc\x1b[39m\x1b]8;;\x07\r\n\
Paste code here if prompted > ";
/// The full-screen prompt places words with cursor moves.
const CLAUDE_SETUP: &str = "\x1b]8;id=x;https://claude.ai/oauth/authorize?z-def\x07https://claude.ai/oauth/authorize?z-def\x1b]8;;\x07\r\r\n\
\r\r\n\x1b[2GPaste\x1b[8Gcode\x1b[13Ghere\x1b[18Gif\x1b[21Gprompted\r\r\n";
const CODEX_BROWSER: &str = "Starting local login server on http://localhost:1455.\r\nIf your browser did not open, navigate to this URL to authenticate:\r\n\r\n\
https://auth.openai.com/oauth/authorize?response_type=code&redirect_uri=http%3A%2F%2F127.0.0.1%3A1455%2Fauth%2Fcallback&state=s\r\n";
const CODEX_DEVICE: &str = "1. Open this link in your browser and sign in to your account\r\n   \x1b[94mhttps://auth.openai.com/codex/device\x1b[0m\r\n\r\n\
2. Enter this one-time code \x1b[90m(expires in 15 minutes)\x1b[0m\r\n   \x1b[94mQ2HZ-JWTYE\x1b[0m\r\n\r\n";
const AGY_HEADLESS: &str = "Browser sign-in isn't available here (no graphical display available); switching to manual code entry.\r\n\r\n\
Open this URL in a browser to sign in with Google:\r\n\r\n  https://accounts.google.com/o/oauth2/auth?redirect_uri=https%3A%2F%2Fantigravity.google%2Foauth-callback&state=s\r\n\r\n\
Paste the authorization code (or full callback URL) and press Enter:\r\n";
const AGY_BROWSER: &str = "Opening your browser to sign in with Google...\r\nIf the browser doesn't open automatically, visit:\r\n\r\n\
  https://accounts.google.com/o/oauth2/auth?redirect_uri=http%3A%2F%2Flocalhost%3A39239%2Fauth%2Fcallback&state=s\r\n\r\nWaiting for sign-in to complete...\r\n";

fn read(engine: ExternalEngineKind, args: &[&str], raw: &str) -> SignIn {
    sign_in(engine, args, raw).expect("a sign-in link")
}

#[test]
fn reads_each_cli() {
    for raw in [CLAUDE_LOGIN, CLAUDE_SETUP] {
        let found = read(ClaudeCode, &["setup-token"], raw);
        assert!(found.url.starts_with("https://claude.ai/oauth/authorize?z-"), "{}", found.url);
        assert!(found.accepts_code && !found.this_computer_only);
    }
    let codex = read(Codex, &["login"], CODEX_BROWSER);
    assert!(codex.this_computer_only && !codex.accepts_code && codex.user_code.is_none());
    let device = read(Codex, &["login", "--device-auth"], CODEX_DEVICE);
    assert_eq!(device.url, "https://auth.openai.com/codex/device");
    assert_eq!(device.user_code.as_deref(), Some("Q2HZ-JWTYE"));
    assert!(!device.this_computer_only && !device.accepts_code);
    let headless = read(Antigravity, &["login"], AGY_HEADLESS);
    assert!(headless.accepts_code && !headless.this_computer_only);
    let browser = read(Antigravity, &["login"], AGY_BROWSER);
    assert!(!browser.accepts_code && browser.this_computer_only);
}

#[test]
fn takes_only_https_sign_in_pages_of_the_provider() {
    for bad in [
        "http://claude.ai/oauth/authorize ",
        "https://claude.ai.evil.example/oauth/authorize ",
        "https://evil.example/oauth/?u=https%3A%2F%2Fclaude.ai ",
        "https://claude.ai@evil.example/oauth ",
        "https://user:pw@claude.ai/oauth ",
        "https://claude.ai:8443/oauth ",
        "https://claude.ai/docs/setup ",
        "https://accounts.google.com/o/oauth2/auth ",
    ] {
        assert_eq!(find_link(ClaudeCode, bad), None, "{bad}");
    }
    let later = "see https://claude.ai/docs then https://platform.claude.com/oauth/x\n";
    assert_eq!(find_link(ClaudeCode, later).unwrap().host_str(), Some("platform.claude.com"));
}

#[test]
fn waits_for_the_whole_link_and_device_code() {
    assert_eq!(find_link(ClaudeCode, "https://claude.ai/oauth/authorize?cli"), None);
    let half = &CODEX_DEVICE[..CODEX_DEVICE.find("JWTYE").unwrap() + 4];
    assert_eq!(sign_in(Codex, &["login", "--device-auth"], half), None);
}

#[test]
fn a_token_in_the_output_is_never_part_of_what_is_shown() {
    let raw = format!("sk-ant-oat01-{} {CLAUDE_SETUP}", "a".repeat(40));
    let shown = read(ClaudeCode, &["setup-token"], &raw);
    assert!(!format!("{shown:?}").contains("sk-ant-"));
}

#[test]
fn a_pasted_code_cannot_carry_keystrokes() {
    assert_eq!(clean_code("  abc123#state_-. \n").as_deref(), Some("abc123#state_-."));
    for bad in ["", "ab", "two words", "code\rmore", "code\u{3}", "\x1b[A", &"x".repeat(5000)] {
        assert_eq!(clean_code(bad), None, "{bad:?}");
    }
}

#[test]
fn recognises_a_refused_code() {
    assert!(code_rejected("\x1b[38;5;211m✘\x1b[4GOAuth error: That code wasn't accepted."));
    assert!(code_rejected("Couldn't log in: That code wasn't accepted."));
    assert!(code_rejected("Error: token exchange failed: oauth2: \"invalid_grant\""));
    assert!(!code_rejected("Finishing sign-in…"));
}
