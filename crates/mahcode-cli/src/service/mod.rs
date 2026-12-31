//! Run the mahcode daemon as an OS background service.
//!
//! - macOS: a user LaunchAgent (`~/Library/LaunchAgents/dev.mahcode.daemon.plist`)
//!   driven through the modern `launchctl bootstrap/bootout/kickstart/print` API.
//! - Linux: a systemd user unit (`~/.config/systemd/user/mahcode.service`).
//!
//! All external commands go through the [`Runner`] trait so the managers can
//! be unit-tested without touching `launchctl` / `systemctl`.

pub mod bundle;
pub mod cmd;
pub mod env_file;
pub mod launchd;
pub mod sync;
pub mod systemd;

use std::path::{Component, Path, PathBuf};

use crate::error::CliError;
use mahcode_core::release::InstallKind;

/// Output of one external command.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CmdOutput {
    pub code: i32,
    pub stdout: String,
    pub stderr: String,
}

impl CmdOutput {
    pub fn ok(&self) -> bool {
        self.code == 0
    }
}

/// Executes external programs (abstracted for tests).
pub trait Runner: Send + Sync {
    fn run(&self, program: &str, args: &[&str]) -> std::io::Result<CmdOutput>;
}

/// [`Runner`] backed by [`std::process::Command`].
pub struct SystemRunner;

impl Runner for SystemRunner {
    fn run(&self, program: &str, args: &[&str]) -> std::io::Result<CmdOutput> {
        let output = std::process::Command::new(program)
            .args(args)
            .stdin(std::process::Stdio::null())
            .output()?;
        Ok(CmdOutput {
            code: output.status.code().unwrap_or(-1),
            stdout: String::from_utf8_lossy(&output.stdout).into_owned(),
            stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
        })
    }
}

/// Run a command and fail with a descriptive error on non-zero exit.
pub(crate) fn run_checked(
    runner: &dyn Runner,
    program: &str,
    args: &[&str],
) -> Result<CmdOutput, CliError> {
    let out = runner
        .run(program, args)
        .map_err(|e| CliError::Daemon(format!("failed to run `{program}`: {e}")))?;
    if out.ok() {
        Ok(out)
    } else {
        Err(CliError::Daemon(format!(
            "`{program} {}` failed (exit {}): {}",
            args.join(" "),
            out.code,
            out.stderr.trim()
        )))
    }
}

/// Coarse service state.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ServiceState {
    NotInstalled,
    Stopped,
    Running,
}

/// Service state plus manager-specific details.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServiceStatus {
    pub state: ServiceState,
    pub pid: Option<u32>,
    /// Extra detail (raw manager state, last exit code, …).
    pub detail: Option<String>,
}

impl ServiceStatus {
    pub fn new(state: ServiceState) -> Self {
        Self {
            state,
            pid: None,
            detail: None,
        }
    }
}

/// Filesystem locations used by the service layer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServicePaths {
    pub home: PathBuf,
    /// `~/.config/mahcode/daemon.env`.
    pub env_file: PathBuf,
    /// `~/Library/LaunchAgents/dev.mahcode.daemon.plist`.
    pub plist: PathBuf,
    /// `~/.config/systemd/user/mahcode.service`.
    pub unit: PathBuf,
    /// macOS: `~/Library/Application Support/mahcode/mahcode Agent.app`.
    pub agent_bundle: PathBuf,
}

impl ServicePaths {
    pub fn new(home: &Path) -> Self {
        Self {
            home: home.to_path_buf(),
            env_file: home.join(".config/mahcode/daemon.env"),
            plist: home
                .join("Library/LaunchAgents")
                .join(format!("{}.plist", launchd::LABEL)),
            unit: home.join(".config/systemd/user").join(systemd::UNIT),
            agent_bundle: home
                .join("Library/Application Support/mahcode")
                .join(format!("{}.app", bundle::AGENT_NAME)),
        }
    }

    /// Paths for the current user (`$HOME`, falling back to `%USERPROFILE%`).
    pub fn current() -> Result<Self, CliError> {
        let home = mahcode_core::platform::home_dir()
            .ok_or_else(|| CliError::Daemon("HOME is not set".to_string()))?;
        Ok(Self::new(&home))
    }

