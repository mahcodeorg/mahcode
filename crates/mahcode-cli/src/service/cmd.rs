//! `mahcode server …` — install/start/stop/status of the daemon service.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use super::bundle::{AgentBundle, SigningConfig};
use super::env_file::{self, Source};
use super::sync::{LOG_ROTATE_BYTES, SyncInput, SyncMode, SyncOutcome, rotate_log, sync};
use super::{
    Runner, ServiceManager, ServicePaths, ServiceState, ServiceStatus, SystemRunner,
    definition_arg, definition_port, env_address, platform_manager,
};
use crate::cli::ServerAction;
use crate::config::MahcodeConfig;
use crate::daemon_mgr::check_daemon_health;
use crate::error::CliError;

/// How long `start`/`restart` wait for `/api/health`.
pub const HEALTH_WAIT: Duration = Duration::from_secs(15);

/// Host to probe for a bind address (`0.0.0.0`/`::` → loopback).
pub fn probe_host(host: &str) -> String {
    match host {
        "0.0.0.0" | "" => "127.0.0.1".to_string(),
        "::" => "[::1]".to_string(),
        h if h.contains(':') && !h.starts_with('[') => format!("[{h}]"),
        h => h.to_string(),
    }
}

/// Everything `status` prints.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StatusReport {
    pub label: String,
    pub status: ServiceStatus,
    pub uptime: Option<String>,
    pub binary: Option<PathBuf>,
    pub health_url: String,
    pub healthy: bool,
    pub definition: PathBuf,
    pub env_file: PathBuf,
    pub logs: String,
    /// macOS agent bundle and its `codesign` summary, when the service uses one.
    pub bundle: Option<(PathBuf, Option<String>)>,
}

/// Render a [`StatusReport`] for the terminal.
pub fn format_status(r: &StatusReport) -> String {
    let state = match r.status.state {
        ServiceState::NotInstalled => "not installed".to_string(),
        ServiceState::Stopped => "stopped".to_string(),
        ServiceState::Running => {
            let mut s = "running".to_string();
            match (r.status.pid, &r.uptime) {
                (Some(pid), Some(up)) => s.push_str(&format!(" (pid {pid}, up {up})")),
                (Some(pid), None) => s.push_str(&format!(" (pid {pid})")),
                _ => {}
            }
            s
        }
    };
    let health = if r.healthy { "healthy" } else { "unreachable" };
    let mut out = format!("mahcode daemon ({})\n", r.label);
    out.push_str(&format!("  state:      {state}\n"));
    if let Some(detail) = r
        .status
        .detail
        .as_ref()
        .filter(|_| r.status.state != ServiceState::Running)
    {
        out.push_str(&format!("  detail:     {detail}\n"));
    }
    out.push_str(&format!("  health:     {health} ({})\n", r.health_url));
    let binary = r
        .binary
        .as_ref()
        .map(|b| b.display().to_string())
        .unwrap_or_else(|| "-".into());
    out.push_str(&format!("  binary:     {binary}\n"));
    if let Some((path, signature)) = &r.bundle {
        out.push_str(&format!("  bundle:     {}\n", path.display()));
        let signature = signature.as_deref().unwrap_or("unsigned / unreadable");
        out.push_str(&format!("  signature:  {signature}\n"));
    }
    out.push_str(&format!("  definition: {}\n", r.definition.display()));
    out.push_str(&format!("  env file:   {}\n", r.env_file.display()));
    out.push_str(&format!("  logs:       {}\n", r.logs));
    if r.status.state == ServiceState::NotInstalled && r.healthy {
        out.push_str("  note:       a daemon not managed by the service answers on this port\n");
    }
    out
}

