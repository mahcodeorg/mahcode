//! Long-lived OAuth token for the `claude` CLI processes mahcode starts.
//!
//! The CLI's own login keeps a short-lived access token (~8h) plus a rotating
//! refresh token. When several `claude` processes refresh at the same moment
//! one of them presents an already-rotated refresh token and the login can be
//! revoked, forcing `/login`. A token from `claude setup-token` (valid about a
//! year, never refreshed) avoids that. When one is found it is passed to every
//! spawned `claude` as `CLAUDE_CODE_OAUTH_TOKEN`.
//!
//! Lookup order (first hit wins; the env and the file are read on every use):
//! 1. `CLAUDE_CODE_OAUTH_TOKEN` or `CLAUDE_OAUTH_TOKEN` in the daemon's env.
//! 2. The file named by `CLAUDE_CODE_OAUTH_TOKEN_FILE`, else
//!    `~/.config/mahcode/secrets/claude-oauth-token` when it exists.
//! 3. The same two variables exported by the user's login shell profile
//!    (`$SHELL -l -i -c`), because a launchd/systemd daemon never sources
//!    `~/.zprofile` / `~/.zshrc` itself. The shell is asked once per daemon run
//!    (again only after it failed or timed out).
//!
//! A token one-click Connect just saved wins over all three until the file
//! changes. The token is never logged; only Connect writes it, mode 0600.

use std::future::Future;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::LazyLock;
use std::time::{Duration, Instant};

use tokio::sync::Mutex;

/// Variable the `claude` CLI reads.
pub const CLI_VAR: &str = "CLAUDE_CODE_OAUTH_TOKEN";
/// Shorter alias accepted from the user's environment.
pub const ALIAS_VAR: &str = "CLAUDE_OAUTH_TOKEN";
/// Path override for the token file.
pub const FILE_VAR: &str = "CLAUDE_CODE_OAUTH_TOKEN_FILE";

#[cfg(unix)]
const SHELL_TIMEOUT: Duration = Duration::from_secs(5);
/// How soon a failed or timed-out shell probe may be tried again.
const SHELL_RETRY: Duration = Duration::from_secs(600);
const BEGIN: &str = "__MAHCODE_TOKEN_BEGIN__";
const END: &str = "__MAHCODE_TOKEN_END__";

/// Where a token was found (for a log line; never the value).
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

/// The token file, and whether it is the one mahcode manages itself.
fn token_file() -> Option<(PathBuf, bool)> {
    if let Some(path) = std::env::var_os(FILE_VAR) {
        return Some((PathBuf::from(path), false));
    }
    let path = mahcode_core::platform::config_dir()?.join("secrets/claude-oauth-token");
    Some((path, true))
}

/// What the user's login shell said.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum ShellProbe {
    Answered(Option<String>),
    /// It could not be started, timed out or printed no answer.
    #[cfg_attr(not(unix), allow(dead_code))]
    Failed,
}

pub(crate) type ShellFuture = Pin<Box<dyn Future<Output = ShellProbe> + Send>>;

#[cfg(unix)]
async fn from_login_shell() -> ShellProbe {
    let shell = std::env::var("SHELL").unwrap_or_else(|_| "/bin/zsh".to_string());
    let script = format!("printf '{BEGIN}\\n%s\\n%s\\n{END}' \"${CLI_VAR}\" \"${ALIAS_VAR}\"");
    let child = tokio::process::Command::new(shell)
        .args(["-l", "-i", "-c", &script])
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .kill_on_drop(true)
        .output();
    let Ok(Ok(output)) = tokio::time::timeout(SHELL_TIMEOUT, child).await else {
        return ShellProbe::Failed;
    };
    let text = String::from_utf8_lossy(&output.stdout);
    if text.contains(BEGIN) && text.contains(END) {
        ShellProbe::Answered(parse_shell_output(&text))
    } else {
        ShellProbe::Failed
    }
}

#[cfg(not(unix))]
async fn from_login_shell() -> ShellProbe {
    ShellProbe::Answered(None)
}

enum FileRead {
    Token(String),
    Absent,
    /// There, but it could not be read just now.
    Unreadable,
}

#[derive(Default)]
struct State {
    /// The login shell's answer, once it gave one.
    shell: Option<Option<String>>,
    shell_failed: Option<Instant>,
    /// The token Connect saved in this run.
    saved: Option<String>,
    current: Option<(String, TokenSource)>,
}

/// What saving a token did.
pub(crate) struct Saved {
    pub path: PathBuf,
    /// Where another token sits that wins again after a restart.
    pub shadowed_by: Option<TokenSource>,
}

type EnvLookup = Box<dyn Fn(&str) -> Option<String> + Send + Sync>;
type ShellLookup = Box<dyn Fn() -> ShellFuture + Send + Sync>;

/// The token and where it comes from. One lock over lookup and save, so a slow
/// lookup can never overwrite a token saved meanwhile, and concurrent callers
/// start one shell between them.
pub(crate) struct TokenStore {
    env: EnvLookup,
    file: Option<(PathBuf, bool)>,
    shell: ShellLookup,
    state: Mutex<State>,
}

impl TokenStore {
    pub(crate) fn new(env: EnvLookup, file: Option<(PathBuf, bool)>, shell: ShellLookup) -> Self {
        Self { env, file, shell, state: Mutex::default() }
    }

