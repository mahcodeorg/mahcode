//! Push wire types shared by the daemon and the relay (`/v1/push`), and the
//! limits both sides apply.
//!
//! The wire carries no body text: the relay writes the fixed sentence of the
//! `kind` itself, so the only free text a daemon can send is a short title.

use serde::{Deserialize, Serialize};

/// Longest title, in characters.
pub const MAX_TITLE_CHARS: usize = 80;
/// Devices in one request.
pub const MAX_DEVICES_PER_REQUEST: usize = 16;
/// Longest opaque session id (keeps the collapse id within 64 bytes).
pub const MAX_SESSION_ID_LEN: usize = 48;
/// Longest app id.
pub const MAX_APP_ID_LEN: usize = 128;
/// Title of a push that may not name the session.
pub const PLAIN_TITLE: &str = "mahcode";

/// Push service of a device.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PushPlatform {
    Apns,
    Fcm,
}

impl PushPlatform {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Apns => "apns",
            Self::Fcm => "fcm",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        match raw {
            "apns" => Some(Self::Apns),
            "fcm" => Some(Self::Fcm),
            _ => None,
        }
    }
}

/// APNs environment of a token (ignored by FCM).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PushEnvironment {
    Sandbox,
    Production,
}

impl PushEnvironment {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Sandbox => "sandbox",
            Self::Production => "production",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        match raw {
            "sandbox" => Some(Self::Sandbox),
            "production" => Some(Self::Production),
            _ => None,
        }
    }

    pub fn other(self) -> Self {
        match self {
            Self::Sandbox => Self::Production,
            Self::Production => Self::Sandbox,
        }
    }
}

/// Why a push is sent.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PushKind {
    TurnFinished,
    TurnFailed,
    NeedsInput,
    Permission,
    /// The "send a test" button: about no session.
    Test,
}

impl PushKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::TurnFinished => "turn_finished",
            Self::TurnFailed => "turn_failed",
            Self::NeedsInput => "needs_input",
            Self::Permission => "permission",
            Self::Test => "test",
        }
    }

    /// The fixed English text of the notification.
    pub fn body(self) -> &'static str {
        match self {
            Self::TurnFinished => "A session finished.",
            Self::TurnFailed => "A session stopped with an error.",
            Self::NeedsInput => "A session has a question for you.",
            Self::Permission => "A session asks for permission.",
            Self::Test => "This is a test notification.",
        }
    }
}

/// One device of a `POST /v1/push` request.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RelayPushDevice {
    pub id: String,
    pub platform: PushPlatform,
    pub token: String,
    pub app_id: String,
    pub environment: PushEnvironment,
    /// Made per device by the daemon: fixed, or the session title.
    pub title: String,
}

/// Body of `POST /v1/push`.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RelayPushRequest {
    pub kind: PushKind,
    pub session_id: String,
    pub devices: Vec<RelayPushDevice>,
}

/// Delivery outcome of one device.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PushStatus {
    Sent,
    /// The push service no longer knows the token: drop the device.
    InvalidToken,
    Unconfigured,
    Failed,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RelayPushResult {
    pub id: String,
    pub status: PushStatus,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    /// The environment that worked, when it is not the one sent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub environment: Option<PushEnvironment>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RelayPushResponse {
    pub results: Vec<RelayPushResult>,
}

/// Body of `GET /v1/push`: which push services the relay has keys for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RelayPushCapabilities {
    pub apns: bool,
    pub fcm: bool,
}

/// APNs tokens are hex (they go into the request path); FCM tokens are
/// URL-safe characters and colons.
pub fn valid_token(platform: PushPlatform, token: &str) -> bool {
    match platform {
        PushPlatform::Apns => {
            (32..=200).contains(&token.len()) && token.bytes().all(|b| b.is_ascii_hexdigit())
        }
        PushPlatform::Fcm => {
            (32..=4096).contains(&token.len())
                && token
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b':' | b'-' | b'_' | b'.'))
        }
    }
}

/// A device id goes into the relay's log.
pub fn valid_device_id(id: &str) -> bool {
    (1..=64).contains(&id.len())
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
}

pub fn valid_app_id(app_id: &str) -> bool {
    (1..=MAX_APP_ID_LEN).contains(&app_id.len())
        && app_id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_'))
}

pub fn valid_session_id(id: &str) -> bool {
    (1..=MAX_SESSION_ID_LEN).contains(&id.len())
        && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
}
