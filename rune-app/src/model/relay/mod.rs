//! Encrypted relay channel, protocol re-export, and device pairing.

/// The daemon's own protocol source, so both ends always speak the same.
#[rustfmt::skip]
#[path = "../../../../crates/mahcode-server/src/relay_proto/mod.rs"]
pub mod proto;

pub mod channel;
pub mod link;
pub mod pairing;
pub mod secrets;
pub mod transport;

pub use channel::{RelayChannel, RelayResponse, VirtualSocket, VirtualSocketEvent};
pub use pairing::{
    LinkError, LinkErrorReason, PairFailureKind, PairingEvent, PairingFailure, PairingHandle,
    PairingLink, PairingResult, format_sas, parse_pairing_link, sanitize_label, start_pairing,
};
pub use secrets::{RelayInfo, RelaySecrets};
pub use transport::{HeldRelayTransport, RelayTransport};