    /// Daemon data dir: `MAHCODE_DATA_DIR` from the service env, else `~/.local/share/mahcode`.
    pub fn data_dir(&self, env: &[(String, String)]) -> PathBuf {
        env_file::get(env, "MAHCODE_DATA_DIR")
            .map(PathBuf::from)
            .unwrap_or_else(|| self.home.join(".local/share/mahcode"))
    }

    /// Existing `AppIcon.icns` files the agent bundle can reuse (Mac app installs, build output).
    pub fn icon_candidates(&self, cwd: Option<&Path>) -> Vec<PathBuf> {
        let icon = "Contents/Resources/AppIcon.icns";
        let mut out = vec![
            PathBuf::from("/Applications/mahcode.app").join(icon),
            self.home.join("Applications/mahcode.app").join(icon),
        ];
        if let Some(cwd) = cwd {
            out.push(cwd.join("rune-app/target/rune-app/macos/mahcode.app").join(icon));
        }
        out
    }

    /// Service log file (launchd stdout/stderr target).
    pub fn log_file(&self, env: &[(String, String)]) -> PathBuf {
        self.data_dir(env).join("logs/daemon.log")
    }
}

/// Everything needed to render a service definition.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServiceSpec {
    pub binary: PathBuf,
    pub host: String,
    pub port: u16,
    pub home: PathBuf,
    /// Extra environment (daemon.env contents).
    pub env: Vec<(String, String)>,
    pub log_file: PathBuf,
    /// Bundle identifier when `binary` runs inside an app bundle (macOS).
    pub bundle_id: Option<String>,
}

impl ServiceSpec {
    /// `PATH` for the service: daemon.env's `PATH` if set, else a sensible
    /// default covering Homebrew, cargo and system tool locations.
    pub fn path_var(&self) -> String {
        if let Some(path) = env_file::get(&self.env, "PATH") {
            return path.to_string();
        }
        let home = self.home.display().to_string();
        let home = home.trim_end_matches('/');
        [
            "/opt/homebrew/bin".to_string(),
            "/opt/homebrew/sbin".to_string(),
            format!("{home}/.cargo/bin"),
            format!("{home}/.local/bin"),
            format!("{home}/.bin"),
            "/usr/local/bin".to_string(),
            "/usr/bin".to_string(),
            "/bin".to_string(),
            "/usr/sbin".to_string(),
            "/sbin".to_string(),
        ]
        .join(":")
    }
}

/// True when `path` looks like a cargo build output (`…/target/{debug,release}/…`).
pub fn is_build_dir_binary(path: &Path) -> bool {
    let parts: Vec<_> = path.components().collect();
    parts.windows(2).any(|w| {
        matches!(w[0], Component::Normal(t) if t == "target")
            && matches!(w[1], Component::Normal(p) if p == "debug" || p == "release")
    })
}

/// Pick the binary the service runs: an explicit `--binary`, else the stable
/// installed `~/.cargo/bin/mahcode`, else the current executable unless it
/// lives in a cargo `target/` build directory.
pub fn resolve_binary(
    explicit: Option<&Path>,
    home: &Path,
    current_exe: Option<PathBuf>,
) -> Result<PathBuf, CliError> {
    if let Some(path) = explicit {
        let abs = std::fs::canonicalize(path)
            .map_err(|e| CliError::Daemon(format!("--binary {}: {e}", path.display())))?;
        return Ok(abs);
    }
    let installed = home.join(".cargo/bin/mahcode");
    if installed.is_file() {
        return Ok(installed);
    }
    match current_exe {
        Some(exe) if !is_build_dir_binary(&exe) => Ok(exe),
        _ => Err(CliError::Daemon(format!(
            "no installed binary at {}; run `./scripts/daemon.sh build` (or pass --binary <path>)",
            installed.display()
        ))),
    }
}

/// Value following exact `flag` in a rendered definition (plist or systemd unit).
pub fn definition_arg(text: &str, flag: &str) -> Option<String> {
    if text.contains("<string>") {
        let needle = format!("<string>{flag}</string>");
        let mut rest = text;
        while let Some(idx) = rest.find(&needle) {
            let after = &rest[idx + needle.len()..];
            let trimmed = after.trim_start();
            if let Some(value_start) = trimmed.strip_prefix("<string>")
                && let Some(end) = value_start.find("</string>")
            {
                let value = &value_start[..end];
                if !value.is_empty() {
                    return Some(value.to_string());
                }
            }
            rest = after;
        }
        return None;
    }

    for line in text.lines() {
        let trimmed = line.trim_start();
        if let Some(exec) = trimmed.strip_prefix("ExecStart=") {
            let tokens = systemd::split_exec_start(exec.trim());
            let mut iter = tokens.into_iter();
            while let Some(tok) = iter.next() {
                if tok == flag {
                    return iter.next().filter(|v| !v.is_empty());
                }
            }
        }
    }
    None
}