    fn env_token(&self) -> Option<String> {
        pick_token((self.env)(CLI_VAR).as_deref(), (self.env)(ALIAS_VAR).as_deref())
    }

    async fn read_file(&self) -> FileRead {
        let Some((path, managed)) = &self.file else {
            return FileRead::Absent;
        };
        match tokio::fs::read_to_string(path).await {
            Ok(text) => {
                if *managed {
                    tighten(path);
                }
                clean_token(&text).map_or(FileRead::Absent, FileRead::Token)
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => FileRead::Absent,
            Err(_) => FileRead::Unreadable,
        }
    }

    async fn shell_token(&self, state: &mut State) -> Option<String> {
        let may_ask = state.shell_failed.is_none_or(|at| at.elapsed() >= SHELL_RETRY);
        if state.shell.is_none() && may_ask {
            match (self.shell)().await {
                ShellProbe::Answered(token) => state.shell = Some(token),
                ShellProbe::Failed => state.shell_failed = Some(Instant::now()),
            }
        }
        state.shell.clone().flatten()
    }

    async fn resolve(&self, state: &mut State) -> Option<(String, TokenSource)> {
        let file = self.read_file().await;
        if let Some(saved) = state.saved.clone() {
            match &file {
                FileRead::Token(token) if *token == saved => return Some((saved, TokenSource::File)),
                FileRead::Unreadable => return Some((saved, TokenSource::File)),
                _ => state.saved = None,
            }
        }
        if let Some(token) = self.env_token() {
            return Some((token, TokenSource::Env));
        }
        match file {
            FileRead::Token(token) => return Some((token, TokenSource::File)),
            FileRead::Unreadable => {
                if let Some(current @ (_, TokenSource::File)) = &state.current {
                    return Some(current.clone());
                }
            }
            FileRead::Absent => {}
        }
        self.shell_token(state).await.map(|t| (t, TokenSource::LoginShell))
    }

    pub(crate) async fn token(&self) -> Option<String> {
        let mut state = self.state.lock().await;
        let found = self.resolve(&mut state).await;
        if found != state.current {
            match &found {
                Some((_, source)) => tracing::info!(?source, "using long-lived Claude Code OAuth token"),
                None => tracing::debug!("no long-lived Claude Code OAuth token; claude uses its own login"),
            }
            state.current.clone_from(&found);
        }
        found.map(|(token, _)| token)
    }

    pub(crate) async fn save(&self, raw: &str) -> std::io::Result<Saved> {
        let token = clean_token(raw).ok_or_else(|| {
            std::io::Error::new(std::io::ErrorKind::InvalidInput, "invalid Claude OAuth token")
        })?;
        let (path, _) = self.file.clone().ok_or_else(|| {
            std::io::Error::new(std::io::ErrorKind::NotFound, "could not resolve mahcode config dir")
        })?;
        let mut state = self.state.lock().await;
        write_private(&path, &format!("{token}\n"))?;
        state.saved = Some(token.clone());
        state.current = Some((token.clone(), TokenSource::File));
        let shadowed_by = match self.env_token() {
            Some(other) => (other != token).then_some(TokenSource::Env),
            None => self
                .shell_token(&mut state)
                .await
                .filter(|other| *other != token)
                .map(|_| TokenSource::LoginShell),
        };
        Ok(Saved { path, shadowed_by })
    }
}

/// Removes group and other access from a token file made before mahcode set it.
fn tighten(path: &Path) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if let Ok(meta) = std::fs::metadata(path)
            && meta.permissions().mode() & 0o077 != 0
            && let Err(error) = std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))
        {
            tracing::warn!(%error, "could not restrict the Claude token file");
        }
    }
    #[cfg(not(unix))]
    let _ = path;
}

/// Replaces `path` atomically with a file only its owner can read (on Unix from
/// the moment it exists). A symlinked file is replaced where it points.
fn write_private(path: &Path, contents: &str) -> std::io::Result<()> {
    use std::io::Write;
    let target = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let parent = target.parent().ok_or_else(|| std::io::Error::other("token file has no folder"))?;
    let mut dirs = std::fs::DirBuilder::new();
    dirs.recursive(true);
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut dirs, 0o700);
    dirs.create(parent)?;
    let temp = parent.join(format!(".claude-oauth-token.{}.tmp", uuid::Uuid::new_v4().simple()));
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let written = options.open(&temp).and_then(|mut file| {
        file.write_all(contents.as_bytes())?;
        file.sync_all()?;
        drop(file);
        std::fs::rename(&temp, &target)
    });
    if written.is_err() {
        let _ = std::fs::remove_file(&temp);
    }
    written
}

static STORE: LazyLock<TokenStore> = LazyLock::new(|| {
    TokenStore::new(
        Box::new(|key| std::env::var(key).ok()),
        token_file(),
        Box::new(|| Box::pin(from_login_shell())),
    )
});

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

pub(crate) fn strip_ansi(input: &str) -> String {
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

/// Saves a long-lived Claude Code OAuth token to the secrets file; running
/// sessions pick it up without a restart.
pub(crate) async fn save_long_lived_token(raw: &str) -> std::io::Result<Saved> {
    let saved = STORE.save(raw).await?;
    tracing::info!(path = %saved.path.display(), "saved long-lived Claude Code OAuth token");
    Ok(saved)
}

/// The long-lived token. Cheap to call: the env and the file are read, the
/// login shell is not started again.
pub async fn oauth_token() -> Option<String> {
    STORE.token().await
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
