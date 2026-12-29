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
