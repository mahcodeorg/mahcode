//! Encrypted relay channel, protocol re-export, and device pairing.

/// The daemon's own protocol source, so both ends always speak the same.
#[rustfmt::skip]
#[path = "../../../../crates/mahcode-server/src/relay_proto/mod.rs"]
pub mod proto;

pub mod channel;
pub mod link;
pub mod secrets;

pub use channel::{RelayChannel, RelayResponse, VirtualSocket, VirtualSocketEvent};
pub use secrets::{RelayInfo, RelaySecrets};
