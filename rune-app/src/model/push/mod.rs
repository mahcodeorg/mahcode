//! Push notifications: what this device remembers per server, what the system
//! side must do ([`PushNative`]), and the pure rules around both. The daemon
//! sends through its relay; see `docs/guides/relay.md`.

pub mod api;
pub mod controller;
pub mod worker;

use std::collections::BTreeMap;
use std::fmt;
use std::path::Path;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::servers::Server;

pub const OLD_SERVER_MESSAGE: &str = "This server is too old for notifications.";
/// How many trailing characters of a token the daemon shows.
pub const TOKEN_SUFFIX_LENGTH: usize = 6;
pub const PUSH_FILE: &str = "push.json";

const NIL_ID: &str = "00000000-0000-0000-0000-000000000000";
const MAX_FIELD: usize = 128;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PushKind {
    TurnFinished,
    NeedsInput,
    Permission,
}

pub const PUSH_KINDS: [PushKind; 3] = [
    PushKind::TurnFinished,
    PushKind::NeedsInput,
    PushKind::Permission,
];

/// What the system says about notifications of this app.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PushPermission {
    #[default]
    Prompt,
    Granted,
    Denied,
}

/// What this build can do, and how the daemon should name it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PushInfo {
    /// The build is signed for push.
    pub configured: bool,
    /// `production` or `sandbox`.
    pub environment: String,
    /// The bundle id, which is the APNs topic.
    pub app_id: String,
    pub device_name: String,
}

/// The system side. Calls may block and are made off the UI thread.
pub trait PushNative: Send + Sync {
    /// Sits in a Mac (texts say "Mac"), else a phone.
    fn is_mac(&self) -> bool;
    fn info(&self) -> PushInfo;
    /// Never asks.
    fn permission(&self) -> PushPermission;
    /// Shows the system's question.
    fn request_permission(&self) -> PushPermission;
    /// Asks for a device token; it arrives later.
    fn register(&self);
    fn unregister(&self);
    /// The session the person looks at right now: no banner for it.
    fn set_open_session(&self, session_id: Option<&str>);
}

/// How this device's row is told apart from others when its id is not known.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RowMatch {
    pub app_id: String,
    pub token_suffix: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ServerPrefs {
    pub enabled: bool,
    pub kinds: Vec<PushKind>,
    pub include_title: bool,
    /// Device row on that daemon, once registered.
    pub device_id: Option<String>,
    /// A registration was sent and its answer never came: the row may exist.
    pub unanswered: Option<RowMatch>,
    /// What the daemon calls itself on the relay: how a tap finds a server added by address.
    pub machine_id: Option<String>,
}

impl Default for ServerPrefs {
    fn default() -> Self {
        Self {
            enabled: false,
            kinds: PUSH_KINDS.to_vec(),
            include_title: false,
            device_id: None,
            unanswered: None,
            machine_id: None,
        }
    }
}

/// A device row still to be deleted on a server.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Removal {
    pub server: Server,
    /// Absent when the registration's answer was lost: found by `row`.
    pub device_id: Option<String>,
    pub row: Option<RowMatch>,
    /// The server's credentials are a copy in the vault.
    pub forgotten: bool,
    /// Milliseconds since 1970.
    pub since: i64,
}

impl Removal {
    pub(crate) fn same(&self, other: &Removal) -> bool {
        self.server.id == other.server.id
            && self.device_id == other.device_id
            && self.row == other.row
    }
}

/// No secrets: the device token is not one (the daemon never returns it either),
/// and the credentials of removed servers live in the token vault.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PushStore {
    pub servers: BTreeMap<String, ServerPrefs>,
    pub removals: Vec<Removal>,
    /// The system was asked for a token, and it has not been dropped since.
    pub token_requested: bool,
}

impl PushStore {
    pub fn load(path: &Path) -> PushStore {
        std::fs::read_to_string(path)
            .ok()
            .and_then(|raw| serde_json::from_str(&raw).ok())
            .unwrap_or_default()
    }

    /// A failed write only means that registration is redone next time.
    pub fn save(&self, path: &Path) {
        if let Ok(body) = serde_json::to_string_pretty(self) {
            let _ = super::store::write_atomic(path, body.as_bytes());
        }
    }
}

/// Where a tapped notification leads.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PushTarget {
    pub session_id: String,
    pub machine_id: String,
}

