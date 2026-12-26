//! Restart the installed service after `update`, only when it runs the binary
//! that was replaced. The definition is left as the user has it (`server
//! restart` would render it again).

use std::path::Path;
use std::time::{Duration, Instant};

use crate::daemon_mgr::check_daemon_health;
use crate::error::CliError;
use crate::service::bundle::sha256_file;
use crate::service::cmd::{HEALTH_WAIT, probe_host};
use crate::service::{
    Runner, ServiceManager, ServicePaths, ServiceState, current_uid, definition_arg,
    definition_port, launchd, platform_manager, run_checked, systemd,
};

/// The running service that uses this binary.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunningService {
    /// macOS: it runs a copy of the binary inside the agent app bundle.
    pub bundled: bool,
    pub pid: Option<u32>,
    pub host: String,
    pub port: u16,
}

/// Whether a definition naming `binary` runs `exe`: the file itself, or the
/// macOS agent bundle built from it.
pub fn runs_binary(paths: &ServicePaths, binary: &Path, exe: &Path) -> Result<bool, CliError> {
    if binary.starts_with(&paths.agent_bundle) {
        let info = std::fs::read_to_string(paths.agent_bundle.join("Contents/Info.plist"));
        let sha = sha256_file(exe)?;
        return Ok(info.is_ok_and(|info| info.contains(&sha)));
    }
    Ok(std::fs::canonicalize(binary).is_ok_and(|binary| binary == exe))
}

/// The service, if it is running and runs `exe`.
pub fn running_service(
    paths: &ServicePaths,
    runner: &dyn Runner,
    exe: &Path,
) -> Result<Option<RunningService>, CliError> {
    running_with(platform_manager(paths, runner)?.as_ref(), paths, exe)
}

pub(crate) fn running_with(
    manager: &dyn ServiceManager,
    paths: &ServicePaths,
    exe: &Path,
) -> Result<Option<RunningService>, CliError> {
    let Ok(definition) = std::fs::read_to_string(manager.definition_path()) else {
        return Ok(None);
    };
    let Some(binary) = manager.parse_binary(&definition) else {
        return Ok(None);
    };
    if !runs_binary(paths, &binary, exe)? {
        return Ok(None);
    }
    // No way to ask (no systemd user session): there is nothing to restart.
    let Ok(status) = manager.status() else {
        return Ok(None);
    };
    if status.state != ServiceState::Running {
        return Ok(None);
    }
    Ok(Some(RunningService {
        bundled: binary.starts_with(&paths.agent_bundle),
        pid: status.pid,
        host: definition_arg(&definition, "--host").unwrap_or_else(|| "127.0.0.1".into()),
        port: definition_port(&definition).unwrap_or(4040),
    }))
}

fn restart_command(
    runner: &dyn Runner,
    exe: &Path,
    service: &RunningService,
) -> Result<(), CliError> {
    if cfg!(target_os = "macos") {
        if service.bundled {
            run_checked(runner, &exe.display().to_string(), &["server", "refresh-bundle"])?;
        }
        let job = format!("gui/{}/{}", current_uid(), launchd::LABEL);
        run_checked(runner, "launchctl", &["kickstart", "-k", &job])?;
    } else {
        run_checked(runner, "systemctl", &["--user", "restart", systemd::UNIT])?;
    }
    Ok(())
}

/// Restart and wait for the new process to answer.
pub async fn restart(
    paths: &ServicePaths,
    runner: &dyn Runner,
    exe: &Path,
    service: &RunningService,
) -> Result<(), CliError> {
    println!("Restarting the mahcode service");
    restart_command(runner, exe, service)?;
    let manager = platform_manager(paths, runner)?;
    let host = probe_host(&service.host);
    let started = Instant::now();
    while started.elapsed() < HEALTH_WAIT {
        let status = manager.status()?;
        if status.state == ServiceState::Running
            && status.pid != service.pid
            && check_daemon_health(&host, service.port).await?
        {
            println!("mahcode is running at http://{host}:{}", service.port);
            return Ok(());
        }
        tokio::time::sleep(Duration::from_millis(250)).await;
    }
    Err(CliError::Daemon(
        "updated, but the service did not become healthy; see `mahcode server logs`".into(),
    ))
}