/// Entry point for `mahcode server <action>`.
pub async fn handle_server(action: ServerAction, config: &MahcodeConfig) -> Result<(), CliError> {
    let paths = ServicePaths::current()?;
    let runner = SystemRunner;
    let mgr = platform_manager(&paths, &runner)?;
    let process_env = |key: &str| std::env::var(key).ok().filter(|v| !v.is_empty());
    let local_env_path = std::env::var_os("MAHCODE_LOCAL_ENV")
        .map(PathBuf::from)
        .or_else(|| std::env::current_dir().ok().map(|d| d.join("local.env")));
    let cwd = std::env::current_dir().ok();
    let agent = cfg!(target_os = "macos").then(|| {
        AgentBundle::new(
            &runner,
            paths.agent_bundle.clone(),
            paths.icon_candidates(cwd.as_deref()),
        )
    });
    let local_env = local_env_path
        .and_then(|p| std::fs::read_to_string(p).ok())
        .map(|t| env_file::expand_entries(&env_file::parse(&t), &process_env))
        .unwrap_or_default();
    let input = SyncInput {
        paths: &paths,
        process_env: &process_env,
        local_env,
        current_exe: std::env::current_exe()
            .ok()
            .and_then(|p| std::fs::canonicalize(p).ok()),
        default_host: config.server_host(),
        default_port: config.server_port(),
        bundle: agent.as_ref(),
    };
    let mgr = mgr.as_ref();
    match action {
        ServerAction::Install { binary } => {
            let outcome = sync(
                mgr,
                &input,
                SyncMode::Install {
                    binary: binary.as_deref(),
                },
            )?;
            report_install(&paths, &outcome);
            mgr.reload(outcome.definition_changed)?;
            let running = mgr.status()?.state == ServiceState::Running;
            println!(
                "{}",
                install_hint(
                    running,
                    outcome.definition_changed,
                    cfg!(target_os = "macos")
                )
            );
            if running
                && !outcome.definition_changed
                && outcome.bundle.as_ref().is_some_and(|b| b.rebuilt)
            {
                println!("Agent bundle updated; run `mahcode server restart` to load it.");
            }
            Ok(())
        }
        ServerAction::Uninstall => {
            let packaged = mgr.is_packaged();
            let definition = mgr.definition_path().display().to_string();
            mgr.remove()?;
            let done = if packaged { "Stopped and disabled" } else { "Removed" };
            println!("{done} {definition} (kept {}).", paths.env_file.display());
            Ok(())
        }
        ServerAction::Start => start_or_restart(mgr, &input, false).await,
        ServerAction::Restart => start_or_restart(mgr, &input, true).await,
        ServerAction::Stop => {
            mgr.stop()?;
            println!("Stopped ({}).", mgr.label());
            Ok(())
        }
        ServerAction::Status => {
            let mut report = status_report(mgr, &runner, &paths, config).await?;
            if let Some(agent) = agent.as_ref()
                && report.binary.as_deref().is_some_and(|b| agent.contains(b))
            {
                report.bundle = Some((agent.root().to_path_buf(), agent.signature_summary()));
            }
            print!("{}", format_status(&report));
            Ok(())
        }
        ServerAction::RefreshBundle => {
            if let Some(agent) = agent.as_ref() {
                let env = std::fs::read_to_string(&paths.env_file)
                    .map(|t| env_file::parse(&t))
                    .unwrap_or_default();
                let daemon = |k: &str| env_file::get(&env, k).map(str::to_string);
                let signing = SigningConfig::resolve(&[&process_env, &daemon]);
                agent.prepare(&std::fs::canonicalize(std::env::current_exe()?)?, &signing)?;
            }
            Ok(())
        }
        ServerAction::Logs { follow, lines } => show_logs(mgr, &paths, lines, follow),
    }
}

/// Next-step hint after `install`. launchd reloads (and so restarts) a loaded
/// job when its plist changed; systemd only re-reads the unit.
pub fn install_hint(running: bool, changed: bool, launchd: bool) -> &'static str {
    match (running, changed, launchd) {
        (false, _, _) => "Start it with `mahcode server start`.",
        (true, false, _) => "Service is running; definition unchanged.",
        (true, true, true) => "Service reloaded with the new definition.",
        (true, true, false) => "Run `mahcode server restart` to apply the new definition.",
    }
}

fn report_install(paths: &ServicePaths, outcome: &SyncOutcome) {
    let what = if outcome.definition_changed {
        "Wrote"
    } else {
        "Unchanged"
    };
    println!(
        "{what} service definition ({}:{}, binary {})",
        outcome.spec.host,
        outcome.spec.port,
        outcome.spec.binary.display()
    );
    if outcome.env_written {
        println!("Updated {}", paths.env_file.display());
    }
    if let Some(bundle) = &outcome.bundle {
        if bundle.rebuilt {
            let signer = bundle.identity.as_deref().unwrap_or("ad-hoc");
            println!(
                "Rebuilt agent bundle {} (signed: {signer})",
                paths.agent_bundle.display()
            );
        }
        if bundle.identity.is_none() {
            eprintln!(
                "warning: the agent bundle is ad-hoc signed; macOS will re-request Privacy & Security \
                 permissions (Accessibility, Automation) after every update. Run \
                 ./scripts/macos-signing-setup.sh once and set MAHCODE_CODESIGN_IDENTITY / \
                 MAHCODE_CODESIGN_KEYCHAIN in local.env."
            );
        }
    }
    for (key, source) in &outcome.sources {
        let from = match source {
            Source::Process => "process env",
            Source::DaemonEnv => "daemon.env",
            Source::LocalEnv => "local.env",
        };
        println!("  {key} <- {from}");
    }
    for key in &outcome.secret_like {
        eprintln!(
            "warning: {key} in {} looks like a secret value; use a *_FILE path instead",
            paths.env_file.display()
        );
    }
}