/// Port the installed service definition serves on, if any.
pub fn definition_port(text: &str) -> Option<u16> {
    definition_arg(text, "--port")?.parse().ok()
}

/// A platform service manager (launchd or systemd).
pub trait ServiceManager: Send + Sync {
    /// Human label, e.g. `launchd: dev.mahcode.daemon`.
    fn label(&self) -> String;
    fn definition_path(&self) -> &Path;
    /// The definition belongs to a Linux package: use it, never rewrite it.
    fn is_packaged(&self) -> bool {
        false
    }
    fn render(&self, spec: &ServiceSpec) -> String;
    /// Binary path recorded in a rendered definition.
    fn parse_binary(&self, definition: &str) -> Option<PathBuf>;
    fn status(&self) -> Result<ServiceStatus, CliError>;
    /// After `install` rewrote the definition: reload it if already loaded.
    fn reload(&self, changed: bool) -> Result<(), CliError>;
    fn start(&self, changed: bool) -> Result<(), CliError>;
    fn restart(&self, changed: bool) -> Result<(), CliError>;
    fn stop(&self) -> Result<(), CliError>;
    /// Stop, unregister and delete the definition.
    fn remove(&self) -> Result<(), CliError>;
    /// Program + args that show logs.
    fn log_command(&self, log_file: &Path, lines: usize, follow: bool) -> (String, Vec<String>);
}

/// The service manager for this platform.
pub fn platform_manager<'a>(
    paths: &ServicePaths,
    runner: &'a dyn Runner,
) -> Result<Box<dyn ServiceManager + 'a>, CliError> {
    if cfg!(target_os = "macos") {
        Ok(Box::new(launchd::Launchd::new(
            runner,
            current_uid(),
            paths.plist.clone(),
        )))
    } else if cfg!(target_os = "linux") {
        Ok(Box::new(
            systemd::Systemd::new(runner, paths.unit.clone(), paths.env_file.clone())
                .with_packaged(packaged_unit()),
        ))
    } else {
        Err(CliError::Daemon(
            "`mahcode server` supports macOS (launchd) and Linux (systemd --user) only".to_string(),
        ))
    }
}

/// The unit to fall back to when this binary came from a Linux package.
fn packaged_unit() -> Option<PathBuf> {
    matches!(InstallKind::current(), InstallKind::Package(_))
        .then(|| PathBuf::from(systemd::PACKAGED_UNIT))
}

/// Address the packaged unit serves on: it has no arguments of its own, only
/// what daemon.env sets.
pub fn env_address(paths: &ServicePaths) -> (String, u16) {
    let env = std::fs::read_to_string(&paths.env_file)
        .map(|t| env_file::parse(&t))
        .unwrap_or_default();
    let host = env_file::get(&env, "HOST").unwrap_or("127.0.0.1").to_string();
    let port = env_file::get(&env, "PORT")
        .and_then(|p| p.parse().ok())
        .unwrap_or(4040);
    (host, port)
}

/// Port of the installed service for this user, when a definition exists.
pub fn installed_service_port() -> Option<u16> {
    let paths = ServicePaths::current().ok()?;
    let def = if cfg!(target_os = "macos") {
        &paths.plist
    } else {
        &paths.unit
    };
    if cfg!(target_os = "linux") && !def.is_file() && packaged_unit().is_some_and(|u| u.is_file()) {
        return Some(env_address(&paths).1);
    }
    definition_port(&std::fs::read_to_string(def).ok()?)
}

#[cfg(unix)]
pub(crate) fn current_uid() -> u32 {
    // SAFETY: getuid has no preconditions and cannot fail.
    unsafe { libc::getuid() }
}

#[cfg(not(unix))]
pub(crate) fn current_uid() -> u32 {
    0
}

#[cfg(test)]
#[path = "mod_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "packaged_tests.rs"]
mod packaged_tests;
