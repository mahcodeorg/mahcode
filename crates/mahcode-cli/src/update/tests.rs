#[cfg(unix)]
use std::collections::HashMap;
#[cfg(unix)]
use std::os::unix::fs::PermissionsExt;
use std::path::Path;

#[cfg(unix)]
use mahcode_core::release::asset_url;
#[cfg(unix)]
use sha2::{Digest, Sha256};

#[cfg(unix)]
use super::release::Body;
use super::release::listed_sha;
use super::*;
#[cfg(target_os = "linux")]
use crate::service::{CmdOutput, Runner, platform_manager};

// `mahcode update` refuses to run on Windows (updates go through the PowerShell
// installer). The staging/apply tests below execute fake `#!/bin/sh` scripts,
// so keep them Unix-only along with their helpers.
#[cfg(unix)]
mod unix_replace {
    use super::*;

    pub(super) struct Files(pub(super) HashMap<String, Vec<u8>>);

    impl Fetcher for Files {
        fn get<'a>(&'a self, url: &'a str) -> Body<'a> {
            Box::pin(async move {
                self.0
                    .get(url)
                    .cloned()
                    .ok_or_else(|| CliError::Daemon(format!("404 {url}")))
            })
        }
    }

    pub(super) fn sha(bytes: &[u8]) -> String {
        Sha256::digest(bytes).iter().map(|b| format!("{b:02x}")).collect()
    }

    pub(super) fn script(path: &Path, text: &str) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, format!("#!/bin/sh\necho {text}\n")).unwrap();
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755)).unwrap();
    }

    /// A `.tar.gz` holding `dir/name`, a script printing `text`.
    pub(super) fn archive(work: &Path, dir: &str, name: &str, text: &str) -> Vec<u8> {
        script(&work.join(dir).join(name), text);
        let out = work.join(format!("{dir}.tar.gz"));
        release::run_tool(
            "tar",
            &["-czf".as_ref(), out.as_os_str(), "-C".as_ref(), work.as_os_str(), dir.as_ref()],
        )
        .unwrap();
        std::fs::read(out).unwrap()
    }

    pub(super) const TARGET: &str = if cfg!(target_os = "macos") {
        "aarch64-apple-darwin"
    } else {
        "x86_64-unknown-linux-gnu"
    };

    #[cfg(target_os = "macos")]
    fn app_asset() -> String {
        format!("mahcode-app-2.0.0-{TARGET}.zip")
    }

    #[cfg(not(target_os = "macos"))]
    fn app_asset() -> String {
        format!("mahcode-gui-2.0.0-{TARGET}.tar.gz")
    }

    /// The Linux archive as releases lay it out: the program and its icon.
    #[cfg(not(target_os = "macos"))]
    fn zipped_app(work: &Path) -> Vec<u8> {
        let dir = format!("mahcode-gui-2.0.0-{TARGET}");
        std::fs::create_dir_all(work.join(&dir)).unwrap();
        std::fs::write(work.join(&dir).join("mahcode.png"), b"new-icon").unwrap();
        archive(work, &dir, "mahcode-gui", "new-app")
    }

    /// An ad-hoc signed `mahcode.app` in `dir` whose program is `program`.
    #[cfg(target_os = "macos")]
    pub(super) fn bundle(dir: &Path, program: &str, text: &str) -> std::path::PathBuf {
        let app = dir.join("mahcode.app");
        script(&app.join("Contents/MacOS").join(program), text);
        std::fs::write(
            app.join("Contents/Info.plist"),
            format!(
                "<?xml version=\"1.0\" encoding=\"UTF-8\"?><plist version=\"1.0\"><dict>\
                 <key>CFBundleExecutable</key><string>{program}</string>\
                 <key>CFBundleIdentifier</key><string>dev.mahcode.test</string></dict></plist>"
            ),
        )
        .unwrap();
        release::run_tool(
            "codesign",
            &["--force".as_ref(), "--sign".as_ref(), "-".as_ref(), app.as_os_str()],
        )
        .unwrap();
        app
    }

    #[cfg(target_os = "macos")]
    fn zipped_app(work: &Path) -> Vec<u8> {
        let app = bundle(&work.join("new"), "mahcode-app", "new-app");
        let out = work.join(app_asset());
        release::run_tool(
            "ditto",
            &[
                "-c".as_ref(),
                "-k".as_ref(),
                "--keepParent".as_ref(),
                app.as_os_str(),
                out.as_os_str(),
            ],
        )
        .unwrap();
        std::fs::read(out).unwrap()
    }

    pub(super) fn published(work: &Path, with_app: bool) -> Files {
        let mut assets = vec![(
            format!("mahcode-2.0.0-{TARGET}.tar.gz"),
            archive(work, &format!("mahcode-2.0.0-{TARGET}"), "mahcode", "new-daemon"),
        )];
        if with_app {
            assets.push((app_asset(), zipped_app(work)));
        }
        let sums: String = assets
            .iter()
            .map(|(name, body)| format!("{}  {name}\n", sha(body)))
            .collect();
        assets.push(("SHA256SUMS".into(), sums.into_bytes()));
        Files(
            assets
                .into_iter()
                .map(|(name, body)| (asset_url("v2.0.0", &name), body))
                .collect(),
        )
    }

    pub(super) fn install(home: &Path) -> std::path::PathBuf {
        let exe = home.join(".local/bin/mahcode");
        script(&exe, "old-daemon");
        exe
    }

    /// The app as releases up to 1.12 installed it, with its record.
    #[cfg(target_os = "macos")]
    pub(super) fn install_app(home: &Path, version: &str) -> std::path::PathBuf {
        let app = bundle(&home.join("Applications"), "mahcode", "old-app");
        let program = app.join("Contents/MacOS/mahcode");
        let record = home.join(".local/share/mahcode/app-install");
        std::fs::create_dir_all(record.parent().unwrap()).unwrap();
        std::fs::write(
            record,
            format!(
                "path={}\nsha256={}\nversion={version}\n",
                program.display(),
                sha(&std::fs::read(&program).unwrap())
            ),
        )
        .unwrap();
        app
    }

    pub(super) async fn run(home: &Path, files: &Files) -> Result<(), CliError> {
        let exe = home.join(".local/bin/mahcode");
        let plan = Plan {
            current: "1.0.0",
            exe: &exe,
            home,
            target: TARGET,
        };
        let release = Release { tag: "v2.0.0".into() };
        let app = app::installed(home)?;
        let staged = stage(files, &plan, &release, app.as_ref()).await?;
        apply(&staged, &plan, &release)
    }

    pub(super) fn read(path: &Path) -> String {
        std::fs::read_to_string(path).unwrap()
    }
}

