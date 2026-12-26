use std::collections::HashMap;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;

use mahcode_core::release::asset_url;
use sha2::{Digest, Sha256};

use super::release::{Body, listed_sha};
use super::*;
use crate::service::{CmdOutput, Runner, platform_manager};

struct Files(HashMap<String, Vec<u8>>);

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

fn sha(bytes: &[u8]) -> String {
    Sha256::digest(bytes).iter().map(|b| format!("{b:02x}")).collect()
}

fn script(path: &Path, text: &str) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, format!("#!/bin/sh\necho {text}\n")).unwrap();
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755)).unwrap();
}

/// A `.tar.gz` holding `dir/name`, a script printing `text`.
fn archive(work: &Path, dir: &str, name: &str, text: &str) -> Vec<u8> {
    script(&work.join(dir).join(name), text);
    let out = work.join(format!("{dir}.tar.gz"));
    release::run_tool(
        "tar",
        &["-czf".as_ref(), out.as_os_str(), "-C".as_ref(), work.as_os_str(), dir.as_ref()],
    )
    .unwrap();
    std::fs::read(out).unwrap()
}

const TARGET: &str = "x86_64-unknown-linux-gnu";

fn published(work: &Path, with_app: bool) -> Files {
    let mut assets = vec![(
        format!("mahcode-2.0.0-{TARGET}.tar.gz"),
        archive(work, &format!("mahcode-2.0.0-{TARGET}"), "mahcode", "new-daemon"),
    )];
    if with_app {
        assets.push((
            format!("mahcode-gui-2.0.0-{TARGET}.tar.gz"),
            archive(work, &format!("mahcode-gui-2.0.0-{TARGET}"), "mahcode-gui", "new-app"),
        ));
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

fn install(home: &Path) -> std::path::PathBuf {
    let exe = home.join(".local/bin/mahcode");
    script(&exe, "old-daemon");
    let gui = home.join(".local/bin/mahcode-gui");
    script(&gui, "old-app");
    let record = home.join(".local/share/mahcode/app-install");
    std::fs::create_dir_all(record.parent().unwrap()).unwrap();
    std::fs::write(
        record,
        format!(
            "path={}\nsha256={}\nversion=1.0.0\n",
            gui.display(),
            sha(&std::fs::read(&gui).unwrap())
        ),
    )
    .unwrap();
    exe
}

async fn run(home: &Path, files: &Files) -> Result<(), CliError> {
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

fn read(path: &Path) -> String {
    std::fs::read_to_string(path).unwrap()
}

#[tokio::test]
async fn replaces_daemon_and_app_together_and_cleans_up() {
    let work = tempfile::tempdir().unwrap();
    let home = work.path().join("home");
    let exe = install(&home);
    let files = published(&work.path().join("assets"), true);

    run(&home, &files).await.unwrap();

    let gui = home.join(".local/bin/mahcode-gui");
    assert!(read(&exe).contains("new-daemon"));
    assert!(read(&gui).contains("new-app"));
    assert_eq!(app::installed(&home).unwrap().unwrap().version, "2.0.0");
    let left = std::fs::read_dir(home.join(".local/bin")).unwrap().count();
    assert_eq!(left, 2, "no staging files are left");
}

#[tokio::test]
async fn a_release_without_an_app_keeps_the_installed_one() {
    let work = tempfile::tempdir().unwrap();
    let home = work.path().join("home");
    let exe = install(&home);
    run(&home, &published(&work.path().join("assets"), false))
        .await
        .unwrap();
    assert!(read(&exe).contains("new-daemon"));
    assert!(read(&home.join(".local/bin/mahcode-gui")).contains("old-app"));
}

#[tokio::test]
async fn an_app_that_was_replaced_by_hand_is_not_ours() {
    let work = tempfile::tempdir().unwrap();
    let home = work.path().join("home");
    install(&home);
    script(&home.join(".local/bin/mahcode-gui"), "built-from-source");
    assert_eq!(app::installed(&home).unwrap(), None);
    run(&home, &published(&work.path().join("assets"), true))
        .await
        .unwrap();
    assert!(read(&home.join(".local/bin/mahcode-gui")).contains("built-from-source"));
}

#[tokio::test]
async fn a_bad_checksum_changes_nothing() {
    let work = tempfile::tempdir().unwrap();
    let home = work.path().join("home");
    let exe = install(&home);
    let mut files = published(&work.path().join("assets"), true);
    let url = asset_url("v2.0.0", &format!("mahcode-gui-2.0.0-{TARGET}.tar.gz"));
    files.0.insert(url, b"tampered".to_vec());

    let error = run(&home, &files).await.unwrap_err();

    assert!(error.to_string().contains("checksum mismatch"), "{error}");
    assert!(read(&exe).contains("old-daemon"));
    assert_eq!(std::fs::read_dir(home.join(".local/bin")).unwrap().count(), 2);
}

#[tokio::test]
async fn the_hand_attached_dmg_is_never_picked() {
    let work = tempfile::tempdir().unwrap();
    let home = work.path().join("home");
    let exe = install(&home);
    let mut files = published(&work.path().join("assets"), false);
    // Attached to the release by hand: not listed in SHA256SUMS.
    files
        .0
        .insert(asset_url("v2.0.0", "mahcode-2.0.0-arm64.dmg"), b"dmg".to_vec());
    run(&home, &files).await.unwrap();
    assert!(read(&exe).contains("new-daemon"));
    assert!(read(&home.join(".local/bin/mahcode-gui")).contains("old-app"));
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
        executable: bundle.join("Contents/MacOS/mahcode"),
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

struct Active;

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
