//! `mahcode update` — replace a release install with the latest release.
//!
//! The binary (and the desktop app the installer added) is downloaded,
//! verified against `SHA256SUMS` and only then renamed into place. The service
//! is restarted only when it runs this binary, and its definition is not
//! rewritten.

pub mod app;
pub mod release;
pub mod service;

use std::io::{IsTerminal, Write};
use std::path::{Path, PathBuf};

use mahcode_core::release::{InstallKind, PackageFormat, is_newer};

use crate::error::CliError;
use crate::service::{ServicePaths, SystemRunner};
use app::InstalledApp;
use release::{Fetcher, HttpFetcher, Release};

/// Windows cannot be updated in place yet; the installer upgrades it.
const WINDOWS_UPDATE: &str =
    "irm https://raw.githubusercontent.com/mahcodeorg/mahcode/main/scripts/install.ps1 | iex";

/// What one run of `update` works on.
pub struct Plan<'a> {
    pub current: &'a str,
    pub exe: &'a Path,
    pub home: &'a Path,
    pub target: &'a str,
}

/// Files that are downloaded, verified and ready to be moved into place.
pub struct Staged {
    dir: PathBuf,
    binary: Option<PathBuf>,
    app: Option<app::StagedApp>,
}

impl Drop for Staged {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// Release asset platform of this build.
pub fn target() -> Result<&'static str, CliError> {
    match (std::env::consts::OS, std::env::consts::ARCH) {
        ("macos", "aarch64") => Ok("aarch64-apple-darwin"),
        ("linux", "x86_64") => Ok("x86_64-unknown-linux-gnu"),
        ("linux", "aarch64") => Ok("aarch64-unknown-linux-gnu"),
        (os, arch) => Err(CliError::Daemon(format!(
            "no published release for {os}/{arch}"
        ))),
    }
}

/// Download everything that changes. The app is included when the installed
/// one is ours and at another version, so both stay together.
pub async fn stage(
    fetcher: &dyn Fetcher,
    plan: &Plan<'_>,
    release: &Release,
    installed_app: Option<&InstalledApp>,
) -> Result<Staged, CliError> {
    let version = release.version();
    let parent = plan
        .exe
        .parent()
        .ok_or_else(|| CliError::Daemon("the binary has no parent directory".into()))?;
    // Next to the binary, so the final rename stays on one filesystem.
    let dir = parent.join(format!(".mahcode-update-{}", std::process::id()));
    std::fs::create_dir_all(&dir).map_err(|e| {
        CliError::Daemon(format!("cannot write to {}: {e}", parent.display()))
    })?;
    let mut staged = Staged {
        dir,
        binary: None,
        app: None,
    };
    let sums = release.checksums(fetcher).await?;
    if is_newer(version, plan.current) {
        let name = format!("mahcode-{version}-{}", plan.target);
        release
            .download(fetcher, &sums, &format!("{name}.tar.gz"), &staged.dir)
            .await?;
        release::unpack_tar(&staged.dir.join(format!("{name}.tar.gz")), &staged.dir)?;
        let binary = staged.dir.join(name).join("mahcode");
        release::check_runs(&binary)?;
        staged.binary = Some(binary);
    }
    if let Some(installed) = installed_app.filter(|a| is_newer(version, &a.version)) {
        staged.app = app::stage(fetcher, release, &sums, installed, plan.target, &staged.dir).await?;
    }
    Ok(staged)
}

fn backup_path(path: &Path) -> PathBuf {
    let mut name = path
        .file_name()
        .map(|n| n.to_os_string())
        .unwrap_or_default();
    name.push(".old");
    path.with_file_name(name)
}

fn restore_backup(backup: &Path, target: &Path, cause: impl std::fmt::Display) -> CliError {
    match std::fs::rename(backup, target) {
        Ok(()) => CliError::Daemon(cause.to_string()),
        Err(rb_err) => CliError::Daemon(format!(
            "{cause}; rollback of {} to {} failed: {rb_err}",
            backup.display(),
            target.display()
        )),
    }
}

/// Move the staged files into place. The daemon binary is replaced first (with
/// a `.old` backup rolled back if app replacement fails), and the `app-install`
/// record is only written once both replacements succeed.
pub fn apply(staged: &Staged, plan: &Plan<'_>, release: &Release) -> Result<(), CliError> {
    let mut exe_backup: Option<PathBuf> = None;
    if let Some(binary) = &staged.binary {
        let backup = backup_path(plan.exe);
        let _ = std::fs::remove_file(&backup);
        let had_existing = plan.exe.exists();
        if had_existing {
            std::fs::rename(plan.exe, &backup)?;
            exe_backup = Some(backup);
        }
        if let Err(err) = std::fs::rename(binary, plan.exe) {
            if let Some(backup) = exe_backup.take() {
                return Err(restore_backup(&backup, plan.exe, err));
            }
            return Err(err.into());
        }
    }
    if let Some(app) = &staged.app {
        if let Err(err) = app::replace(app, plan.home) {
            if let Some(backup) = exe_backup.take() {
                return Err(restore_backup(&backup, plan.exe, err));
            }
            return Err(err);
        }
        if let Some(backup) = exe_backup.take() {
            let _ = std::fs::remove_file(&backup);
        }
        app::write_record(app, plan.home, release.version())?;
    }
    if let Some(backup) = exe_backup {
        let _ = std::fs::remove_file(&backup);
    }
    if staged.binary.is_some() {
        println!("Updated {} to {}.", plan.exe.display(), release.version());
    }
    if let Some(app) = &staged.app {
        println!("Updated the desktop app at {}.", app.location().display());
    }
    Ok(())
}