#[cfg(unix)]
use unix_replace::{TARGET, install, published, read, run};
#[cfg(any(target_os = "macos", target_os = "linux"))]
use unix_replace::script;
#[cfg(target_os = "macos")]
use unix_replace::install_app;

#[cfg(unix)]
#[tokio::test]
async fn replaces_the_daemon_and_cleans_up() {
    let work = tempfile::tempdir().unwrap();
    let home = work.path().join("home");
    let exe = install(&home);
    run(&home, &published(&work.path().join("assets"), true))
        .await
        .unwrap();
    assert!(read(&exe).contains("new-daemon"));
    let left = std::fs::read_dir(home.join(".local/bin")).unwrap().count();
    assert_eq!(left, 1, "no staging files are left");
}

#[cfg(target_os = "macos")]
#[tokio::test]
async fn replaces_the_app_and_records_its_new_program() {
    let work = tempfile::tempdir().unwrap();
    let home = work.path().join("home");
    let exe = install(&home);
    let app_dir = install_app(&home, "1.0.0");

    run(&home, &published(&work.path().join("assets"), true))
        .await
        .unwrap();

    assert!(read(&exe).contains("new-daemon"));
    let ours = app::installed(&home).unwrap().unwrap();
    assert_eq!(ours.executable, app_dir.join("Contents/MacOS/mahcode-app"));
    assert_eq!(ours.version, "2.0.0");
    assert!(read(&ours.executable).contains("new-app"));
}

#[cfg(target_os = "macos")]
#[tokio::test]
async fn an_app_that_was_replaced_by_hand_is_not_ours() {
    let work = tempfile::tempdir().unwrap();
    let home = work.path().join("home");
    install(&home);
    let program = install_app(&home, "1.0.0").join("Contents/MacOS/mahcode");
    script(&program, "built-from-source");
    assert_eq!(app::installed(&home).unwrap(), None);
    run(&home, &published(&work.path().join("assets"), true))
        .await
        .unwrap();
    assert!(read(&program).contains("built-from-source"));
}

