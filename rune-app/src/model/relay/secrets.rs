//! Non-secret relay routing info and redacted credentials stored in `TokenVault`.

use std::fmt;

use serde::{Deserialize, Serialize};

use super::proto::ids::decode_key;
use crate::model::servers::Token;

/// Non-secret relay metadata for a paired computer (matches the web app's JSON shape).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RelayInfo {
    pub relay_url: String,
    pub machine_id: String,
    pub daemon_key: String,
    pub device_id: String,
}

impl RelayInfo {
    /// Decodes `daemon_key` (base64url) into its 32-byte X25519 public key.
    pub fn daemon_key_bytes(&self) -> Result<[u8; 32], String> {
        decode_key(&self.daemon_key).ok_or_else(|| "Invalid daemon public key".to_owned())
    }
}

/// Secret credentials for a relay-paired computer. Never printed by `Debug`.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RelaySecrets {
    pub client_token: String,
    pub device_private_key: String,
}

impl fmt::Debug for RelaySecrets {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("RelaySecrets(<redacted>)")
    }
}

impl RelaySecrets {
    /// Encodes these secrets into a single JSON [`Token`] for `TokenVault`.
    pub fn to_token(&self) -> Result<Token, String> {
        serde_json::to_string(self)
            .map(Token::new)
            .map_err(|e| format!("failed to encode relay secrets: {e}"))
    }

    /// Parses relay secrets back from a [`Token`] read from `TokenVault`.
    pub fn from_token(token: &Token) -> Result<Self, String> {
        serde_json::from_str(token.expose())
            .map_err(|e| format!("failed to decode relay secrets: {e}"))
    }

    /// Decodes `device_private_key` (base64url) into its 32-byte X25519 private key.
    pub fn device_private_key_bytes(&self) -> Result<[u8; 32], String> {
        decode_key(&self.device_private_key).ok_or_else(|| "Invalid device private key".to_owned())
    }
}
