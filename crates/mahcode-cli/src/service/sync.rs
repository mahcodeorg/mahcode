//! Write `daemon.env` and the service definition, reporting what changed.

use std::path::{Path, PathBuf};

use super::bundle::{AGENT_BUNDLE_ID, AgentBundle, Prepared, SigningConfig};
use super::env_file::{self, Entries, Source};
use super::systemd::PACKAGED_BINARY;
use super::{ServiceManager, ServicePaths, ServiceSpec, resolve_binary};
use crate::error::CliError;

/// Rotate the log once it exceeds this size.
pub const LOG_ROTATE_BYTES: u64 = 10 * 1024 * 1024;

/// How the definition is (re)generated.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SyncMode<'a> {
    /// `server install`: merge env sources, resolve the binary afresh.
    Install { binary: Option<&'a Path> },
    /// `start`/`restart`: re-render from the existing daemon.env and keep the
    /// recorded binary. Falls back to `Install` when nothing is installed yet.
    Refresh,
}

/// Inputs gathered from the environment (injected for tests).
pub struct SyncInput<'a> {
    pub paths: &'a ServicePaths,
    pub process_env: &'a dyn Fn(&str) -> Option<String>,
    /// Parsed `local.env` of the current checkout, if any.
    pub local_env: Entries,
    pub current_exe: Option<PathBuf>,
    pub default_host: String,
    pub default_port: u16,
    /// macOS: wrap the binary in the signed agent app bundle.
    pub bundle: Option<&'a AgentBundle<'a>>,
}

/// Result of a sync.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SyncOutcome {
    pub spec: ServiceSpec,
    pub definition_changed: bool,
    pub env_written: bool,
    /// Managed keys that were merged, with their source (empty on refresh).
    pub sources: Vec<(&'static str, Source)>,
    /// daemon.env keys whose names suggest a secret value.
    pub secret_like: Vec<String>,
    /// Agent bundle state when the service runs from one.
    pub bundle: Option<Prepared>,
}

fn read_opt(path: &Path) -> Result<Option<String>, CliError> {
    match std::fs::read_to_string(path) {
        Ok(text) => Ok(Some(text)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e.into()),
    }
}

fn write_file(path: &Path, text: &str, mode: u32) -> Result<(), CliError> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(path, text)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode))?;
    }
    #[cfg(not(unix))]
    let _ = mode;
    Ok(())
}

/// Write daemon.env (when needed) and the rendered definition (when changed).
pub fn sync(
    mgr: &dyn ServiceManager,
    input: &SyncInput<'_>,
    mode: SyncMode<'_>,
) -> Result<SyncOutcome, CliError> {
    let paths = input.paths;
    let env_text = read_opt(&paths.env_file)?;
    let existing_env = env_text.as_deref().map(env_file::parse).unwrap_or_default();
    let existing_def = read_opt(mgr.definition_path())?;
    let packaged = mgr.is_packaged();
    if packaged && matches!(mode, SyncMode::Install { binary: Some(_) }) {
        return Err(CliError::Daemon(
            "the service of a packaged mahcode always runs /usr/bin/mahcode; `--binary` \
             is not supported"
                .into(),
        ));
    }
    let mode = match mode {
        SyncMode::Refresh if existing_def.is_none() || (packaged && env_text.is_none()) => {
            SyncMode::Install { binary: None }
        }
        other => other,
    };

    let (env, sources) = match mode {
        SyncMode::Install { .. } => {
            env_file::merge(input.process_env, &existing_env, &input.local_env)
        }
        SyncMode::Refresh => (existing_env, Vec::new()),
    };
    let rendered_env = env_file::render(&env);
    let env_written = matches!(mode, SyncMode::Install { .. })
        && env_text.as_deref() != Some(rendered_env.as_str());
    if env_written {
        write_file(&paths.env_file, &rendered_env, 0o600)?;
    }

    let in_bundle = |p: &Path| input.bundle.is_some_and(|b| b.contains(p));
    let source = match mode {
        _ if packaged => PathBuf::from(PACKAGED_BINARY),
        SyncMode::Install { binary } => {
            resolve_binary(binary, &paths.home, input.current_exe.clone())?
        }
        SyncMode::Refresh => match existing_def.as_deref().and_then(|d| mgr.parse_binary(d)) {
            Some(path) if path.is_file() && !in_bundle(&path) => path,
            Some(path) if path.is_file() => {
                resolve_binary(None, &paths.home, input.current_exe.clone()).unwrap_or(path)
            }
            _ => resolve_binary(None, &paths.home, input.current_exe.clone())?,
        },
    };
    let (binary, bundle) = match input.bundle {
        Some(agent) => {
            let local = |k: &str| env_file::get(&input.local_env, k).map(str::to_string);
            let daemon = |k: &str| env_file::get(&env, k).map(str::to_string);
            let signing = SigningConfig::resolve(&[input.process_env, &local, &daemon]);
            let prepared = agent.prepare(&source, &signing)?;
            (prepared.executable.clone(), Some(prepared))
        }
        None => (source, None),
    };
    let host = env_file::get(&env, "HOST")
        .map(str::to_string)
        .unwrap_or_else(|| input.default_host.clone());
    let port = env_file::get(&env, "PORT")
        .and_then(|p| p.parse().ok())
        .unwrap_or(input.default_port);
    let log_file = paths.log_file(&env);
    if let Some(dir) = log_file.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let secret_like = env
        .iter()
        .filter(|(k, _)| env_file::looks_secret(k))
        .map(|(k, _)| k.clone())
        .collect();
    let spec = ServiceSpec {
        binary,
        host,
        port,
        home: paths.home.clone(),
        env,
        log_file,
        bundle_id: bundle.as_ref().map(|_| AGENT_BUNDLE_ID.to_string()),
    };

    let definition = mgr.render(&spec);
    let definition_changed = !packaged && existing_def.as_deref() != Some(definition.as_str());
    if definition_changed {
        write_file(mgr.definition_path(), &definition, 0o644)?;
    }
    Ok(SyncOutcome {
        spec,
        definition_changed,
        env_written,
        sources,
        secret_like,
        bundle,
    })
}

/// Rename `log` to `log.1` when it is larger than `max_bytes`.
pub fn rotate_log(log: &Path, max_bytes: u64) -> Result<bool, CliError> {
    match std::fs::metadata(log) {
        Ok(meta) if meta.len() > max_bytes => {
            let mut rotated = log.as_os_str().to_owned();
            rotated.push(".1");
            std::fs::rename(log, PathBuf::from(rotated))?;
            Ok(true)
        }
        _ => Ok(false),
    }
}

#[cfg(test)]
#[path = "sync_tests.rs"]
mod tests;
