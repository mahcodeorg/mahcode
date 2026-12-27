//! Unit tests for the macOS agent app bundle (Info.plist, change detection,
//! signing calls, launchd integration).

use std::path::{Path, PathBuf};

use super::*;
use crate::service::launchd::Launchd;
use crate::service::sync::{SyncInput, SyncMode, sync};
use crate::service::tests::{FakeRunner, ok};
use crate::service::{ServiceManager, ServicePaths};

fn signing(id: &str) -> SigningConfig {
    SigningConfig {
        identity: Some(id.to_string()),
        keychain: None,
    }
}

fn write_source(home: &Path, content: &str) -> PathBuf {
    let bin = home.join(".cargo/bin/mahcode");
    std::fs::create_dir_all(bin.parent().unwrap()).unwrap();
    std::fs::write(&bin, content).unwrap();
    bin
}

fn codesign_calls(runner: &FakeRunner) -> Vec<String> {
    runner
        .calls()
        .into_iter()
        .filter(|c| c.starts_with("codesign --force"))
        .collect()
}

#[test]
fn info_plist_declares_agent_identity_and_usage_strings() {
    let info = render_info_plist("1.2.3", "abc123", false);
    for needle in [
        "<key>CFBundleIdentifier</key>\n\t<string>dev.mahcode.agent</string>",
        "<key>CFBundleName</key>\n\t<string>mahcode Agent</string>",
        "<key>CFBundleDisplayName</key>\n\t<string>mahcode Agent</string>",
        "<key>CFBundleExecutable</key>\n\t<string>mahcode</string>",
        "<key>CFBundleVersion</key>\n\t<string>1.2.3</string>",
        "<key>LSUIElement</key>\n\t<true/>",
        "<key>LSBackgroundOnly</key>\n\t<true/>",
        "<key>NSAppleEventsUsageDescription</key>",
        "<key>NSAccessibilityUsageDescription</key>",
        "control apps when you ask them to",
        "<key>MahcodeSourceSHA256</key>\n\t<string>abc123</string>",
    ] {
        assert!(info.contains(needle), "missing {needle:?}");
    }
    assert!(!info.contains("CFBundleIconFile"));
    assert!(render_info_plist("1.2.3", "abc123", true).contains("<key>CFBundleIconFile</key>"));
    assert!(render_entitlements().contains("com.apple.security.automation.apple-events"));
}

#[test]
fn rebuild_only_when_inputs_change() {
    let info = "info";
    assert!(!needs_rebuild(
        Some(info),
        info,
        true,
        Some("id\n"),
        "id",
        true
    ));
    assert!(needs_rebuild(None, info, true, Some("id"), "id", true));
    assert!(needs_rebuild(
        Some("old"),
        info,
        true,
        Some("id"),
        "id",
        true
    ));
    assert!(needs_rebuild(
        Some(info),
        info,
        false,
        Some("id"),
        "id",
        true
    ));
    assert!(needs_rebuild(
        Some(info),
        info,
        true,
        Some("other"),
        "id",
        true
    ));
    assert!(needs_rebuild(Some(info), info, true, None, "id", true));
    assert!(needs_rebuild(
        Some(info),
        info,
        true,
        Some("id"),
        "id",
        false
    ));
}

#[test]
fn signature_summary_parses_codesign_output() {
    let signed = "Executable=/x/mahcode\nIdentifier=dev.mahcode.agent\nFormat=app bundle\n\
                  Authority=mahcode Local Signing\nSigned Time=…\n";
    assert_eq!(
        describe_signature(signed).as_deref(),
        Some("dev.mahcode.agent, signed by mahcode Local Signing")
    );
    let adhoc = "Identifier=dev.mahcode.agent\nSignature=adhoc\n";
    assert_eq!(
        describe_signature(adhoc).as_deref(),
        Some("dev.mahcode.agent, ad-hoc")
    );
    assert_eq!(describe_signature("code object is not signed at all"), None);
}

