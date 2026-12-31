//! The macOS app the installer added, recorded in
//! `~/.local/share/mahcode/app-install` as the path and checksum of its
//! executable. A copy that no longer matches was rebuilt or replaced by
//! someone else and is left alone.

use std::path::{Path, PathBuf};

use super::release::{Fetcher, Release, listed_sha, run_tool};
use crate::error::CliError;
use crate::service::bundle::{sha256_file, swap_bundle_dir};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstalledApp {
    pub executable: PathBuf,
    pub version: String,
}

/// A downloaded app, ready to replace the installed one.
pub struct StagedApp {
    source: PathBuf,
    installed: InstalledApp,
}

impl StagedApp {
    /// What gets replaced: the `.app` directory.
    pub fn location(&self) -> &Path {
        bundle_of(&self.installed.executable).unwrap_or(&self.installed.executable)
    }
}

fn bundle_of(executable: &Path) -> Option<&Path> {
    executable
        .ancestors()
        .find(|p| p.extension().is_some_and(|e| e == "app"))
}

fn record_path(home: &Path) -> PathBuf {
    home.join(".local/share/mahcode/app-install")
}

/// The app the installer put here, if it is still that one.
pub fn installed(home: &Path) -> Result<Option<InstalledApp>, CliError> {
    let Ok(record) = std::fs::read_to_string(record_path(home)) else {
        return Ok(None);
    };
    let field = |name: &str| {
        record
            .lines()
            .find_map(|l| l.strip_prefix(name)?.strip_prefix('='))
    };
    let (Some(path), Some(sha), Some(version)) = (field("path"), field("sha256"), field("version"))
    else {
        return Ok(None);
    };
    let executable = PathBuf::from(path);
    if !executable.is_file() || sha256_file(&executable)? != sha {
        return Ok(None);
    }
    Ok(Some(InstalledApp {
        executable,
        version: version.to_string(),
    }))
}

/// An app someone else installed (the DMG, TestFlight, a source build), which
/// `update` never replaces.
pub fn unmanaged(places: &[PathBuf], ours: Option<&InstalledApp>) -> Option<PathBuf> {
    places
        .iter()
        .find(|place| {
            place.exists() && !ours.is_some_and(|app| app.executable.starts_with(place))
        })
        .cloned()
}

/// Where a desktop app is looked for. There is one for macOS only.
pub fn usual_places(home: &Path) -> Vec<PathBuf> {
    if cfg!(target_os = "macos") {
        vec![
            PathBuf::from("/Applications/mahcode.app"),
            home.join("Applications/mahcode.app"),
        ]
    } else {
        Vec::new()
    }
}

/// What to tell the owner of such an app.
pub fn unmanaged_notice(app: &Path) -> String {
    format!(
        "The desktop app at {} was not installed by mahcode, so it is left as it is. \
         Update it the way you installed it: TestFlight, or the newest DMG from \
         https://github.com/mahcodeorg/mahcode/releases/latest (added some time after each release).",
        app.display()
    )
}

/// The program inside an app bundle. Releases up to 1.12 named it `mahcode`.
fn bundle_executable(bundle: &Path) -> PathBuf {
    let programs = bundle.join("Contents/MacOS");
    let program = programs.join("mahcode-app");
    if program.is_file() {
        program
    } else {
        programs.join("mahcode")
    }
}

/// Download the app of `release`. `None` when there is none for this platform.
pub async fn stage(
    fetcher: &dyn Fetcher,
    release: &Release,
    sums: &str,
    installed: &InstalledApp,
    target: &str,
    dir: &Path,
) -> Result<Option<StagedApp>, CliError> {
    let asset = format!("mahcode-app-{}-{target}.zip", release.version());
    if !target.ends_with("apple-darwin")
        || bundle_of(&installed.executable).is_none()
        || listed_sha(sums, &asset).is_none()
    {
        return Ok(None);
    }
    release.download(fetcher, sums, &asset, dir).await?;
    let out = dir.join("app");
    run_tool(
        "ditto",
        &["-x".as_ref(), "-k".as_ref(), dir.join(&asset).as_os_str(), out.as_os_str()],
    )?;
    let source = out.join("mahcode.app");
    run_tool("codesign", &["--verify".as_ref(), "--strict".as_ref(), source.as_os_str()])?;
    Ok(Some(StagedApp {
        source,
        installed: installed.clone(),
    }))
}

/// Swap the new app files into place without updating the install record yet.
pub fn replace(staged: &StagedApp) -> Result<(), CliError> {
    let bundle = staged.location();
    // Beside the app, so both renames stay on its filesystem.
    let new = bundle.with_extension("app.new");
    let old = bundle.with_extension("app.old");
    let _ = std::fs::remove_dir_all(&new);
    let _ = std::fs::remove_dir_all(&old);
    run_tool("ditto", &[staged.source.as_os_str(), new.as_os_str()])?;
    swap_bundle_dir(bundle, &new, &old)?;
    let _ = std::fs::remove_dir_all(&old);
    Ok(())
}

/// Persist the installed app record after both daemon and app replacements succeed.
pub fn write_record(staged: &StagedApp, home: &Path, version: &str) -> Result<(), CliError> {
    let executable = bundle_executable(staged.location());
    let record = record_path(home);
    if let Some(dir) = record.parent() {
        std::fs::create_dir_all(dir)?;
    }
    std::fs::write(
        record,
        format!(
            "path={}\nsha256={}\nversion={version}\n",
            executable.display(),
            sha256_file(&executable)?
        ),
    )?;
    Ok(())
}

/// Swap the new app in and record it.
#[cfg_attr(not(test), allow(dead_code))]
pub fn apply(staged: &StagedApp, home: &Path, version: &str) -> Result<(), CliError> {
    replace(staged)?;
    write_record(staged, home, version)
}
