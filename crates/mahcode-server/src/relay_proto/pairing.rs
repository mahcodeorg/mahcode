//! Pairing link, gate hash and display-name sanitizing (design §7).

use super::ids::sha256_hex;

/// Pairing window lifetime in seconds.
pub const PAIRING_TTL_SECS: i64 = 300;
/// Maximum device name length (characters).
pub const MAX_DEVICE_NAME: usize = 64;
/// Accepted `platform` values.
pub const PLATFORMS: [&str; 6] = ["android", "ios", "web", "macos", "tui", "cli"];

/// `hex(SHA-256("mahcode-pair-gate-v1:" + machine_id + ":" + code))`.
pub fn gate_hash(machine_id: &str, code: &str) -> String {
    sha256_hex(&format!("mahcode-pair-gate-v1:{machine_id}:{code}"))
}

/// Contents of a `mahcode://pair` link.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PairLink {
    /// Relay base URL.
    pub relay: String,
    /// Machine id.
    pub machine: String,
    /// Machine label.
    pub name: String,
    /// Daemon static public key (base64url).
    pub key: String,
    /// Pairing code.
    pub code: String,
    /// Expiry (Unix seconds).
    pub exp: i64,
}

fn encode(value: &str) -> String {
    url::form_urlencoded::byte_serialize(value.as_bytes())
        .collect::<String>()
        .replace('+', "%20")
}

impl PairLink {
    /// Render the link string encoded in the QR code.
    pub fn to_link(&self) -> String {
        format!(
            "mahcode://pair?v=1&relay={}&machine={}&name={}&key={}&code={}&exp={}",
            encode(&self.relay),
            encode(&self.machine),
            encode(&self.name),
            encode(&self.key),
            encode(&self.code),
            self.exp
        )
    }

    /// Parse a link; `None` for anything malformed or with `v` ≠ 1.
    pub fn parse(link: &str) -> Option<Self> {
        let url = url::Url::parse(link.trim()).ok()?;
        if url.scheme() != "mahcode" || url.host_str() != Some("pair") {
            return None;
        }
        let mut link = Self {
            relay: String::new(),
            machine: String::new(),
            name: String::new(),
            key: String::new(),
            code: String::new(),
            exp: 0,
        };
        let mut version_ok = false;
        for (key, value) in url.query_pairs() {
            match key.as_ref() {
                "v" => version_ok = value == "1",
                "relay" => link.relay = value.into_owned(),
                "machine" => link.machine = value.into_owned(),
                "name" => link.name = value.into_owned(),
                "key" => link.key = value.into_owned(),
                "code" => link.code = value.into_owned(),
                "exp" => link.exp = value.parse().ok()?,
                _ => {}
            }
        }
        (version_ok && !link.relay.is_empty() && !link.machine.is_empty()).then_some(link)
    }
}

fn is_bidi_control(ch: char) -> bool {
    matches!(ch, '\u{061C}' | '\u{200E}' | '\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}')
}

/// Strip control characters, ANSI escape sequences and bidi overrides;
/// trim and cap at 64 characters. Empty results become `"Unnamed device"`.
pub fn sanitize_device_name(raw: &str) -> String {
    let mut out = String::new();
    let mut chars = raw.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '\u{1b}' {
            // CSI: ESC [ params… final(0x40..=0x7E); other escapes: drop next char.
            if chars.peek() == Some(&'[') {
                chars.next();
                for next in chars.by_ref() {
                    if ('\u{40}'..='\u{7e}').contains(&next) {
                        break;
                    }
                }
            } else {
                chars.next();
            }
            continue;
        }
        if ch.is_control() || is_bidi_control(ch) {
            continue;
        }
        out.push(ch);
    }
    let trimmed: String = out.trim().chars().take(MAX_DEVICE_NAME).collect();
    let trimmed = trimmed.trim().to_string();
    if trimmed.is_empty() {
        "Unnamed device".to_string()
    } else {
        trimmed
    }
}
