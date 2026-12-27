//! The unit a Linux package ships: used while the user has none of their own,
//! never written and never deleted.

use std::path::Path;

use super::sync::{SyncInput, SyncMode, sync};
use super::systemd::Systemd;
use super::tests::{FakeRunner, ok};
use super::{ServiceManager, ServicePaths, ServiceState, env_address};

const SHIPPED: &str = include_str!("../../../../packaging/linux/mahcode.service");

struct Home {
    dir: tempfile::TempDir,
    paths: ServicePaths,
    packaged: std::path::PathBuf,
}

fn home() -> Home {
    let dir = tempfile::tempdir().unwrap();
    let paths = ServicePaths::new(&dir.path().join("home"));
    let packaged = dir.path().join("usr/mahcode.service");
    std::fs::create_dir_all(packaged.parent().unwrap()).unwrap();
    std::fs::write(&packaged, SHIPPED).unwrap();
    Home { dir, paths, packaged }
}

fn manager<'a>(home: &Home, runner: &'a FakeRunner) -> Systemd<'a> {
    Systemd::new(runner, home.paths.unit.clone(), home.paths.env_file.clone())
        .with_packaged(Some(home.packaged.clone()))
}

fn input<'a>(home: &'a Home, process_env: &'a dyn Fn(&str) -> Option<String>) -> SyncInput<'a> {
    SyncInput {
        paths: &home.paths,
        process_env,
        local_env: Vec::new(),
        current_exe: Some("/usr/bin/mahcode".into()),
        default_host: "127.0.0.1".into(),
        default_port: 4040,
        bundle: None,
    }
}

#[test]
fn shipped_unit_is_started_by_name_and_never_rewritten() {
    let home = home();
    let runner = FakeRunner::new(|_, _| ok(""));
    let mgr = manager(&home, &runner);
    assert!(mgr.is_packaged());
    assert_eq!(mgr.definition_path(), home.packaged);
    assert_eq!(mgr.parse_binary(SHIPPED), Some("/usr/bin/mahcode".into()));

    let port = |key: &str| (key == "PORT").then(|| "5050".to_string());
    let outcome = sync(&mgr, &input(&home, &port), SyncMode::Refresh).unwrap();
    assert!(!outcome.definition_changed);
    assert!(outcome.env_written);
    assert_eq!(outcome.spec.binary, Path::new("/usr/bin/mahcode"));
    assert_eq!(env_address(&home.paths), ("127.0.0.1".to_string(), 5050));
    assert!(!home.paths.unit.exists());
    assert_eq!(std::fs::read_to_string(&home.packaged).unwrap(), SHIPPED);

    mgr.start(outcome.definition_changed).unwrap();
    mgr.remove().unwrap();
    assert!(home.packaged.is_file());
    let calls = runner.calls.lock().unwrap().join("\n");
    assert!(calls.contains("systemctl --user start mahcode.service"), "{calls}");
    assert!(calls.contains("systemctl --user disable --now mahcode.service"), "{calls}");
}

#[test]
fn another_binary_cannot_be_put_into_the_packaged_unit() {
    let home = home();
    let runner = FakeRunner::new(|_, _| ok(""));
    let none = |_: &str| None;
    let binary = home.dir.path().join("other");
    let mode = SyncMode::Install { binary: Some(&binary) };
    let err = sync(&manager(&home, &runner), &input(&home, &none), mode).unwrap_err();
    assert!(err.to_string().contains("--binary"), "{err}");
}

#[test]
fn a_user_unit_takes_precedence() {
    let home = home();
    std::fs::create_dir_all(home.paths.unit.parent().unwrap()).unwrap();
    std::fs::write(&home.paths.unit, "[Service]\nExecStart=/home/u/.local/bin/mahcode serve\n")
        .unwrap();
    let runner = FakeRunner::new(|_, _| ok(""));
    let mgr = manager(&home, &runner);
    assert!(!mgr.is_packaged());
    assert_eq!(mgr.definition_path(), home.paths.unit);
}

#[test]
fn without_a_unit_at_all_nothing_is_installed() {
    let home = home();
    std::fs::remove_file(&home.packaged).unwrap();
    let runner = FakeRunner::new(|_, _| ok(""));
    let status = manager(&home, &runner).status().unwrap();
    assert_eq!(status.state, ServiceState::NotInstalled);
}
