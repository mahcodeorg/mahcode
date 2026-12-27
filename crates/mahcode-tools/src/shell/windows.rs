//! The `shell` tool on Windows, which has no `sh`: Git Bash when Git for
//! Windows is installed, otherwise PowerShell (`pwsh`, then `powershell.exe`).
//! `bash` is never taken from `PATH`: `System32\bash.exe` starts WSL.
//!
//! The command text is handed over in an environment variable and evaluated by
//! a fixed script, so it is never quoted onto a command line and never passes
//! through `cmd.exe`. Both shells are told to write UTF-8.

use std::ffi::OsString;
use std::fs::{File, OpenOptions};
use std::io::{Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use tokio::process::{Child, Command};

use mahcode_core::platform::{find_executable_in_path, strip_verbatim_prefix};
use mahcode_core::{ScrubSensitiveEnv, ToolContext, ToolError};

use crate::process_tree;

/// The job object, not `kill_on_drop`, ends what a dropped call leaves.
pub(super) const KILL_ON_DROP: bool = true;

const COMMAND_VAR: &str = "MAHCODE_SHELL_COMMAND";

/// Reads the command, hides the variable from it and runs it.
const BASH_SCRIPT: &str =
    "__mahcode=$MAHCODE_SHELL_COMMAND; unset MAHCODE_SHELL_COMMAND; eval \"$__mahcode\"";

/// The same for PowerShell. No double quotes, so the command line is plain.
const POWERSHELL_SCRIPT: &str = "try { [Console]::OutputEncoding = New-Object System.Text.UTF8Encoding $false; $OutputEncoding = [Console]::OutputEncoding } catch {}; $ProgressPreference = 'SilentlyContinue'; $__mahcode = $env:MAHCODE_SHELL_COMMAND; Remove-Item Env:MAHCODE_SHELL_COMMAND; & ([ScriptBlock]::Create($__mahcode))";

/// Appended to a PowerShell command so it exits like `sh -c` does: with the
/// status of its last command.
const POWERSHELL_EXIT: &str =
    "\nif ($?) { exit 0 }; if ($LASTEXITCODE) { exit $LASTEXITCODE }; exit 1";

#[derive(Debug, Clone, PartialEq, Eq)]
enum Shell {
    GitBash(PathBuf),
    /// PowerShell 7 or later.
    Pwsh(PathBuf),
    /// The Windows PowerShell 5.1 that ships with the system.
    PowerShell5(PathBuf),
}

/// Where to look; filled from the environment, or by tests.
#[derive(Debug, Default)]
struct Search {
    /// `git.exe` found on `PATH`.
    git: Option<PathBuf>,
    /// Folders Git for Windows is commonly installed in.
    git_roots: Vec<PathBuf>,
    pwsh: Vec<PathBuf>,
    powershell: Vec<PathBuf>,
}

impl Search {
    fn from_environment() -> Self {
        let dir = |name: &str| {
            std::env::var_os(name)
                .filter(|v| !v.is_empty())
                .map(PathBuf::from)
        };
        let mut git_roots: Vec<PathBuf> = ["ProgramFiles", "ProgramW6432", "ProgramFiles(x86)"]
            .into_iter()
            .filter_map(|name| dir(name).map(|d| d.join("Git")))
            .collect();
        git_roots.extend(dir("LOCALAPPDATA").map(|d| d.join("Programs").join("Git")));
        let mut pwsh: Vec<PathBuf> = find_executable_in_path("pwsh.exe").into_iter().collect();
        pwsh.extend(dir("ProgramFiles").map(|d| d.join("PowerShell").join("7").join("pwsh.exe")));
        let mut powershell: Vec<PathBuf> = find_executable_in_path("powershell.exe")
            .into_iter()
            .collect();
        powershell.extend(
            dir("SystemRoot").map(|d| d.join(r"System32\WindowsPowerShell\v1.0\powershell.exe")),
        );
        Self {
            git: find_executable_in_path("git.exe"),
            git_roots,
            pwsh,
            powershell,
        }
    }

    fn git_bash(&self) -> Option<PathBuf> {
        // `git.exe` sits in `<root>\cmd`, `<root>\bin` or `<root>\mingw64\bin`.
        let from_git = self
            .git
            .iter()
            .flat_map(|git| git.ancestors().skip(2).take(2));
        from_git
            .chain(self.git_roots.iter().map(PathBuf::as_path))
            .map(|root| root.join("bin").join("bash.exe"))
            .find(|bash| bash.is_file())
    }

    fn shell(&self) -> Option<Shell> {
        let first = |paths: &[PathBuf]| paths.iter().find(|p| p.is_file()).cloned();
        self.git_bash()
            .map(Shell::GitBash)
            .or_else(|| first(&self.pwsh).map(Shell::Pwsh))
            .or_else(|| first(&self.powershell).map(Shell::PowerShell5))
    }
}

/// Found once per process, so the description matches what really runs.
fn shell() -> Option<&'static Shell> {
    static SHELL: OnceLock<Option<Shell>> = OnceLock::new();
    SHELL
        .get_or_init(|| Search::from_environment().shell())
        .as_ref()
}