#[test]
fn signing_config_takes_first_non_empty_source() {
    let empty = |_: &str| Some(String::new());
    let local = |k: &str| match k {
        "MAHCODE_CODESIGN_IDENTITY" => Some("Local ID".to_string()),
        "MAHCODE_CODESIGN_KEYCHAIN" => Some("/kc".to_string()),
        _ => None,
    };
    let cfg = SigningConfig::resolve(&[&empty, &local]);
    assert_eq!(cfg.identity.as_deref(), Some("Local ID"));
    assert_eq!(cfg.keychain, Some(PathBuf::from("/kc")));
    assert_eq!(SigningConfig::resolve(&[&empty]).label(), "ad-hoc");
}

#[test]
fn prepare_copies_signs_and_skips_unchanged_binaries() {
    let home = tempfile::tempdir().unwrap();
    let source = write_source(home.path(), "v1");
    let paths = ServicePaths::new(home.path());
    let runner = FakeRunner::new(|_, _| ok(""));
    let agent = AgentBundle::new(&runner, paths.agent_bundle.clone(), vec![]);

    let first = agent
        .prepare(&source, &signing("mahcode Local Signing"))
        .unwrap();
    assert!(first.rebuilt);
    assert_eq!(
        first.executable,
        paths.agent_bundle.join("Contents/MacOS/mahcode")
    );
    assert_eq!(std::fs::read_to_string(&first.executable).unwrap(), "v1");
    let info = std::fs::read_to_string(paths.agent_bundle.join("Contents/Info.plist")).unwrap();
    assert!(info.contains(&sha256_file(&source).unwrap()));
    let signs = codesign_calls(&runner);
    assert_eq!(signs.len(), 1);
    assert!(signs[0].contains("--options runtime --timestamp=none"));
    assert!(signs[0].contains("-s mahcode Local Signing"));
    assert!(signs[0].ends_with("mahcode Agent.app.staging"));
    assert!(!paths.agent_bundle.with_extension("app.staging").exists());

    // Unchanged binary and no identity given: the recorded identity is reused, no re-sign.
    let second = agent.prepare(&source, &SigningConfig::default()).unwrap();
    assert!(!second.rebuilt);
    assert_eq!(second.identity.as_deref(), Some("mahcode Local Signing"));
    assert_eq!(codesign_calls(&runner).len(), 1);

    std::fs::write(&source, "v2").unwrap();
    let third = agent.prepare(&source, &SigningConfig::default()).unwrap();
    assert!(third.rebuilt);
    assert_eq!(std::fs::read_to_string(&third.executable).unwrap(), "v2");
    assert_eq!(codesign_calls(&runner).len(), 2);
    assert!(codesign_calls(&runner)[1].contains("-s mahcode Local Signing"));
}

#[test]
fn prepare_ad_hoc_signs_without_identity_and_unlocks_keychain_with_one() {
    let home = tempfile::tempdir().unwrap();
    let source = write_source(home.path(), "v1");
    let paths = ServicePaths::new(home.path());
    let runner = FakeRunner::new(|_, _| ok(""));
    let agent = AgentBundle::new(&runner, paths.agent_bundle.clone(), vec![]);
    let adhoc = agent.prepare(&source, &SigningConfig::default()).unwrap();
    assert!(adhoc.rebuilt && adhoc.identity.is_none());
    assert!(codesign_calls(&runner)[0].contains("-s - "));

    let kc_dir = home.path().join("signing");
    std::fs::create_dir_all(&kc_dir).unwrap();
    let kc = kc_dir.join("k.keychain-db");
    std::fs::write(&kc, "").unwrap();
    std::fs::write(kc_dir.join("kc-pass"), "pw\n").unwrap();
    let cfg = SigningConfig {
        identity: Some("ID".to_string()),
        keychain: Some(kc.clone()),
    };
    let signed = agent.prepare(&source, &cfg).unwrap();
    assert!(signed.rebuilt, "identity change must re-sign");
    let calls = runner.calls();
    assert!(
        calls
            .iter()
            .any(|c| c == &format!("security unlock-keychain -p pw {}", kc.display()))
    );
    assert!(codesign_calls(&runner)[1].contains(&format!("--keychain {}", kc.display())));
}