/// The custom fields of a notification, or `None` when it names no session.
pub fn parse_tap(fields: &[(String, String)]) -> Option<PushTarget> {
    let get = |key: &str| {
        fields
            .iter()
            .find(|(k, v)| k == key && v.len() <= MAX_FIELD)
            .map(|(_, v)| v.as_str())
    };
    // A test push names no session: it only opens the app.
    if get("kind") == Some("test") {
        return None;
    }
    let session_id = get("session_id").filter(|id| {
        id.len() == 36 && *id != NIL_ID && id.bytes().all(|b| b.is_ascii_hexdigit() || b == b'-')
    })?;
    let machine_id = get("machine_id").filter(|m| !m.is_empty())?;
    Some(PushTarget {
        session_id: session_id.to_owned(),
        machine_id: machine_id.to_owned(),
    })
}

/// The APNs environment a provisioning profile is signed for: `Err` when the
/// profile carries no push entitlement. The profile is a property list inside a
/// signed envelope.
pub fn profile_environment(profile: &[u8]) -> Result<&'static str, ()> {
    let text = String::from_utf8_lossy(profile);
    let start = text.find("<?xml").ok_or(())?;
    let end = start + text[start..].find("</plist>").ok_or(())?;
    let plist = &text[start..end];
    // iOS names it `aps-environment`, macOS `com.apple.developer.aps-environment`.
    let key = ["aps-environment</key>", "developer.aps-environment</key>"]
        .iter()
        .find_map(|k| plist.find(k).map(|at| at + k.len()))
        .ok_or(())?;
    let value = plist[key..]
        .trim_start()
        .strip_prefix("<string>")
        .ok_or(())?;
    match value.split('<').next() {
        Some("production") => Ok("production"),
        Some("development") => Ok("sandbox"),
        _ => Err(()),
    }
}

/// Lowercase hex, as APNs writes a device token.
pub fn hex_token(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// What the daemon said about sending, or why it said nothing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ServerAnswer {
    Status {
        available: bool,
        reason: Option<String>,
    },
    TooOld,
    Unreachable,
}

/// What the settings page shows. Holds no token.
#[derive(Clone, Default, PartialEq)]
pub struct PushView {
    /// `None` until the system was asked.
    pub info: Option<PushInfo>,
    pub permission: PushPermission,
    pub prefs: BTreeMap<String, ServerPrefs>,
    /// Why the last registration failed, per server.
    pub errors: BTreeMap<String, String>,
    pub token_error: Option<String>,
    pub answers: BTreeMap<String, ServerAnswer>,
    /// Outcome of the last action: the server, the text, and whether it failed.
    pub notice: Option<(String, String, bool)>,
}

impl fmt::Debug for PushView {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PushView")
            .field("permission", &self.permission)
            .field("servers", &self.prefs.len())
            .finish_non_exhaustive()
    }
}

/// The one sentence saying why notifications cannot arrive, if they cannot.
pub fn unavailable_reason(view: &PushView, server_id: &str) -> Option<&'static str> {
    if view.info.as_ref().is_some_and(|i| !i.configured) {
        return Some("This build of the app cannot receive notifications.");
    }
    if view.permission == PushPermission::Denied {
        return Some("Notifications for mahcode are turned off in the system settings.");
    }
    match view.answers.get(server_id)? {
        ServerAnswer::TooOld => Some(OLD_SERVER_MESSAGE),
        ServerAnswer::Unreachable => Some("The server cannot be reached right now."),
        ServerAnswer::Status { available, reason } => match reason.as_deref() {
            Some("no_relay") => Some(
                "This computer is not connected to a relay, which notifications are sent through.",
            ),
            Some("relay_not_configured") => {
                Some("The relay of this computer has no keys for sending notifications.")
            }
            _ => (!available).then_some("This server cannot send notifications."),
        },
    }
}

/// The text of a test's outcome, and whether it is a failure.
pub fn test_message(status: &str, reason: Option<&str>, device: &str) -> (String, bool) {
    match status {
        "sent" => ("Test notification sent.".to_owned(), false),
        "invalid_token" => (
            format!("This {device}’s address was refused. Turn notifications off and on again."),
            true,
        ),
        "unconfigured" => (
            "The relay of this computer has no keys for sending notifications.".to_owned(),
            true,
        ),
        _ => (
            match reason {
                Some(reason) => format!("The test could not be sent: {reason}"),
                None => "The test could not be sent.".to_owned(),
            },
            true,
        ),
    }
}

/// The value of one field, for the fields of a JSON payload.
pub fn string_fields(payload: &Value) -> Vec<(String, String)> {
    payload
        .as_object()
        .into_iter()
        .flatten()
        .filter_map(|(k, v)| Some((k.clone(), v.as_str()?.to_owned())))
        .collect()
}
