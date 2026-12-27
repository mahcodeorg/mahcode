//! The steps of one connect job: install if missing, sign in, confirm.

use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::time::Duration;

use tokio::sync::mpsc;

use super::{ConnectPhase, SignIn, Ticket, install, link, pty::PtySession};
use crate::dispatch_external::ExternalEngineKind;
use crate::onboarding::EngineStatus;

#[derive(Debug, Clone, Copy)]
pub(crate) struct Timeouts {
    pub install: Duration,
    /// Waiting for the person to finish signing in.
    pub auth: Duration,
    /// Without a browser: how long the CLI may take to print its link.
    pub link: Duration,
    /// Periodic auth-status check while a login PTY is open.
    pub poll: Duration,
    pub overall: Duration,
}

impl Default for Timeouts {
    fn default() -> Self {
        Self {
            install: Duration::from_secs(300),
            auth: Duration::from_secs(300),
            link: Duration::from_secs(30),
            poll: Duration::from_secs(2),
            overall: Duration::from_secs(1000),
        }
    }
}

type Boxed<T> = Pin<Box<dyn Future<Output = T> + Send>>;
/// `Ok` carries something the person should know.
type SaveToken = dyn Fn(String) -> Boxed<Result<Option<String>, String>> + Send + Sync;

/// What the job asks of the computer. Tests put fake CLIs behind it.
pub(crate) struct Host {
    pub engine: ExternalEngineKind,
    pub find_binary: Box<dyn Fn() -> Option<PathBuf> + Send + Sync>,
    pub install: Box<dyn Fn(Duration) -> Boxed<Result<(), String>> + Send + Sync>,
    pub status: Box<dyn Fn() -> Boxed<EngineStatus> + Send + Sync>,
    /// Saves Claude's token.
    pub save_token: Box<SaveToken>,
    /// No browser can open on this computer.
    pub headless: bool,
    pub timeouts: Timeouts,
}

/// A daemon run by systemd, or on a machine without a desktop, has neither.
fn no_display(x11: Option<&str>, wayland: Option<&str>) -> bool {
    [x11, wayland].iter().all(|v| v.is_none_or(str::is_empty))
}

impl Host {
    pub(crate) fn system(engine: ExternalEngineKind) -> Self {
        let var = |name| std::env::var(name).ok();
        let headless = cfg!(target_os = "linux")
            && no_display(var("DISPLAY").as_deref(), var("WAYLAND_DISPLAY").as_deref());
        Self {
            engine,
            find_binary: Box::new(move || engine.find_binary()),
            install: Box::new(move |limit| Box::pin(install::run(engine, limit))),
            status: Box::new(move || Box::pin(crate::onboarding::engine_status_for(engine))),
            save_token: Box::new(|token| Box::pin(save_token(token))),
            headless,
            timeouts: Timeouts::default(),
        }
    }
}

async fn save_token(token: String) -> Result<Option<String>, String> {
    use crate::claude_auth::TokenSource;
    let saved = crate::claude_auth::save_long_lived_token(&token)
        .await
        .map_err(|error| format!("Signed in, but could not save the token: {error}"))?;
    let place = match saved.shadowed_by {
        Some(TokenSource::Env) => "mahcode's environment",
        Some(TokenSource::LoginShell) => "your shell profile",
        _ => return Ok(None),
    };
    Ok(Some(format!(
        "Connected. An older CLAUDE_CODE_OAUTH_TOKEN (or CLAUDE_OAUTH_TOKEN) in {place} takes \
         over again after mahcode restarts; remove it there."
    )))
}

/// Returns the ordered auth command attempts for `engine`.
///
/// Claude Code tries `setup-token` first (1-year OAuth token) and falls back to
/// `auth login` if that gives none (e.g. Console users). Without a browser,
/// Codex's usual link cannot work (it returns to `localhost`), so it signs in
/// with a device code.
pub(crate) fn auth_attempts(
    engine: ExternalEngineKind,
    headless: bool,
) -> &'static [&'static [&'static str]] {
    match engine {
        ExternalEngineKind::ClaudeCode => &[&["setup-token"], &["auth", "login"]],
        ExternalEngineKind::Antigravity => &[&["login"]],
        ExternalEngineKind::Codex if headless => &[&["login", "--device-auth"]],
        ExternalEngineKind::Codex => &[&["login"]],
    }
}

/// The command a person can run themselves to sign in.
fn manual_command(host: &Host, bin: &Path) -> String {
    let command = crate::dispatch_external::engine_login_command(host.engine, bin);
    match host.engine {
        ExternalEngineKind::Codex if host.headless => format!("{command} --device-auth"),
        _ => command,
    }
}