#[cfg(unix)]
#[tokio::test]
async fn a_bad_checksum_changes_nothing() {
    let work = tempfile::tempdir().unwrap();
    let home = work.path().join("home");
    let exe = install(&home);
    let mut files = published(&work.path().join("assets"), true);
    let url = asset_url("v2.0.0", &format!("mahcode-2.0.0-{TARGET}.tar.gz"));
    files.0.insert(url, b"tampered".to_vec());

    let error = run(&home, &files).await.unwrap_err();

    assert!(error.to_string().contains("checksum mismatch"), "{error}");
    assert!(read(&exe).contains("old-daemon"));
    assert_eq!(std::fs::read_dir(home.join(".local/bin")).unwrap().count(), 1);
}

#[cfg(target_os = "macos")]
#[tokio::test]
async fn a_release_without_an_app_keeps_the_installed_one_and_ignores_a_dmg() {
    let work = tempfile::tempdir().unwrap();
    let home = work.path().join("home");
    let exe = install(&home);
    let program = install_app(&home, "1.0.0").join("Contents/MacOS/mahcode");
    let mut files = published(&work.path().join("assets"), false);
    // Attached to the release by hand: not listed in SHA256SUMS.
    files
        .0
        .insert(asset_url("v2.0.0", "mahcode-2.0.0-arm64.dmg"), b"dmg".to_vec());
    run(&home, &files).await.unwrap();
    assert!(read(&exe).contains("new-daemon"));
    assert!(read(&program).contains("old-app"));
}

#[test]
fn an_app_from_the_dmg_is_reported_not_replaced() {
    let work = tempfile::tempdir().unwrap();
    let bundle = work.path().join("Applications/mahcode.app");
    let places = [bundle.clone()];
    assert_eq!(app::unmanaged(&places, None), None);
    std::fs::create_dir_all(&bundle).unwrap();
    assert_eq!(app::unmanaged(&places, None), Some(bundle.clone()));
    let ours = InstalledApp {
        executable: bundle.join("Contents/MacOS/mahcode-app"),
        version: "1.0.0".into(),
    };
    assert_eq!(app::unmanaged(&places, Some(&ours)), None);
    let notice = app::unmanaged_notice(&bundle, true);
    assert!(notice.contains("DMG") && notice.contains("TestFlight"), "{notice}");
}

#[test]
fn checksum_listing_matches_the_exact_name() {
    let sums = "aa  mahcode-1.tar.gz\nbb *./mahcode-gui-1.tar.gz\n";
    assert_eq!(listed_sha(sums, "mahcode-1.tar.gz"), Some("aa"));
    assert_eq!(listed_sha(sums, "mahcode-gui-1.tar.gz"), Some("bb"));
    assert_eq!(listed_sha(sums, "1.tar.gz"), None);
}

#[cfg(target_os = "linux")]
struct Active;

#[cfg(target_os = "linux")]
impl Runner for Active {
    fn run(&self, _program: &str, args: &[&str]) -> std::io::Result<CmdOutput> {
        let stdout = if args.contains(&"show") {
            "LoadState=loaded\nActiveState=active\nSubState=running\nMainPID=42\n".to_string()
        } else {
            String::new()
        };
        Ok(CmdOutput {
            code: 0,
            stdout,
            stderr: String::new(),
        })
    }
}

#[cfg(target_os = "linux")]
#[test]
fn only_a_service_running_this_binary_is_restarted() {
    let work = tempfile::tempdir().unwrap();
    let home = std::fs::canonicalize(work.path()).unwrap();
    let exe = home.join(".local/bin/mahcode");
    let other = home.join(".cargo/bin/mahcode");
    script(&exe, "a");
    script(&other, "b");
    let paths = ServicePaths::new(&home);
    std::fs::create_dir_all(paths.unit.parent().unwrap()).unwrap();
    let manager = platform_manager(&paths, &Active).unwrap();
    let unit = |binary: &Path| {
        format!("ExecStart={} serve --port 5050 --host 127.0.0.1\n", binary.display())
    };

    std::fs::write(&paths.unit, unit(&other)).unwrap();
    assert_eq!(service::running_with(manager.as_ref(), &paths, &exe).unwrap(), None);

    std::fs::write(&paths.unit, unit(&exe)).unwrap();
    let running = service::running_with(manager.as_ref(), &paths, &exe)
        .unwrap()
        .unwrap();
    assert_eq!((running.port, running.pid), (5050, Some(42)));
}

#[cfg(target_os = "macos")]
#[tokio::test]
async fn stage_never_downgrades_newer_installed_app() {
    let work = tempfile::tempdir().unwrap();
    let home = work.path().join("home");
    let exe = install(&home);
    install_app(&home, "3.0.0");
    let files = published(&work.path().join("assets"), true);
    let plan = Plan {
        current: "1.0.0",
        exe: &exe,
        home: &home,
        target: TARGET,
    };
    let release = Release { tag: "v2.0.0".into() };
    let newer_app = app::installed(&home).unwrap();
    let staged = stage(&files, &plan, &release, newer_app.as_ref())
        .await
        .unwrap();
    assert!(staged.binary.is_some(), "older daemon should still stage");
    assert!(staged.app.is_none(), "newer app must not be downgraded");
}