/// The installed PowerShell, `pwsh` first. Used for web terminals.
pub fn powershell() -> Option<PathBuf> {
    let search = Search::from_environment();
    search
        .pwsh
        .iter()
        .chain(&search.powershell)
        .find(|path| path.is_file())
        .cloned()
}

pub(super) fn description() -> &'static str {
    static TEXT: OnceLock<String> = OnceLock::new();
    TEXT.get_or_init(|| describe(shell(), super::DESCRIPTION))
}

/// `base` (the `sh` text) told for the shell that is really here.
fn describe(shell: Option<&Shell>, base: &str) -> String {
    let (name, advice) = match shell {
        Some(Shell::GitBash(_)) => (
            "Git Bash (`bash -c`)",
            "This computer runs Windows and commands run in Git Bash: use POSIX shell syntax and forward slashes; only the Unix tools shipped with Git for Windows are sure to exist.",
        ),
        Some(Shell::Pwsh(_)) => (
            "PowerShell 7 (`pwsh`)",
            "This computer runs Windows and commands run in PowerShell, not `sh`: use PowerShell syntax.",
        ),
        Some(Shell::PowerShell5(_)) => (
            "Windows PowerShell 5.1 (`powershell.exe`)",
            "This computer runs Windows and commands run in Windows PowerShell 5.1, not `sh`: use PowerShell syntax; `&&` and `||` are not available.",
        ),
        None => (
            "a shell",
            "This computer runs Windows and no shell was found: every command fails until Git for Windows or PowerShell is installed.",
        ),
    };
    let text = base.replacen("`sh -c`", name, 1).replacen(
        "processes left running in the command's process group (`cmd &`) are tracked",
        "processes a command leaves running are tracked",
        1,
    );
    format!("{text} {advice} Stopping a command ends its whole process tree at once.")
}

pub(super) fn command(ctx: &ToolContext, command_text: &str) -> Result<Command, ToolError> {
    // Only the Linux sandbox sets a prefix. Never run such a command without it.
    if ctx.command_prefix.is_some() {
        return Err(ToolError::ExecutionFailed(
            "commands cannot be sandboxed on Windows, so this command was not run".to_string(),
        ));
    }
    let shell = shell().ok_or_else(|| {
        ToolError::ExecutionFailed(
            "no shell found: install Git for Windows or PowerShell and restart mahcode".to_string(),
        )
    })?;
    let (program, args, text): (&Path, &[&str], OsString) = match shell {
        Shell::GitBash(bash) => (bash, &["-c", BASH_SCRIPT], command_text.into()),
        Shell::Pwsh(program) | Shell::PowerShell5(program) => (
            program,
            &[
                "-NoLogo",
                "-NoProfile",
                "-NonInteractive",
                "-Command",
                POWERSHELL_SCRIPT,
            ],
            format!("{command_text}{POWERSHELL_EXIT}").into(),
        ),
    };
    let mut command = Command::new(program);
    command
        .args(args)
        .scrub_sensitive_env()
        .env(mahcode_core::env_scrub::TOOL_PROCESS_ENV, "1")
        .env(COMMAND_VAR, text);
    if matches!(shell, Shell::GitBash(_)) && std::env::var_os("LANG").is_none() {
        command.env("LANG", "C.UTF-8");
    }
    process_tree::prepare(&mut command);
    Ok(command)
}

/// Canonicalizing adds `\\?\`, which shells do not accept as a working
/// directory.
pub(super) fn working_dir(path: &Path) -> PathBuf {
    strip_verbatim_prefix(path.to_path_buf())
}

/// Opened for plain writing: MSYS programs cannot write through the
/// append-only handle Rust makes, so Git Bash output would be lost. The child
/// is the only writer, and stdout and stderr share one file position.
pub(crate) fn open_log(path: &Path) -> std::io::Result<File> {
    let mut file = OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(false)
        .open(path)?;
    file.seek(SeekFrom::End(0))?;
    Ok(file)
}

/// The child was created suspended: put it in its job and let it run.
pub(super) fn started(mut child: Child) -> Result<Child, ToolError> {
    process_tree::adopt(&mut child).map_err(|error| {
        ToolError::ExecutionFailed(format!("failed to start shell command: {error}"))
    })?;
    Ok(child)
}

#[cfg(test)]
#[path = "windows_tests.rs"]
mod windows_tests;
