//! Tunnel frame codec (design §3.1).
//!
//! `[stream_id: u32 BE][type: u8][payload]`, one frame per binary message.

use serde::{Deserialize, Serialize};

/// Maximum `DATA` payload (one Noise message).
pub const MAX_DATA_PAYLOAD: usize = 65_535;
/// Maximum payload of every other frame type.
pub const MAX_OTHER_PAYLOAD: usize = 16_384;
/// Maximum UTF-8 bytes of a close reason.
pub const MAX_CLOSE_REASON: usize = 123;

/// Frame type byte.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FrameType {
    /// `0x01` relay → daemon: a new client stream.
    Open,
    /// `0x02` both: one Noise message.
    Data,
    /// `0x03` both: stream closed.
    Close,
    /// `0x04` both, stream 0: JSON control message.
    Control,
    /// Unknown type (ignored for forward compatibility).
    Unknown(u8),
}

impl FrameType {
    fn byte(self) -> u8 {
        match self {
            Self::Open => 1,
            Self::Data => 2,
            Self::Close => 3,
            Self::Control => 4,
            Self::Unknown(byte) => byte,
        }
    }

    fn from_byte(byte: u8) -> Self {
        match byte {
            1 => Self::Open,
            2 => Self::Data,
            3 => Self::Close,
            4 => Self::Control,
            other => Self::Unknown(other),
        }
    }
}

/// A decoded tunnel frame.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Frame {
    /// Stream id (0 = control).
    pub stream_id: u32,
    /// Frame type.
    pub kind: FrameType,
    /// Raw payload.
    pub payload: Vec<u8>,
}

/// Frame decoding failure: the tunnel must be closed `1002`.
#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub enum FrameError {
    /// Fewer than 5 bytes.
    #[error("frame shorter than 5 bytes")]
    Short,
    /// Payload over the per-type limit.
    #[error("frame payload too large")]
    TooLarge,
}

impl Frame {
    /// Build a frame.
    pub fn new(stream_id: u32, kind: FrameType, payload: Vec<u8>) -> Self {
        Self {
            stream_id,
            kind,
            payload,
        }
    }

    /// `OPEN` frame with a JSON payload.
    pub fn open(stream_id: u32, open: &OpenPayload) -> Self {
        Self::new(
            stream_id,
            FrameType::Open,
            serde_json::to_vec(open).unwrap_or_default(),
        )
    }

    /// `DATA` frame.
    pub fn data(stream_id: u32, bytes: Vec<u8>) -> Self {
        Self::new(stream_id, FrameType::Data, bytes)
    }

    /// `CLOSE` frame; the reason is truncated to 123 bytes on a char boundary.
    pub fn close(stream_id: u32, code: u16, reason: &str) -> Self {
        let mut payload = code.to_be_bytes().to_vec();
        payload.extend_from_slice(truncate_reason(reason).as_bytes());
        Self::new(stream_id, FrameType::Close, payload)
    }

    /// `CONTROL` frame on stream 0.
    pub fn control<T: Serialize>(message: &T) -> Self {
        Self::new(
            0,
            FrameType::Control,
            serde_json::to_vec(message).unwrap_or_default(),
        )
    }

    /// Encode to one binary WS message.
    pub fn encode(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(5 + self.payload.len());
        out.extend_from_slice(&self.stream_id.to_be_bytes());
        out.push(self.kind.byte());
        out.extend_from_slice(&self.payload);
        out
    }

    /// Decode one binary WS message.
    pub fn decode(bytes: &[u8]) -> Result<Self, FrameError> {
        if bytes.len() < 5 {
            return Err(FrameError::Short);
        }
        let stream_id = u32::from_be_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]);
        let kind = FrameType::from_byte(bytes[4]);
        let payload = &bytes[5..];
        let limit = if kind == FrameType::Data {
            MAX_DATA_PAYLOAD
        } else {
            MAX_OTHER_PAYLOAD
        };
        if payload.len() > limit {
            return Err(FrameError::TooLarge);
        }
        Ok(Self::new(stream_id, kind, payload.to_vec()))
    }

    /// Parse a `CLOSE` payload into `(code, reason)`; malformed → `(1002, "")`.
    pub fn close_parts(&self) -> (u16, String) {
        if self.payload.len() < 2 {
            return (1002, String::new());
        }
        let code = u16::from_be_bytes([self.payload[0], self.payload[1]]);
        (
            code,
            String::from_utf8_lossy(&self.payload[2..]).into_owned(),
        )
    }
}

/// Truncate a close reason to at most 123 UTF-8 bytes.
pub fn truncate_reason(reason: &str) -> &str {
    if reason.len() <= MAX_CLOSE_REASON {
        return reason;
    }
    let mut end = MAX_CLOSE_REASON;
    while !reason.is_char_boundary(end) {
        end -= 1;
    }
    &reason[..end]
}

/// JSON payload of an `OPEN` frame.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum OpenPayload {
    /// Data stream authenticated by a client token.
    Connect {
        /// Id of the client token used.
        token_id: String,
        /// Client address as seen by the relay.
        client_ip: String,
    },
    /// Pairing stream admitted by a gate hash.
    Pair {
        /// Pairing window id.
        pairing_id: String,
        /// Client address as seen by the relay.
        client_ip: String,
    },
}
