//! Application identity and derived storage/keychain namespaces.
//!
//! Default dev builds keep `mahcode-app` and `com.mahcode.app.server-token` so existing local
//! installs stay untouched. Enabling the `preview-id` feature or setting `MAHCODE_APP_ID` at
//! compile time switches to a separate identity (default preview: `dev.mahcode.native`,
//! `"mahcode Native"`).

use std::borrow::Cow;

pub const DEV_APP_ID: &str = "mahcode-app";
pub const DEV_DISPLAY_NAME: &str = "mahcode";
pub const DEV_KEYCHAIN_SERVICE: &str = "com.mahcode.app.server-token";

pub const PREVIEW_APP_ID: &str = "dev.mahcode.native";
pub const PREVIEW_DISPLAY_NAME: &str = "mahcode Native";

/// Active application id for this build.
pub const fn app_id() -> &'static str {
    match option_env!("MAHCODE_APP_ID") {
        Some(id) if !id.is_empty() => id,
        _ => {
            if cfg!(feature = "preview-id") {
                PREVIEW_APP_ID
            } else {
                DEV_APP_ID
            }
        }
    }
}

/// Human-readable application display name for this build.
pub const fn display_name() -> &'static str {
    match option_env!("MAHCODE_APP_NAME") {
        Some(name) if !name.is_empty() => name,
        _ => {
            if is_dev_id(app_id()) {
                DEV_DISPLAY_NAME
            } else {
                PREVIEW_DISPLAY_NAME
            }
        }
    }
}

const fn is_dev_id(id: &str) -> bool {
    let bytes = id.as_bytes();
    let dev = DEV_APP_ID.as_bytes();
    if bytes.len() != dev.len() {
        return false;
    }
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] != dev[i] {
            return false;
        }
        i += 1;
    }
    true
}

/// Derives the state subdirectory name from an application id.
pub fn state_dir_name_for(id: &str) -> &str {
    let trimmed = id.trim();
    if trimmed.is_empty() || trimmed == DEV_APP_ID {
        DEV_APP_ID
    } else {
        trimmed
    }
}

/// State subdirectory name for the active build.
pub fn state_dir_name() -> &'static str {
    state_dir_name_for(app_id())
}

/// Derives the system keychain service name from an application id.
pub fn keychain_service_for(id: &str) -> Cow<'static, str> {
    let trimmed = id.trim();
    if trimmed.is_empty() || trimmed == DEV_APP_ID {
        Cow::Borrowed(DEV_KEYCHAIN_SERVICE)
    } else {
        Cow::Owned(format!("{trimmed}.server-token"))
    }
}

/// System keychain service name for the active build.
pub fn keychain_service() -> Cow<'static, str> {
    keychain_service_for(app_id())
}
