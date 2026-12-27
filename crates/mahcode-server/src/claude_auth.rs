//! Long-lived OAuth token for the `claude` CLI processes mahcode starts.
//!
//! The CLI's own login keeps a short-lived access token (~8h) plus a rotating
//! refresh token. When several `claude` processes refresh at the same moment
//! one of them presents an already-rotated refresh token and the login can be
//! revoked, forcing `/login`. A token from `claude setup-token` (valid about a
//! year, never refreshed) avoids that. When one is found it is passed to every
//! spawned `claude` as `CLAUDE_CODE_OAUTH_TOKEN`.
//!
//! Lookup order (first hit wins, resolved once per daemon run):
//! 1. `CLAUDE_CODE_OAUTH_TOKEN` or `CLAUDE_OAUTH_TOKEN` in the daemon's env.
//! 2. The file named by `CLAUDE_CODE_OAUTH_TOKEN_FILE`, else
//!    `~/.config/mahcode/secrets/claude-oauth-token` when it exists.
//! 3. The same two variables exported by the user's login shell profile
//!    (`$SHELL -l -i -c`), because a launchd/systemd daemon never sources
//!    `~/.zprofile` / `~/.zshrc` itself.
//!
//! The token is never logged or persisted.

use std::path::PathBuf;
use std::sync::LazyLock;
#[cfg(unix)]
use std::time::Duration;

use tokio::sync::RwLock;

/// Variable the `claude` CLI reads.
pub const CLI_VAR: &str = "CLAUDE_CODE_OAUTH_TOKEN";
/// Shorter alias accepted from the user's environment.
pub const ALIAS_VAR: &str = "CLAUDE_OAUTH_TOKEN";
/// Path override for the token file.
pub const FILE_VAR: &str = "CLAUDE_CODE_OAUTH_TOKEN_FILE";

#[cfg(unix)]
const SHELL_TIMEOUT: Duration = Duration::from_secs(5);
const BEGIN: &str = "__MAHCODE_TOKEN_BEGIN__";
const END: &str = "__MAHCODE_TOKEN_END__";

/// `None` = not yet resolved; `Some(inner)` = cached resolved token (may be `None`).
static TOKEN: LazyLock<RwLock<Option<Option<String>>>> = LazyLock::new(|| RwLock::new(None));

/// Where a token was found (for a one-time log line; never the value).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TokenSource {
    Env,
    File,
    LoginShell,
}

/// Trims a candidate and rejects empty or whitespace-containing values.
pub fn clean_token(raw: &str) -> Option<String> {
    let token = raw.trim();
    (!token.is_empty() && !token.contains(char::is_whitespace)).then(|| token.to_string())
}

/// First usable value of `CLAUDE_CODE_OAUTH_TOKEN`, then `CLAUDE_OAUTH_TOKEN`.
pub fn pick_token(cli: Option<&str>, alias: Option<&str>) -> Option<String> {
    cli.and_then(clean_token).or_else(|| alias.and_then(clean_token))
}

/// Extracts the two values printed between markers by the shell probe,
/// ignoring anything profile scripts print around them.
pub fn parse_shell_output(out: &str) -> Option<String> {
    let start = out.find(BEGIN)? + BEGIN.len();
    let body = &out[start..];
    let body = &body[..body.find(END)?];
    let body = body.strip_prefix('\n').unwrap_or(body);
    let body = body.strip_suffix('\n').unwrap_or(body);
    let mut lines = body.splitn(2, '\n');
    let cli = lines.next();
    let alias = lines.next();
    pick_token(cli, alias)
}

fn token_file() -> Option<PathBuf> {
    if let Some(path) = std::env::var_os(FILE_VAR) {
        return Some(PathBuf::from(path));
    }
    Some(mahcode_core::platform::config_dir()?.join("secrets/claude-oauth-token"))
}

#[cfg(unix)]
async fn from_login_shell() -> Option<String> {
    let shell = std::env::var("SHELL").unwrap_or_else(|_| "/bin/zsh".to_string());
    let script = format!("printf '{BEGIN}\\n%s\\n%s\\n{END}' \"${CLI_VAR}\" \"${ALIAS_VAR}\"");
    let child = tokio::process::Command::new(shell)
        .args(["-l", "-i", "-c", &script])
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .kill_on_drop(true)
        .output();
    let output = tokio::time::timeout(SHELL_TIMEOUT, child).await.ok()?.ok()?;
    parse_shell_output(&String::from_utf8_lossy(&output.stdout))
}

#[cfg(not(unix))]
async fn from_login_shell() -> Option<String> {
    None
}