/// What to do to get a newer version, for an install of this kind.
pub fn instructions(kind: InstallKind) -> String {
    match kind {
        InstallKind::Package(format) if format != PackageFormat::Aur => format!(
            "download the new package from \
             https://github.com/mahcodeorg/mahcode/releases/latest and run: {}",
            kind.update_command()
        ),
        InstallKind::Release if cfg!(windows) => WINDOWS_UPDATE.to_string(),
        _ => kind.update_command().to_string(),
    }
}

/// Why `update` leaves this install alone; `None` when it may replace it.
pub fn refusal(kind: InstallKind) -> Option<String> {
    let how = instructions(kind);
    match kind {
        InstallKind::Release if cfg!(windows) => Some(format!(
            "`mahcode update` does not work on Windows yet, so nothing was changed. \
             Stop mahcode, then run the new setup file from \
             https://github.com/mahcodeorg/mahcode/releases, or in PowerShell: {how}"
        )),
        InstallKind::Release => None,
        InstallKind::Source => Some(format!(
            "this mahcode was built from source, so `update` leaves it alone. \
             In your checkout run: {how}"
        )),
        InstallKind::Container => Some(format!(
            "this mahcode is part of a container image. Run `{how}` and recreate the container."
        )),
        InstallKind::Package(_) => Some(format!(
            "this mahcode was installed by a package manager, which owns its files, so \
             `update` leaves it alone. To update, {}{how}. Then run `mahcode server restart`.",
            if how.starts_with("download") { "" } else { "run: " }
        )),
    }
}

fn confirm_restart() -> Result<bool, CliError> {
    println!("Updating restarts the mahcode service, which interrupts running chats.");
    if !std::io::stdin().is_terminal() {
        return Err(CliError::Daemon(
            "not a terminal, so nothing was changed; run `mahcode update --yes`".into(),
        ));
    }
    print!("Update and restart now? [y/N] ");
    std::io::stdout().flush()?;
    let mut answer = String::new();
    std::io::stdin().read_line(&mut answer)?;
    Ok(matches!(answer.trim(), "y" | "Y" | "yes"))
}

/// Entry point for `mahcode update`.
pub async fn handle_update(yes: bool, check: bool) -> Result<(), CliError> {
    let current = mahcode_core::VERSION;
    let kind = InstallKind::current();
    let fetcher = HttpFetcher::new()?;
    if check {
        let release = Release::latest(&fetcher).await?;
        if is_newer(release.version(), current) {
            // The Windows file is added to a release after the others, or not at all.
            if cfg!(windows) && kind == InstallKind::Release {
                let asset = format!("mahcode-{}-x86_64-pc-windows-msvc.zip", release.version());
                let sums = release.checksums(&fetcher).await?;
                if release::listed_sha(&sums, &asset).is_none() {
                    println!(
                        "mahcode {} is out, but has no Windows download yet (you have {current}).",
                        release.version()
                    );
                    return Ok(());
                }
            }
            println!(
                "mahcode {} is available (you have {current}). Update with: {}",
                release.version(),
                instructions(kind)
            );
        } else {
            println!("mahcode {current} is up to date.");
        }
        return Ok(());
    }
    if let Some(why) = refusal(kind) {
        return Err(CliError::Daemon(why));
    }

    let release = Release::latest(&fetcher).await?;
    let paths = ServicePaths::current()?;
    let exe = std::fs::canonicalize(std::env::current_exe()?)?;
    let plan = Plan {
        current,
        exe: &exe,
        home: &paths.home,
        target: target()?,
    };
    let installed_app = app::installed(plan.home)?;
    let binary_behind = is_newer(release.version(), current);
    let app_behind = installed_app
        .as_ref()
        .is_some_and(|a| is_newer(release.version(), &a.version));
    if !binary_behind && !app_behind {
        println!("mahcode {current} is up to date.");
        return Ok(());
    }

    let runner = SystemRunner;
    // Looked up before the binary is replaced: macOS compares checksums.
    let running = if binary_behind {
        service::running_service(&paths, &runner, &exe)?
    } else {
        None
    };
    let bundled = binary_behind && service::uses_bundle(&paths, &runner, &exe)?;
    if running.is_some() && !yes && !confirm_restart()? {
        println!("Nothing was changed.");
        return Ok(());
    }
    let staged = stage(&fetcher, &plan, &release, installed_app.as_ref()).await?;
    apply(&staged, &plan, &release)?;
    if bundled {
        service::refresh_bundle(&runner, &exe)?;
    }
    if staged.app.is_some() {
        println!("Reopen the app to use the new version.");
    } else if app_behind {
        println!("The desktop app was not updated (release {} has none that works here).", release.version());
    }
    let places = app::usual_places(plan.home, exe.parent().unwrap_or(plan.home));
    if let Some(other) = app::unmanaged(&places, installed_app.as_ref()) {
        println!("{}", app::unmanaged_notice(&other, cfg!(target_os = "macos")));
    }
    match running {
        Some(service) => service::restart(&paths, &runner, &service).await?,
        None if binary_behind => println!(
            "No running service uses this binary. A server you started yourself keeps the old version until restarted."
        ),
        None => {}
    }
    Ok(())
}

#[cfg(test)]
#[path = "tests.rs"]
mod tests;
