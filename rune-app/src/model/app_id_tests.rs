use super::app_id::{
    DEV_APP_ID, DEV_DISPLAY_NAME, DEV_KEYCHAIN_SERVICE, FINAL_APP_ID, PREVIEW_APP_ID,
    PREVIEW_DISPLAY_NAME, app_id, display_name, keychain_service, keychain_service_for,
    state_dir_name, state_dir_name_for,
};

#[test]
fn dev_id_preserves_existing_state_and_keychain_names() {
    assert_eq!(state_dir_name_for(DEV_APP_ID), "mahcode-app");
    assert_eq!(state_dir_name_for(""), "mahcode-app");
    assert_eq!(keychain_service_for(DEV_APP_ID), DEV_KEYCHAIN_SERVICE);
    assert_eq!(keychain_service_for(""), DEV_KEYCHAIN_SERVICE);
}

#[test]
fn final_id_keeps_the_state_and_tokens_of_existing_installs() {
    assert_eq!(state_dir_name_for(FINAL_APP_ID), "mahcode-app");
    assert_eq!(keychain_service_for(FINAL_APP_ID), DEV_KEYCHAIN_SERVICE);
}

#[test]
fn preview_id_derives_isolated_state_and_keychain_names() {
    assert_eq!(state_dir_name_for(PREVIEW_APP_ID), "dev.mahcode.native");
    assert_eq!(
        keychain_service_for(PREVIEW_APP_ID),
        "dev.mahcode.native.server-token"
    );
    assert_eq!(state_dir_name_for("  dev.custom.app  "), "dev.custom.app");
    assert_eq!(
        keychain_service_for("  dev.custom.app  "),
        "dev.custom.app.server-token"
    );
}

#[test]
fn active_build_identity_matches_feature_or_env() {
    if cfg!(feature = "preview-id") && option_env!("MAHCODE_APP_ID").is_none() {
        assert_eq!(app_id(), PREVIEW_APP_ID);
        assert_eq!(display_name(), PREVIEW_DISPLAY_NAME);
        assert_eq!(state_dir_name(), "dev.mahcode.native");
        assert_eq!(keychain_service(), "dev.mahcode.native.server-token");
    } else if option_env!("MAHCODE_APP_ID").is_none() {
        assert_eq!(app_id(), DEV_APP_ID);
        assert_eq!(display_name(), DEV_DISPLAY_NAME);
        assert_eq!(state_dir_name(), "mahcode-app");
        assert_eq!(keychain_service(), DEV_KEYCHAIN_SERVICE);
    }
}

// The files and the script that package the app must not drift from the constants above.

const CARGO_TOML: &str = include_str!("../../Cargo.toml");
const ANDROID_MANIFEST: &str = include_str!("../../AndroidManifest.xml");

/// The `key = "value"` of one `[table]` of the app's `Cargo.toml`.
fn metadata_value(table: &str, key: &str) -> &'static str {
    CARGO_TOML
        .lines()
        .skip_while(|line| *line != format!("[{table}]"))
        .skip(1)
        .take_while(|line| !line.starts_with('['))
        .find_map(|line| line.strip_prefix(&format!("{key} = \"")))
        .and_then(|rest| rest.strip_suffix('"'))
        .unwrap_or_else(|| panic!("[{table}] has no {key}"))
}

#[test]
fn bundle_metadata_carries_the_preview_identity() {
    let table = "package.metadata.rune.bundle";
    assert_eq!(metadata_value(table, "id"), PREVIEW_APP_ID);
    assert_eq!(metadata_value(table, "name"), PREVIEW_DISPLAY_NAME);
}

#[test]
fn android_manifest_carries_the_preview_identity() {
    for needle in [
        format!("package=\"{PREVIEW_APP_ID}\""),
        format!("android:label=\"{PREVIEW_DISPLAY_NAME}\""),
        format!("android:authorities=\"{PREVIEW_APP_ID}.rune.clipboard\""),
        format!("android:authorities=\"{PREVIEW_APP_ID}.rune.share\""),
    ] {
        assert!(ANDROID_MANIFEST.contains(&needle), "missing {needle}");
    }
}

#[cfg(unix)]
#[test]
fn build_script_takes_both_identities_from_this_module() {
    let script = concat!(env!("CARGO_MANIFEST_DIR"), "/../scripts/rune-app-build.sh");
    for (flag, id, name) in [
        ("--preview", PREVIEW_APP_ID, PREVIEW_DISPLAY_NAME),
        ("--final", FINAL_APP_ID, DEV_DISPLAY_NAME),
    ] {
        let output = std::process::Command::new("bash")
            .args([script, "identity", flag])
            .output()
            .expect("run the build script");
        assert!(output.status.success(), "{flag}: {output:?}");
        let printed = String::from_utf8_lossy(&output.stdout);
        let expected = format!(
            "id={id}\nname={name}\nversion={}\n",
            env!("CARGO_PKG_VERSION")
        );
        assert!(printed.starts_with(&expected), "{flag}: {printed}");
    }
}
