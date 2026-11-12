//! Daemon process hardening: optional root → unprivileged drop and
//! non-dumpable process state (Linux only).
//!
//! Cloud deployments start `mahcode serve` as root with `MAHCODE_RUN_AS` (or
//! `serve --run-as`) set to `<uid>:<gid>`. Startup then:
//!
//! 1. resolves every secret (`*_FILE` files are root-only, mode `0400`),
//! 2. drops supplementary groups, gid and uid to the target and verifies
//!    that root cannot be regained,
//! 3. marks the process non-dumpable (`PR_SET_DUMPABLE = 0`) so processes
//!    running as the same uid — i.e. agent tools — cannot read
//!    `/proc/<pid>/environ` or `/proc/<pid>/mem` of the daemon.
//!
//! Step 3 always runs on Linux, with or without a drop. On other platforms
//! the module is a no-op (with a debug log); `MAHCODE_RUN_AS` is rejected
//! there unless already running as the target uid.

use std::fmt;

/// Environment variable naming the target `<uid>:<gid>`.
pub const RUN_AS_ENV: &str = "MAHCODE_RUN_AS";

/// Target identity parsed from `MAHCODE_RUN_AS` / `--run-as`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RunAs {
    pub uid: u32,
    pub gid: u32,
}

impl fmt::Display for RunAs {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}:{}", self.uid, self.gid)
    }
}

/// What startup must do about the requested identity.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RunAsAction {
    /// No identity requested; keep running as-is.
    Keep,
    /// Already running as the requested identity; nothing to drop.
    AlreadyTarget,
    /// Running as root: drop to the target identity.
    Drop(RunAs),
}

/// Parses `<uid>:<gid>` (both decimal, non-root).
///
/// # Errors
/// Returns a human-readable message for malformed values or a root target.
pub fn parse_run_as(raw: &str) -> Result<RunAs, String> {
    let raw = raw.trim();
    let (uid, gid) = raw
        .split_once(':')
        .ok_or_else(|| format!("{RUN_AS_ENV} must be '<uid>:<gid>', got '{raw}'"))?;
    let parse = |part: &str, what: &str| {
        part.trim()
            .parse::<u32>()
            .map_err(|_| format!("{RUN_AS_ENV} {what} must be a decimal number, got '{part}'"))
    };
    let target = RunAs {
        uid: parse(uid, "uid")?,
        gid: parse(gid, "gid")?,
    };
    if target.uid == 0 || target.gid == 0 {
        return Err(format!(
            "{RUN_AS_ENV}={target} would keep root privileges; use an unprivileged uid:gid"
        ));
    }
    Ok(target)
}

/// Decides what to do given the requested target and current ids.
///
/// # Errors
/// When a target is requested but the process is neither root nor already
/// running as the target uid/gid.
pub fn decide(
    requested: Option<RunAs>,
    uid: u32,
    euid: u32,
    gid: u32,
) -> Result<RunAsAction, String> {
    let Some(target) = requested else {
        return Ok(RunAsAction::Keep);
    };
    if euid == 0 {
        return Ok(RunAsAction::Drop(target));
    }
    if uid == target.uid && euid == target.uid && gid == target.gid {
        return Ok(RunAsAction::AlreadyTarget);
    }
    Err(format!(
        "{RUN_AS_ENV}={target} requires starting as root (current uid {uid}, euid {euid}, gid {gid})"
    ))
}

/// Resolves the requested identity: the CLI flag wins over the env var.
///
/// # Errors
/// See [`parse_run_as`].
pub fn requested_run_as(flag: Option<&str>) -> Result<Option<RunAs>, String> {
    let env = std::env::var(RUN_AS_ENV).ok();
    match flag.or(env.as_deref()).map(str::trim) {
        None | Some("") => Ok(None),
        Some(raw) => parse_run_as(raw).map(Some),
    }
}

/// Applies the privilege drop (if requested) and marks the process
/// non-dumpable. Must run before any threads are spawned, after secrets were
/// resolved.
///
/// # Errors
/// Any failed or unverifiable step aborts startup.
pub fn harden_daemon(requested: Option<RunAs>) -> Result<(), String> {
    imp::harden(requested)
}