#[cfg(target_os = "macos")]
#[tokio::test]
async fn apply_rolls_back_daemon_when_app_replace_fails() {
    let work = tempfile::tempdir().unwrap();
    let home = work.path().join("home");
    let exe = install(&home);
    install_app(&home, "1.0.0");
    let files = published(&work.path().join("assets"), true);
    let plan = Plan {
        current: "1.0.0",
        exe: &exe,
        home: &home,
        target: TARGET,
    };
    let release = Release { tag: "v2.0.0".into() };
    let installed_app = app::installed(&home).unwrap();
    let staged = stage(&files, &plan, &release, installed_app.as_ref())
        .await
        .unwrap();

    // Remove the staged app source to force app::replace() to fail.
    std::fs::remove_dir_all(staged.dir.join("app")).unwrap();
    assert!(staged.app.is_some());

    let err = apply(&staged, &plan, &release).unwrap_err();
    assert!(!err.to_string().is_empty());
    assert!(
        read(&exe).contains("old-daemon"),
        "daemon binary must be rolled back when app replacement fails"
    );
    assert_eq!(
        app::installed(&home).unwrap().unwrap().version,
        "1.0.0",
        "app-install record must not advance on failure"
    );
}

#[cfg(target_os = "linux")]
#[path = "tests_linux_app.rs"]
mod linux_app;

struct FlakyStatusManager {
    calls: std::sync::atomic::AtomicUsize,
}

impl crate::service::ServiceManager for FlakyStatusManager {
    fn label(&self) -> String {
        "flaky".into()
    }
    fn definition_path(&self) -> &Path {
        Path::new("/tmp/flaky")
    }
    fn render(&self, _spec: &crate::service::ServiceSpec) -> String {
        String::new()
    }
    fn parse_binary(&self, _definition: &str) -> Option<PathBuf> {
        None
    }
    fn status(&self) -> Result<crate::service::ServiceStatus, CliError> {
        let n = self.calls.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        if n == 0 {
            return Err(CliError::Daemon("transient systemctl error".into()));
        }
        Ok(crate::service::ServiceStatus {
            state: crate::service::ServiceState::Running,
            pid: Some(99),
            detail: None,
        })
    }
    fn reload(&self, _changed: bool) -> Result<(), CliError> {
        Ok(())
    }
    fn start(&self, _changed: bool) -> Result<(), CliError> {
        Ok(())
    }
    fn restart(&self, _changed: bool) -> Result<(), CliError> {
        Ok(())
    }
    fn stop(&self) -> Result<(), CliError> {
        Ok(())
    }
    fn remove(&self) -> Result<(), CliError> {
        Ok(())
    }
    fn log_command(&self, _log_file: &Path, _lines: usize, _follow: bool) -> (String, Vec<String>) {
        ("true".into(), vec![])
    }
}

#[tokio::test]
async fn wait_for_restart_ignores_transient_status_errors() {
    let mgr = FlakyStatusManager {
        calls: std::sync::atomic::AtomicUsize::new(0),
    };
    service::wait_for_restart(&mgr, Some(42), std::time::Duration::from_secs(2), || async {
        Ok(true)
    })
    .await
    .expect("transient status error should be tolerated until service recovers");
    assert!(
        mgr.calls.load(std::sync::atomic::Ordering::SeqCst) >= 2,
        "status should have been polled again after the transient error"
    );
}

#[test]
fn package_installs_are_left_to_their_package_manager() {
    use mahcode_core::release::{InstallKind, PackageFormat};

    // On Windows `update` leaves a release install alone too.
    assert_eq!(super::refusal(InstallKind::Release).is_none(), !cfg!(windows));
    for (format, command) in [
        (PackageFormat::Deb, "sudo apt install"),
        (PackageFormat::Rpm, "sudo dnf install"),
        (PackageFormat::Arch, "sudo pacman -U"),
        (PackageFormat::Aur, "yay -S mahcode-bin"),
    ] {
        let why = super::refusal(InstallKind::Package(format)).unwrap();
        assert!(why.contains("leaves it alone"), "{why}");
        assert!(why.contains(command), "{why}");
        assert_eq!(why.contains("releases/latest"), format != PackageFormat::Aur, "{why}");
    }
}
