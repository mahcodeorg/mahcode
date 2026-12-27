//! Reads the sign-in link, code prompt and device code from a CLI's terminal
//! output. Only links to the provider's own sign-in pages are taken.

use url::Url;

use super::SignIn;
use crate::claude_auth::strip_ansi;
use crate::dispatch_external::ExternalEngineKind;

fn hosts(engine: ExternalEngineKind) -> &'static [&'static str] {
    match engine {
        ExternalEngineKind::ClaudeCode => {
            &["claude.ai", "claude.com", "platform.claude.com", "console.anthropic.com"]
        }
        ExternalEngineKind::Codex => &["auth.openai.com"],
        ExternalEngineKind::Antigravity => &["accounts.google.com"],
    }
}

fn allowed(engine: ExternalEngineKind, url: &Url) -> bool {
    url.scheme() == "https"
        && url.port().is_none()
        && url.username().is_empty()
        && url.password().is_none()
        && url.host_str().is_some_and(|host| hosts(engine).contains(&host))
        // A sign-in page, not a docs or help link.
        && ["/oauth", "/o/oauth2/", "/codex/device"].iter().any(|part| url.path().contains(part))
}

/// The first complete sign-in link in raw terminal output. A link ends at a
/// blank or control character; one still arriving has none yet.
pub(crate) fn find_link(engine: ExternalEngineKind, raw: &str) -> Option<Url> {
    raw.match_indices("https://").find_map(|(start, _)| {
        let rest = &raw[start..];
        let end = rest.find(|c: char| {
            c.is_whitespace() || c.is_control() || matches!(c, '"' | '\'' | '<' | '>' | '`')
        })?;
        Url::parse(&rest[..end]).ok().filter(|url| allowed(engine, url))
    })
}

fn returns_to_localhost(url: &Url) -> bool {
    url.query_pairs()
        .filter(|(key, _)| key == "redirect_uri")
        .filter_map(|(_, value)| Url::parse(&value).ok())
        .any(|redirect| matches!(redirect.host_str(), Some("localhost" | "127.0.0.1" | "[::1]")))
}

/// Terminal text without escapes and blanks: full-screen prompts place words
/// with cursor moves, so the spaces between them are not there.
fn compact(raw: &str) -> String {
    strip_ansi(raw)
        .chars()
        .filter(|c| !c.is_whitespace())
        .collect::<String>()
        .to_lowercase()
}

fn asks_for_code(raw: &str) -> bool {
    let text = compact(raw);
    text.contains("pastecodehere") || text.contains("pastetheauthorizationcode")
}

/// Whether the CLI said the pasted code did not work.
pub(crate) fn code_rejected(raw: &str) -> bool {
    let text = compact(raw);
    ["oautherror", "couldn'tlogin", "wasn'taccepted", "tokenexchangefailed", "invalid_grant"]
        .iter()
        .any(|said| text.contains(said))
}

/// Codex's one-time code, such as `AB12-CDE34`, printed after its label.
fn device_code(raw: &str) -> Option<String> {
    let text = strip_ansi(raw);
    let after = &text[text.find("one-time code")?..];
    // The last piece may still be arriving.
    let complete = &after[..after.rfind(char::is_whitespace)?];
    complete.split_whitespace().find_map(|word| {
        let (head, tail) = word.split_once('-')?;
        let part = |p: &str| {
            (4..=6).contains(&p.len()) && p.chars().all(|c| c.is_ascii_uppercase() || c.is_ascii_digit())
        };
        (part(head) && part(tail)).then(|| word.to_string())
    })
}

/// What the person needs, once the output holds it.
pub(crate) fn sign_in(engine: ExternalEngineKind, args: &[&str], raw: &str) -> Option<SignIn> {
    let url = find_link(engine, raw)?;
    let device = args.contains(&"--device-auth");
    let user_code = if device { Some(device_code(raw)?) } else { None };
    let accepts_code = !device && asks_for_code(raw);
    Some(SignIn {
        this_computer_only: !accepts_code && returns_to_localhost(&url),
        url: url.into(),
        user_code,
        accepts_code,
    })
}

/// A pasted code (or callback link): printable, without blanks or anything
/// that could act as a keystroke in the terminal.
pub(crate) fn clean_code(raw: &str) -> Option<String> {
    let code = raw.trim();
    ((4..=4096).contains(&code.len()) && code.chars().all(|c| c.is_ascii_graphic()))
        .then(|| code.to_string())
}

#[cfg(test)]
#[path = "link_tests.rs"]
mod tests;
