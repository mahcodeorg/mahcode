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
#[cfg(unix)]
use std::time::Duration;

use tokio::sync::OnceCell;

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

static TOKEN: OnceCell<Option<String>> = OnceCell::const_new();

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
    let home = mahcode_core::platform::home_dir()?;
    Some(home.join(".config/mahcode/secrets/claude-oauth-token"))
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

/// The long-lived token, resolved on first use and cached for the daemon run.
pub async fn oauth_token() -> Option<&'static str> {
    TOKEN
        .get_or_init(|| async {
            let found = resolve().await;
            match &found {
                Some((_, source)) => tracing::info!(?source, "using long-lived Claude Code OAuth token"),
                None => tracing::debug!("no long-lived Claude Code OAuth token; claude uses its own login"),
            }
            found.map(|(token, _)| token)
        })
        .await
        .as_deref()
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