async fn resolve() -> Option<(String, TokenSource)> {
    let env = |key| std::env::var(key).ok();
    if let Some(token) = pick_token(env(CLI_VAR).as_deref(), env(ALIAS_VAR).as_deref()) {
        return Some((token, TokenSource::Env));
    }
    if let Some(path) = token_file()
        && let Ok(text) = tokio::fs::read_to_string(&path).await
        && let Some(token) = clean_token(&text)
    {
        return Some((token, TokenSource::File));
    }
    from_login_shell().await.map(|t| (t, TokenSource::LoginShell))
}

/// Extracts a long-lived `claude setup-token` OAuth token (`sk-ant-oat01-...`)
/// from terminal output, stripping ANSI escape sequences first.
pub fn extract_setup_token(raw: &str) -> Option<String> {
    extract_setup_token_streaming(raw, true)
}

/// Streaming variant of [`extract_setup_token`]: when `eof` is `false`, requires
/// a non-token delimiter (whitespace, newline, etc.) after the token so a chunk
/// boundary never returns a truncated prefix.
pub fn extract_setup_token_streaming(raw: &str, eof: bool) -> Option<String> {
    let cleaned = strip_ansi(raw);
    const PREFIX: &str = "sk-ant-oat01-";
    let start = cleaned.find(PREFIX)?;
    let rest = &cleaned[start..];
    let len = rest
        .chars()
        .take_while(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
        .map(char::len_utf8)
        .sum::<usize>();
    if !eof && len == rest.len() {
        return None;
    }
    let candidate = &rest[..len];
    if candidate.len() >= PREFIX.len() + 20 {
        clean_token(candidate)
    } else {
        None
    }
}

fn strip_ansi(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut chars = input.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '\x1b' {
            if matches!(chars.peek(), Some('[')) {
                chars.next();
                for c in chars.by_ref() {
                    if c.is_ascii_alphabetic() {
                        break;
                    }
                }
            } else if matches!(chars.peek(), Some(']')) {
                chars.next();
                while let Some(c) = chars.next() {
                    if c == '\x07' || (c == '\x1b' && matches!(chars.peek(), Some('\\'))) {
                        if c == '\x1b' {
                            chars.next();
                        }
                        break;
                    }
                }
            }
            continue;
        }
        out.push(ch);
    }
    out
}

/// Saves a long-lived Claude Code OAuth token to the secrets file and updates
/// the in-memory cache so running sessions pick it up without a restart.
pub async fn save_long_lived_token(raw: &str) -> std::io::Result<PathBuf> {
    let token = clean_token(raw).ok_or_else(|| {
        std::io::Error::new(std::io::ErrorKind::InvalidInput, "invalid Claude OAuth token")
    })?;
    let path = token_file().ok_or_else(|| {
        std::io::Error::new(std::io::ErrorKind::NotFound, "could not resolve mahcode config dir")
    })?;
    if let Some(parent) = path.parent() {
        tokio::fs::create_dir_all(parent).await?;
    }
    tokio::fs::write(&path, format!("{token}\n")).await?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = tokio::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600)).await;
    }
    *TOKEN.write().await = Some(Some(token));
    tracing::info!("saved long-lived Claude Code OAuth token");
    Ok(path)
}

/// Re-resolves the long-lived token from env/file and refreshes the in-memory cache.
pub async fn reload_oauth_token() -> Option<String> {
    let found = resolve().await;
    let token = found.as_ref().map(|(t, _)| t.clone());
    *TOKEN.write().await = Some(token.clone());
    token
}

/// The long-lived token, resolved on first use and cached (reloadable via
/// [`reload_oauth_token`] or [`save_long_lived_token`]).
pub async fn oauth_token() -> Option<String> {
    if let Some(cached) = TOKEN.read().await.as_ref() {
        return cached.clone();
    }
    let found = resolve().await;
    match &found {
        Some((_, source)) => tracing::info!(?source, "using long-lived Claude Code OAuth token"),
        None => tracing::debug!("no long-lived Claude Code OAuth token; claude uses its own login"),
    }
    let token = found.map(|(token, _)| token);
    *TOKEN.write().await = Some(token.clone());
    token
}

/// Sets `CLAUDE_CODE_OAUTH_TOKEN` on a `claude` command when a token is known.
pub async fn apply(cmd: &mut tokio::process::Command) {
    if let Some(token) = oauth_token().await {
        cmd.env(CLI_VAR, token);
    }
}

#[cfg(test)]
#[path = "claude_auth_tests.rs"]
mod tests;
