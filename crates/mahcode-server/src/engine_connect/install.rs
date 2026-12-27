//! Runs the official installer of a CLI engine.

use std::time::Duration;

use tokio::process::Command;

use crate::dispatch_external::ExternalEngineKind;

/// Ends a process group: hang up, then kill what ignored that.
#[cfg(unix)]
pub(crate) fn end_group(leader: u32) {
    let Ok(group) = libc::pid_t::try_from(leader) else { return };
    // SAFETY: `killpg` only signals; a group that is gone is an error we ignore.
    if group <= 1 || unsafe { libc::killpg(group, libc::SIGHUP) } != 0 {
        return;
    }
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(500));
        // SAFETY: as above.
        unsafe { libc::killpg(group, libc::SIGKILL) };
    });
}

/// Where the Linux and macOS installers are published.
#[cfg(not(windows))]
fn script_url(engine: ExternalEngineKind) -> Option<&'static str> {
    match engine {
        ExternalEngineKind::ClaudeCode => Some("https://claude.ai/install.sh"),
        ExternalEngineKind::Antigravity => Some("https://antigravity.google/cli/install.sh"),
        ExternalEngineKind::Codex => None,
    }
}

/// Downloads the whole script before running it, so a failed or empty download
/// is a failure (in `curl | sh` the shell exits 0 on empty input). `$0` is bash.
#[cfg(not(windows))]
const FETCH_AND_RUN: &str = r#"script=$(curl -fsSL -- "$1") || exit
[ -n "$script" ] || { echo "the installer download was empty" >&2; exit 1; }
printf '%s\n' "$script" | "$0""#;

/// The installers are bash scripts: under Debian's `sh` (dash) they fail.
#[cfg(not(windows))]
pub(crate) fn script_command(
    name: &str,
    url: &str,
    find: impl Fn(&str) -> Option<std::path::PathBuf>,
) -> Result<Command, String> {
    let manual = format!("`curl -fsSL {url} | bash`");
    let needs = |tool: &str| {
        format!(
            "Installing {name} needs {tool}, which was not found. Install {tool}, then click \
             Connect again (or run {manual} yourself)."
        )
    };
    let bash = find("bash").ok_or_else(|| needs("bash"))?;
    find("curl").ok_or_else(|| needs("curl"))?;
    let mut cmd = Command::new(&bash);
    cmd.args(["-c", FETCH_AND_RUN]).arg(&bash).arg(url);
    Ok(cmd)
}

fn npm_command() -> Result<Command, String> {
    let dirs = crate::cli_command::engine_search_dirs("npm");
    let names: &[&str] = if cfg!(windows) { &["npm.cmd", "npm"] } else { &["npm"] };
    let npm = names
        .iter()
        .find_map(|name| mahcode_core::platform::find_executable_in_dirs(name, dirs.clone()))
        .ok_or_else(|| {
            "Codex CLI needs Node.js (npm). Install Node.js first, then click Connect again."
                .to_string()
        })?;
    let mut cmd = Command::new(npm);
    cmd.args(["install", "-g", "@openai/codex"]);
    Ok(cmd)
}

#[cfg(windows)]
fn command(engine: ExternalEngineKind) -> Result<Command, String> {
    let script = match engine {
        ExternalEngineKind::ClaudeCode => "https://claude.ai/install.ps1",
        ExternalEngineKind::Antigravity => "https://antigravity.google/cli/install.ps1",
        ExternalEngineKind::Codex => return npm_command(),
    };
    let mut cmd = Command::new("powershell.exe");
    cmd.args([
        "-NoProfile",
        "-ExecutionPolicy",
        "Bypass",
        "-Command",
        &format!("[Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12; $ProgressPreference = 'SilentlyContinue'; irm {script} | iex"),
    ]);
    Ok(cmd)
}

#[cfg(not(windows))]
fn command(engine: ExternalEngineKind) -> Result<Command, String> {
    let Some(url) = script_url(engine) else {
        return npm_command();
    };
    let dirs = crate::cli_command::engine_search_dirs("bash");
    script_command(engine.display_name(), url, |tool| {
        mahcode_core::platform::find_executable_in_dirs(tool, dirs.clone())
    })
}

/// The line of a failed installer's output worth showing.
fn failure(name: &str, stdout: &[u8], stderr: &[u8]) -> String {
    let stderr = crate::claude_auth::strip_ansi(&String::from_utf8_lossy(stderr));
    let stdout = crate::claude_auth::strip_ansi(&String::from_utf8_lossy(stdout));
    if stderr.contains("EACCES") {
        return format!(
            "{name} install failed: npm may not write to its global folder. Run \
             `npm config set prefix ~/.local`, then click Connect again."
        );
    }
    let detail = stderr
        .lines()
        .rev()
        .chain(stdout.lines().rev())
        .find(|line| !line.trim().is_empty())
        .unwrap_or("installer exited with an error")
        .trim();
    format!("{name} install failed: {detail}")
}

/// Runs `cmd` within `limit`, then ends whatever it left running.
pub(crate) async fn run_command(name: &str, mut cmd: Command, limit: Duration) -> Result<(), String> {
    use std::process::Stdio;
    cmd.stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    let timed_out = || format!("Timed out installing {name} CLI.");
    #[cfg(windows)]
    let output = tokio::time::timeout(limit, crate::child_tree::output(&mut cmd))
        .await
        .map_err(|_| timed_out())?
        .map_err(|e| format!("Could not start {name} installer: {e}"))?;
    #[cfg(not(windows))]
    let output = {
        cmd.process_group(0);
        tokio::time::timeout(limit, group_output(&mut cmd))
            .await
            .map_err(|_| timed_out())?
            .map_err(|e| format!("Could not start {name} installer: {e}"))?
    };
    if output.status.success() {
        return Ok(());
    }
    Err(failure(name, &output.stdout, &output.stderr))
}

/// Like `Command::output`, but the group ends with the command (or with this
/// future), so nothing it started stays behind or keeps a pipe open.
#[cfg(not(windows))]
async fn group_output(cmd: &mut Command) -> std::io::Result<std::process::Output> {
    use tokio::io::{AsyncRead, AsyncReadExt};

    struct Group(Option<u32>);
    impl Drop for Group {
        fn drop(&mut self) {
            if let Some(leader) = self.0 {
                end_group(leader);
            }
        }
    }
    fn collect(pipe: Option<impl AsyncRead + Unpin + Send + 'static>) -> tokio::task::JoinHandle<Vec<u8>> {
        tokio::spawn(async move {
            let mut all = Vec::new();
            if let Some(mut pipe) = pipe {
                let _ = pipe.read_to_end(&mut all).await;
            }
            all
        })
    }

    let mut child = cmd.spawn()?;
    let group = Group(child.id());
    let stdout = collect(child.stdout.take());
    let stderr = collect(child.stderr.take());
    let status = child.wait().await?;
    drop(group);
    let drain = Duration::from_secs(2);
    let read = |task| async move {
        tokio::time::timeout(drain, task).await.ok().and_then(Result::ok).unwrap_or_default()
    };
    Ok(std::process::Output { status, stdout: read(stdout).await, stderr: read(stderr).await })
}

/// Runs the official installer for `engine`.
pub(crate) async fn run(engine: ExternalEngineKind, limit: Duration) -> Result<(), String> {
    run_command(engine.display_name(), command(engine)?, limit).await
}

#[cfg(all(test, unix))]
#[path = "install_tests.rs"]
pub(crate) mod tests;