#[test]
fn icon_is_copied_when_available() {
    let home = tempfile::tempdir().unwrap();
    let source = write_source(home.path(), "v1");
    let icon = home.path().join("AppIcon.icns");
    let paths = ServicePaths::new(home.path());
    let runner = FakeRunner::new(|_, _| ok(""));
    let agent = AgentBundle::new(&runner, paths.agent_bundle.clone(), vec![icon.clone()]);
    agent.prepare(&source, &signing("ID")).unwrap();
    assert!(
        !paths
            .agent_bundle
            .join("Contents/Resources/AppIcon.icns")
            .exists()
    );
    std::fs::write(&icon, "icns").unwrap();
    assert!(agent.prepare(&source, &signing("ID")).unwrap().rebuilt);
    assert!(
        paths
            .agent_bundle
            .join("Contents/Resources/AppIcon.icns")
            .is_file()
    );
}

#[test]
fn launchd_runs_the_bundle_executable_and_refresh_tracks_the_installed_binary() {
    let home = tempfile::tempdir().unwrap();
    let source = write_source(home.path(), "v1");
    let paths = ServicePaths::new(home.path());
    let runner = FakeRunner::new(|_, _| ok(""));
    let agent = AgentBundle::new(&runner, paths.agent_bundle.clone(), vec![]);
    let launchctl = FakeRunner::new(|_, _| crate::service::tests::fail(113));
    let mgr = Launchd::new(&launchctl, 501, paths.plist.clone());
    let process =
        |k: &str| (k == "MAHCODE_CODESIGN_IDENTITY").then(|| "mahcode Local Signing".to_string());
    let input = SyncInput {
        paths: &paths,
        process_env: &process,
        local_env: vec![],
        current_exe: None,
        default_host: "127.0.0.1".to_string(),
        default_port: 4040,
        bundle: Some(&agent),
    };
    let out = sync(&mgr, &input, SyncMode::Install { binary: None }).unwrap();
    let exe = paths.agent_bundle.join("Contents/MacOS/mahcode");
    assert_eq!(out.spec.binary, exe);
    assert_eq!(out.spec.bundle_id.as_deref(), Some(AGENT_BUNDLE_ID));
    let plist = std::fs::read_to_string(&paths.plist).unwrap();
    assert_eq!(mgr.parse_binary(&plist), Some(exe.clone()));
    assert!(plist.contains(&format!(
        "<string>{}</string>\n\t\t<string>serve</string>",
        xml_escape(&exe.display().to_string())
    )));
    assert!(plist.contains(
        "<key>AssociatedBundleIdentifiers</key>\n\t<array>\n\t\t<string>dev.mahcode.agent</string>"
    ));

    // `server restart` after a rebuild: refresh re-copies from ~/.cargo/bin/mahcode.
    std::fs::write(&source, "v2").unwrap();
    let out = sync(&mgr, &input, SyncMode::Refresh).unwrap();
    assert!(out.bundle.as_ref().unwrap().rebuilt);
    assert!(!out.definition_changed);
    assert_eq!(std::fs::read_to_string(&exe).unwrap(), "v2");
}

#[test]
fn swap_bundle_dir_rolls_back_when_second_rename_fails() {
    let dir = tempfile::tempdir().unwrap();
    let target = dir.path().join("mahcode.app");
    let old = dir.path().join("mahcode.app.old");
    let missing_staging = dir.path().join("mahcode.app.staging");

    std::fs::create_dir_all(&target).unwrap();
    std::fs::write(target.join("marker"), "original").unwrap();

    let err = swap_bundle_dir(&target, &missing_staging, &old).unwrap_err();
    assert!(
        target.is_dir(),
        "original bundle must be restored after failure: {err}"
    );
    assert_eq!(
        std::fs::read_to_string(target.join("marker")).unwrap(),
        "original"
    );
    assert!(!old.exists(), "backup path should have been moved back");
}
