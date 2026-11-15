//! Unit tests for writing daemon.env + the service definition.

use std::path::{Path, PathBuf};

use super::*;
use crate::service::launchd::Launchd;
use crate::service::tests::{FakeRunner, fail};

fn install_binary(home: &Path) -> PathBuf {
    let bin = home.join(".cargo/bin/mahcode");
    std::fs::create_dir_all(bin.parent().unwrap()).unwrap();
    std::fs::write(&bin, "bin").unwrap();
    bin
}

fn input<'a>(
    paths: &'a ServicePaths,
    process: &'a dyn Fn(&str) -> Option<String>,
) -> SyncInput<'a> {
    SyncInput {
        paths,
        process_env: process,
        local_env: vec![
            (
                "MAHCODE_ALLOWED_ORIGINS".to_string(),
                "mahcode-app://app".to_string(),
            ),
            ("KUBE_CONTEXT".to_string(), "ignored".to_string()),
        ],
        current_exe: Some(PathBuf::from("/w/target/release/mahcode")),
        default_host: "127.0.0.1".to_string(),
        default_port: 4040,
        bundle: None,
    }
}

#[test]
fn install_writes_env_file_and_definition_idempotently() {
    let home = tempfile::tempdir().unwrap();
    let bin = install_binary(home.path());
    let paths = ServicePaths::new(home.path());
    let runner = FakeRunner::new(|_, _| fail(113));
    let mgr = Launchd::new(&runner, 501, paths.plist.clone());
    let process = |k: &str| (k == "PORT").then(|| "4141".to_string());
    let input = input(&paths, &process);

    let first = sync(&mgr, &input, SyncMode::Install { binary: None }).unwrap();
    assert!(first.definition_changed && first.env_written);
    assert_eq!(first.spec.binary, bin);
    assert_eq!(first.spec.port, 4141);
    let env = std::fs::read_to_string(&paths.env_file).unwrap();
    assert!(env.contains("MAHCODE_ALLOWED_ORIGINS=mahcode-app://app"));
    assert!(env.contains("PORT=4141"));
    assert!(!env.contains("KUBE_CONTEXT"));
    let plist = std::fs::read_to_string(&paths.plist).unwrap();
    assert!(plist.contains("<string>4141</string>"));
    assert!(paths.log_file(&[]).parent().unwrap().is_dir());

    let second = sync(&mgr, &input, SyncMode::Install { binary: None }).unwrap();
    assert!(!second.definition_changed && !second.env_written);
}

#[test]
fn refresh_keeps_recorded_binary_and_reads_daemon_env_only() {
    let home = tempfile::tempdir().unwrap();
    install_binary(home.path());
    let custom = home.path().join("custom-mahcode");
    std::fs::write(&custom, "bin").unwrap();
    let paths = ServicePaths::new(home.path());
    let runner = FakeRunner::new(|_, _| fail(113));
    let mgr = Launchd::new(&runner, 501, paths.plist.clone());
    let none = |_: &str| None;
    let input = input(&paths, &none);
    sync(
        &mgr,
        &input,
        SyncMode::Install {
            binary: Some(&custom),
        },
    )
    .unwrap();

    // Hand-edit daemon.env; refresh must pick it up without a process merge.
    std::fs::write(
        &paths.env_file,
        "HOST=0.0.0.0\nMAHCODE_TRUSTED_PROXIES=10.0.0.0/8\n",
    )
    .unwrap();
    let busy = |k: &str| (k == "HOST").then(|| "127.0.0.9".to_string());
    let input = super::SyncInput {
        process_env: &busy,
        ..input
    };
    let out = sync(&mgr, &input, SyncMode::Refresh).unwrap();
    assert!(out.definition_changed);
    assert!(!out.env_written);
    assert_eq!(out.spec.binary, std::fs::canonicalize(&custom).unwrap());
    assert_eq!(out.spec.host, "0.0.0.0");
    assert!(out.sources.is_empty());
}

#[test]
fn refresh_without_definition_installs() {
    let home = tempfile::tempdir().unwrap();
    install_binary(home.path());
    let paths = ServicePaths::new(home.path());
    let runner = FakeRunner::new(|_, _| fail(113));
    let mgr = Launchd::new(&runner, 501, paths.plist.clone());
    let none = |_: &str| None;
    let out = sync(&mgr, &input(&paths, &none), SyncMode::Refresh).unwrap();
    assert!(out.definition_changed && out.env_written);
    assert!(paths.plist.is_file());
}

#[test]
fn secret_like_keys_are_reported() {
    let home = tempfile::tempdir().unwrap();
    install_binary(home.path());
    let paths = ServicePaths::new(home.path());
    std::fs::create_dir_all(paths.env_file.parent().unwrap()).unwrap();
    std::fs::write(&paths.env_file, "OPENAI_API_KEY=sk-x\n").unwrap();
    let runner = FakeRunner::new(|_, _| fail(113));
    let mgr = Launchd::new(&runner, 501, paths.plist.clone());
    let none = |_: &str| None;
    let out = sync(
        &mgr,
        &input(&paths, &none),
        SyncMode::Install { binary: None },
    )
    .unwrap();
    assert_eq!(out.secret_like, vec!["OPENAI_API_KEY".to_string()]);
}

#[test]
fn install_refuses_build_dir_binary_without_installed_copy() {
    let home = tempfile::tempdir().unwrap();
    let paths = ServicePaths::new(home.path());
    let runner = FakeRunner::new(|_, _| fail(113));
    let mgr = Launchd::new(&runner, 501, paths.plist.clone());
    let none = |_: &str| None;
    assert!(
        sync(
            &mgr,
            &input(&paths, &none),
            SyncMode::Install { binary: None }
        )
        .is_err()
    );
}

#[test]
fn rotate_log_only_when_over_limit() {
    let dir = tempfile::tempdir().unwrap();
    let log = dir.path().join("daemon.log");
    assert!(!rotate_log(&log, 10).unwrap());
    std::fs::write(&log, "short").unwrap();
    assert!(!rotate_log(&log, 10).unwrap());
    std::fs::write(&log, "this is longer than ten bytes").unwrap();
    assert!(rotate_log(&log, 10).unwrap());
    assert!(!log.exists());
    assert!(dir.path().join("daemon.log.1").is_file());
}
