//! Control messages on tunnel stream 0 (design §3.2).

use serde::{Deserialize, Serialize};

/// Limits announced by the relay in `hello`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Limits {
    /// Concurrent connect streams per machine.
    pub max_streams: u32,
    /// Maximum Noise message size.
    pub max_message: u32,
}

/// One client token as listed by the relay.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClientTokenInfo {
    /// Token id.
    pub token_id: String,
    /// Label given at registration.
    pub label: String,
    /// Unix seconds.
    pub created_at: i64,
    /// Unix seconds.
    pub last_used_at: Option<i64>,
}

/// Every control message, tagged by `"t"`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "t", rename_all = "snake_case")]
pub enum Control {
    /// Relay → daemon, first frame.
    Hello {
        /// Machine id.
        machine_id: String,
        /// Relay clock (Unix seconds).
        server_time: i64,
        /// Relay limits.
        limits: Limits,
    },
    /// Relay → daemon answer.
    Ack {
        /// Request id.
        req: u64,
        /// Success flag.
        ok: bool,
        /// Error code when `ok` is false.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        error: Option<String>,
    },
    /// Relay → daemon answer to `list_client_tokens`.
    ClientTokens {
        /// Request id.
        req: u64,
        /// Tokens of this machine.
        tokens: Vec<ClientTokenInfo>,
    },
    /// Daemon → relay: register a client token hash.
    AddClientToken {
        /// Request id.
        req: u64,
        /// Token id.
        token_id: String,
        /// `sha256` hex of the token text.
        token_hash: String,
        /// Label.
        label: String,
    },
    /// Daemon → relay: revoke (idempotent).
    RevokeClientToken {
        /// Request id.
        req: u64,
        /// Token id.
        token_id: String,
    },
    /// Daemon → relay: list tokens.
    ListClientTokens {
        /// Request id.
        req: u64,
    },
    /// Daemon → relay: open a pairing window.
    OpenPairing {
        /// Request id.
        req: u64,
        /// Pairing id.
        pairing_id: String,
        /// Gate hash (§7.2).
        gate_hash: String,
        /// Unix seconds, at most now + 300.
        expires_at: i64,
    },
    /// Daemon → relay: close a pairing window.
    ClosePairing {
        /// Request id.
        req: u64,
        /// Pairing id.
        pairing_id: String,
    },
    /// Daemon → relay: rename the machine.
    SetMachineName {
        /// Request id.
        req: u64,
        /// New name.
        name: String,
    },
    /// Daemon → relay: delete the machine and its tokens.
    UnregisterMachine {
        /// Request id.
        req: u64,
    },
    /// Unknown message (ignored).
    #[serde(other)]
    Unknown,
}

impl Control {
    /// Request id of a daemon request or relay answer.
    pub fn req(&self) -> Option<u64> {
        match self {
            Self::Ack { req, .. }
            | Self::ClientTokens { req, .. }
            | Self::AddClientToken { req, .. }
            | Self::RevokeClientToken { req, .. }
            | Self::ListClientTokens { req }
            | Self::OpenPairing { req, .. }
            | Self::ClosePairing { req, .. }
            | Self::SetMachineName { req, .. }
            | Self::UnregisterMachine { req } => Some(*req),
            Self::Hello { .. } | Self::Unknown => None,
        }
    }
}