/// `Ok` is a note to show with "connected"; `Err` says why it failed.
pub(crate) async fn run(host: &Host, ticket: &Ticket) -> Result<Option<String>, String> {
    let name = host.engine.display_name();
    let bin = match (host.find_binary)() {
        Some(path) => path,
        None => {
            ticket.progress(ConnectPhase::Installing, format!("Installing {name} CLI…"));
            (host.install)(host.timeouts.install).await?;
            (host.find_binary)().ok_or_else(|| {
                format!("{name} CLI finished installing, but its binary was not found on PATH.")
            })?
        }
    };

    // Some CLIs (e.g. Antigravity) may already be signed in immediately after install.
    if (host.status)().await == EngineStatus::Ready {
        return Ok(None);
    }

    let message = if host.headless {
        "This computer can't open a browser. Use the sign-in link on any device.".to_string()
    } else if host.engine == ExternalEngineKind::ClaudeCode {
        "Complete Claude Code sign-in in your browser (sets up a 1-year token).".to_string()
    } else {
        format!("Complete {name} sign-in in your browser.")
    };

    let manual = manual_command(host, &bin);
    let failed = format!(
        "{name} sign-in did not complete. Try Connect again, or run `{manual}` on the computer \
         running mahcode."
    );
    for args in auth_attempts(host.engine, host.headless) {
        ticket.progress(ConnectPhase::SigningIn, message.clone());
        let capture = host.engine == ExternalEngineKind::ClaudeCode && *args == ["setup-token"];
        match attempt(host, ticket, &bin, args, capture, &manual).await? {
            Attempt::Connected(note) => return Ok(note),
            Attempt::NotReady { code_sent: true } => return Err(failed),
            Attempt::NotReady { code_sent: false } => {}
        }
    }
    if (host.status)().await == EngineStatus::Ready {
        return Ok(None);
    }
    Err(failed)
}

/// A full-screen prompt repaints for minutes and the output is scanned anew
/// with each piece, so only its recent part is kept.
fn forget_old(output: &mut String, code_sent_at: &mut Option<usize>) {
    const KEEP: usize = 64 * 1024;
    if output.len() <= 2 * KEEP {
        return;
    }
    let boundary = |text: &str, from| (from..).find(|at| text.is_char_boundary(*at)).unwrap_or(text.len());
    let cut = boundary(output, output.len() - KEEP);
    output.drain(..cut);
    if let Some(at) = code_sent_at {
        *at = boundary(output, at.saturating_sub(cut));
    }
}

enum Attempt {
    Connected(Option<String>),
    /// The command ended without signing in.
    NotReady { code_sent: bool },
}

/// Runs one sign-in command to its end. Leaving drops the terminal, which ends
/// every process the command started.
async fn attempt(
    host: &Host,
    ticket: &Ticket,
    bin: &Path,
    args: &[&str],
    capture_token: bool,
    manual: &str,
) -> Result<Attempt, String> {
    let name = host.engine.display_name();
    let mut session = PtySession::spawn(bin, args)
        .map_err(|error| format!("Could not start {name} sign-in: {error}"))?;

    let now = tokio::time::Instant::now();
    let deadline = tokio::time::sleep_until(now + host.timeouts.auth);
    let link_deadline = tokio::time::sleep_until(now + host.timeouts.link);
    tokio::pin!(deadline, link_deadline);
    let mut poll = tokio::time::interval(host.timeouts.poll);
    poll.tick().await;

    let (code_tx, mut code_rx) = mpsc::channel::<String>(1);
    let mut output = String::new();
    let mut shown: Option<SignIn> = None;
    // Where the output stood when a code was sent.
    let mut code_sent_at: Option<usize> = None;
    let mut stream_closed = false;

    loop {
        tokio::select! {
            chunk = session.output.recv(), if !stream_closed => {
                let Some(text) = chunk else {
                    stream_closed = true;
                    continue;
                };
                output.push_str(&text);
                forget_old(&mut output, &mut code_sent_at);
                if capture_token
                    && let Some(token) = crate::claude_auth::extract_setup_token_streaming(&output, false)
                {
                    return (host.save_token)(token).await.map(Attempt::Connected);
                }
                if let Some(sent_at) = code_sent_at {
                    if link::code_rejected(&output[sent_at..]) {
                        return Err("That code wasn't accepted. Click Connect for a new link.".to_string());
                    }
                } else if let Some(found) = link::sign_in(host.engine, args, &output)
                    && shown.as_ref() != Some(&found)
                {
                    let sender = found.accepts_code.then(|| code_tx.clone());
                    ticket.sign_in(Some(found.clone()), sender);
                    shown = Some(found);
                }
            }
            Some(code) = code_rx.recv() => {
                code_sent_at = Some(output.len());
                session
                    .type_line(&code)
                    .await
                    .map_err(|error| format!("Could not pass the code to {name}: {error}"))?;
            }
            _ = &mut session.exit => break,
            _ = poll.tick() => {
                if !capture_token && (host.status)().await == EngineStatus::Ready {
                    return Ok(Attempt::Connected(None));
                }
            }
            () = &mut link_deadline, if host.headless && shown.is_none() => {
                return Err(format!(
                    "Couldn't get a sign-in link from {name}, and this computer can't open a \
                     browser. Run `{manual}` in a terminal on it, then check again."
                ));
            }
            () = &mut deadline => {
                return Err(format!(
                    "Timed out waiting for {name} sign-in. Try Connect again, or run `{manual}` \
                     on the computer running mahcode."
                ));
            }
        }
    }

    // Drain what is left before judging the outcome.
    tokio::time::sleep(Duration::from_millis(250)).await;
    while let Ok(text) = session.output.try_recv() {
        output.push_str(&text);
    }
    if capture_token && let Some(token) = crate::claude_auth::extract_setup_token_streaming(&output, true) {
        return (host.save_token)(token).await.map(Attempt::Connected);
    }
    if (host.status)().await == EngineStatus::Ready {
        return Ok(Attempt::Connected(None));
    }
    if let Some(sent_at) = code_sent_at
        && link::code_rejected(&output[sent_at..])
    {
        return Err("That code wasn't accepted. Click Connect for a new link.".to_string());
    }
    Ok(Attempt::NotReady { code_sent: code_sent_at.is_some() })
}

#[cfg(all(test, unix))]
#[path = "flow_tests.rs"]
mod tests;
