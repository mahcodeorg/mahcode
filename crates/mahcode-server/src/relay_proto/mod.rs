//! Wire protocol shared by the relay server and the daemon relay client.
//!
//! Normative spec: `docs/plans/phase12-relay-design.md`.

pub mod control;
pub mod frame;
pub mod ids;
pub mod inner;
pub mod noise;
pub mod pairing;

/// WebSocket subprotocol of the daemon tunnel.
pub const TUNNEL_PROTOCOL: &str = "mahcode-relay-tunnel.v1";
/// WebSocket subprotocol every client stream must offer.
pub const CLIENT_PROTOCOL: &str = "mahcode-relay.v1";
/// Prefix of the client-token subprotocol.
pub const TOKEN_PROTOCOL_PREFIX: &str = "mahcode-relay.token.";
/// Prefix of the pairing-gate subprotocol.
pub const PAIR_PROTOCOL_PREFIX: &str = "mahcode-relay.pair.";

#[cfg(test)]
#[path = "proto_tests.rs"]
mod proto_tests;