/// Daemon startup sequence, run before the async runtime exists:
/// resolve all secrets (reading root-only `*_FILE`s), then drop privileges
/// and mark the process non-dumpable, then install the resolved secrets for
/// the rest of the process. Secret values are never logged.
///
/// # Errors
/// Invalid `MAHCODE_RUN_AS`, unreadable/empty secret files, or a failed drop.
pub fn prepare_daemon(run_as_flag: Option<&str>) -> Result<(), String> {
    let requested = requested_run_as(run_as_flag)?;
    let secrets =
        mahcode_core::secrets::Secrets::from_process_env().map_err(|error| error.to_string())?;
    harden_daemon(requested)?;
    let names: Vec<&str> = secrets.names().collect();
    tracing::debug!(?names, "resolved daemon secrets");
    mahcode_core::secrets::install(secrets);
    Ok(())
}

#[cfg(target_os = "linux")]
mod imp {
    use super::{RunAs, RunAsAction, decide};

    fn last_error(step: &str) -> String {
        format!("{step} failed: {}", std::io::Error::last_os_error())
    }

    fn drop_to(target: RunAs) -> Result<(), String> {
        // SAFETY: plain libc syscalls with valid arguments; called while the
        // process is still single-threaded (before the tokio runtime starts).
        unsafe {
            if libc::setgroups(0, std::ptr::null()) != 0 {
                return Err(last_error("setgroups([])"));
            }
            if libc::setgid(target.gid) != 0 {
                return Err(last_error("setgid"));
            }
            if libc::setuid(target.uid) != 0 {
                return Err(last_error("setuid"));
            }
            let ids = (
                libc::getuid(),
                libc::geteuid(),
                libc::getgid(),
                libc::getegid(),
            );
            if ids != (target.uid, target.uid, target.gid, target.gid) {
                return Err(format!("privilege drop to {target} left ids {ids:?}"));
            }
            if libc::setuid(0) == 0 || libc::seteuid(0) == 0 {
                return Err("privilege drop is reversible: regained root".into());
            }
        }
        Ok(())
    }

    pub(super) fn harden(requested: Option<RunAs>) -> Result<(), String> {
        // SAFETY: id getters have no preconditions.
        let (uid, euid, gid) = unsafe { (libc::getuid(), libc::geteuid(), libc::getgid()) };
        match decide(requested, uid, euid, gid)? {
            RunAsAction::Drop(target) => {
                drop_to(target)?;
                tracing::info!(%target, "dropped root privileges");
            }
            RunAsAction::AlreadyTarget | RunAsAction::Keep => {}
        }
        // setuid resets dumpability, so this must come after the drop.
        // SAFETY: PR_SET_DUMPABLE with 0 has no memory-safety implications.
        if unsafe { libc::prctl(libc::PR_SET_DUMPABLE, 0, 0, 0, 0) } != 0 {
            return Err(last_error("prctl(PR_SET_DUMPABLE, 0)"));
        }
        tracing::debug!("daemon marked non-dumpable");
        Ok(())
    }
}

#[cfg(not(target_os = "linux"))]
mod imp {
    use super::{RunAs, RunAsAction, decide};

    pub(super) fn harden(requested: Option<RunAs>) -> Result<(), String> {
        #[cfg(unix)]
        // SAFETY: id getters have no preconditions.
        let (uid, euid, gid) = unsafe { (libc::getuid(), libc::geteuid(), libc::getgid()) };
        #[cfg(not(unix))]
        let (uid, euid, gid) = (u32::MAX, u32::MAX, u32::MAX);
        match decide(requested, uid, euid, gid)? {
            RunAsAction::Drop(target) => Err(format!(
                "{}={target} privilege drop is only supported on Linux",
                super::RUN_AS_ENV
            )),
            RunAsAction::AlreadyTarget | RunAsAction::Keep => {
                tracing::debug!("process hardening (PR_SET_DUMPABLE) is Linux-only; skipped");
                Ok(())
            }
        }
    }
}

#[cfg(test)]
#[path = "privilege_tests.rs"]
mod privilege_tests;