async fn start_or_restart(
    mgr: &dyn ServiceManager,
    input: &SyncInput<'_>,
    restart: bool,
) -> Result<(), CliError> {
    let outcome = sync(mgr, input, SyncMode::Refresh)?;
    if outcome.env_written
        || outcome.definition_changed
        || outcome.bundle.as_ref().is_some_and(|b| b.rebuilt)
    {
        report_install(input.paths, &outcome);
    }
    let spec = &outcome.spec;
    let host = probe_host(&spec.host);
    let before = mgr.status()?;
    if before.state != ServiceState::Running && check_daemon_health(&host, spec.port).await? {
        return Err(CliError::Daemon(format!(
            "another mahcode daemon (not managed by the service) already answers on http://{host}:{}; \
             stop it first (e.g. `pkill -f 'mahcode serve --port {}'`)",
            spec.port, spec.port
        )));
    }
    let rebuilt = outcome.bundle.as_ref().is_some_and(|b| b.rebuilt);
    if !restart && before.state == ServiceState::Running && !outcome.definition_changed && !rebuilt
    {
        println!(
            "Already running (pid {}).",
            before.pid.map_or("?".into(), |p| p.to_string())
        );
        return Ok(());
    }
    if rotate_log(&spec.log_file, LOG_ROTATE_BYTES)? {
        println!("Rotated {} to .1", spec.log_file.display());
    }
    if restart || (rebuilt && before.state == ServiceState::Running) {
        mgr.restart(outcome.definition_changed)?;
    } else {
        mgr.start(outcome.definition_changed)?;
    }
    let started = Instant::now();
    let old_pid = before.pid;
    while started.elapsed() < HEALTH_WAIT {
        let status = mgr.status()?;
        let fresh = status.pid.is_some() && (old_pid.is_none() || status.pid != old_pid);
        if status.state == ServiceState::Running
            && fresh
            && check_daemon_health(&host, spec.port).await?
        {
            println!(
                "mahcode daemon running (pid {}) — healthy at http://{host}:{}",
                status.pid.unwrap_or_default(),
                spec.port
            );
            return Ok(());
        }
        tokio::time::sleep(Duration::from_millis(250)).await;
    }
    Err(CliError::Daemon(format!(
        "service started but http://{host}:{}/api/health was not healthy within {HEALTH_WAIT:?}; see `mahcode server logs`",
        spec.port
    )))
}

fn uptime(runner: &dyn Runner, pid: u32) -> Option<String> {
    let out = runner
        .run("ps", &["-o", "etime=", "-p", &pid.to_string()])
        .ok()?;
    let up = out.stdout.trim();
    (out.ok() && !up.is_empty()).then(|| up.to_string())
}

fn log_display(mgr: &dyn ServiceManager, log_file: &Path) -> String {
    let (program, args) = mgr.log_command(log_file, 100, false);
    if program == "tail" {
        log_file.display().to_string()
    } else {
        format!("{program} {}", args.join(" "))
    }
}

async fn status_report(
    mgr: &dyn ServiceManager,
    runner: &dyn Runner,
    paths: &ServicePaths,
    config: &MahcodeConfig,
) -> Result<StatusReport, CliError> {
    let status = mgr.status()?;
    let def = std::fs::read_to_string(mgr.definition_path()).ok();
    let (host, port) = if mgr.is_packaged() {
        env_address(paths)
    } else {
        (
            def.as_deref()
                .and_then(|d| definition_arg(d, "--host"))
                .unwrap_or_else(|| config.server_host()),
            def.as_deref()
                .and_then(definition_port)
                .unwrap_or_else(|| config.server_port()),
        )
    };
    let env = std::fs::read_to_string(&paths.env_file)
        .map(|t| env_file::parse(&t))
        .unwrap_or_default();
    let probe = probe_host(&host);
    Ok(StatusReport {
        label: mgr.label(),
        uptime: status.pid.and_then(|pid| uptime(runner, pid)),
        status,
        binary: def.as_deref().and_then(|d| mgr.parse_binary(d)),
        health_url: format!("http://{probe}:{port}/api/health"),
        healthy: check_daemon_health(&probe, port).await?,
        definition: mgr.definition_path().to_path_buf(),
        env_file: paths.env_file.clone(),
        logs: log_display(mgr, &paths.log_file(&env)),
        bundle: None,
    })
}

fn show_logs(
    mgr: &dyn ServiceManager,
    paths: &ServicePaths,
    lines: usize,
    follow: bool,
) -> Result<(), CliError> {
    let env = std::fs::read_to_string(&paths.env_file)
        .map(|t| env_file::parse(&t))
        .unwrap_or_default();
    let log_file = paths.log_file(&env);
    let (program, args) = mgr.log_command(&log_file, lines, follow);
    if program == "tail" && !log_file.exists() && !follow {
        println!("No log yet at {}", log_file.display());
        return Ok(());
    }
    let status = std::process::Command::new(&program)
        .args(&args)
        .status()
        .map_err(|e| CliError::Daemon(format!("failed to run `{program}`: {e}")))?;
    if status.success() || follow {
        Ok(())
    } else {
        Err(CliError::Daemon(format!(
            "`{program}` exited with {status}"
        )))
    }
}

#[cfg(test)]
#[path = "cmd_tests.rs"]
mod tests;
