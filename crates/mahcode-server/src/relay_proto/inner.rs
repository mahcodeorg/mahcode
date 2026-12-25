//! Inner protocol messages and chunking (design §4.4, §5, §7.4).

use serde::{Deserialize, Serialize};

/// Bytes of one non-final chunk (65519 − 1 flags byte).
pub const CHUNK_LEN: usize = 65_518;
/// Largest reassembled message.
pub const MAX_ASSEMBLED: usize = 32 * 1024 * 1024;

/// Header list `[[name, value], …]`.
pub type Headers = Vec<(String, String)>;

/// Inner JSON message tagged by `"t"`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "t", rename_all = "snake_case")]
pub enum Inner {
    /// Daemon greeting (first transport message, connect purpose).
    Hello {
        /// Protocol version (1).
        v: u32,
        /// Caller's device id.
        device_id: String,
        /// Machine label.
        machine_name: String,
        /// Daemon version.
        daemon_version: String,
    },
    /// Client HTTP request.
    HttpRequest {
        /// Request id.
        id: u32,
        /// HTTP method.
        method: String,
        /// Path incl. query.
        path: String,
        /// Request headers.
        #[serde(default)]
        headers: Headers,
        /// UTF-8 body.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        body: Option<String>,
        /// Binary body (standard base64).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        body_b64: Option<String>,
    },
    /// Daemon HTTP response.
    HttpResponse {
        /// Request id.
        id: u32,
        /// Status code.
        status: u16,
        /// Response headers.
        #[serde(default)]
        headers: Headers,
        /// UTF-8 body.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        body: Option<String>,
        /// Binary body (standard base64).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        body_b64: Option<String>,
    },
    /// Abort an in-flight request.
    Cancel {
        /// Request id.
        id: u32,
    },
    /// Open a virtual WebSocket.
    WsOpen {
        /// Socket id.
        id: u32,
        /// Must be `/api/ws`.
        path: String,
        /// Requested subprotocols.
        #[serde(default)]
        protocols: Vec<String>,
    },
    /// Virtual WebSocket opened.
    WsOpened {
        /// Socket id.
        id: u32,
        /// Selected subprotocol.
        protocol: Option<String>,
    },
    /// Virtual WebSocket message.
    WsMessage {
        /// Socket id.
        id: u32,
        /// Text payload.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        text: Option<String>,
        /// Binary payload (standard base64).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        binary_b64: Option<String>,
    },
    /// Virtual WebSocket closed.
    WsClose {
        /// Socket id.
        id: u32,
        /// Close code.
        code: u16,
        /// Close reason.
        #[serde(default)]
        reason: String,
        /// HTTP status of a refused loopback upgrade.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        http_status: Option<u16>,
    },
    /// Liveness probe.
    Ping {
        /// Echoed nonce.
        nonce: String,
    },
    /// Liveness answer.
    Pong {
        /// Echoed nonce.
        nonce: String,
    },
    /// Protocol-level error.
    Error {
        /// Related request id.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        id: Option<u32>,
        /// Error code.
        code: String,
        /// Human-readable message.
        message: String,
    },
    /// Pair purpose: client request.
    PairRequest {
        /// Version (1).
        v: u32,
        /// Pairing code.
        code: String,
        /// Device label.
        device_name: String,
        /// `android|web|macos|tui`.
        platform: String,
    },
    /// Pair purpose: progress.
    PairStatus {
        /// e.g. `waiting_approval`.
        status: String,
    },
    /// Pair purpose: final result.
    PairResult {
        /// `approved|rejected|bad_code|busy|expired|error`.
        status: String,
        /// New device id.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        device_id: Option<String>,
        /// New client token.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        client_token: Option<String>,
        /// Machine id.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        machine_id: Option<String>,
        /// Machine label.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        machine_name: Option<String>,
    },
    /// Unknown or reserved message (ignored).
    #[serde(other)]
    Unknown,
}

impl Inner {
    /// Serialize to JSON bytes.
    pub fn to_bytes(&self) -> Vec<u8> {
        serde_json::to_vec(self).unwrap_or_default()
    }
}

/// Transport plaintexts a message of `length` bytes is split into.
pub fn chunk_count(length: usize) -> usize {
    length.div_ceil(CHUNK_LEN).max(1)
}

/// The transport plaintexts (`flags ‖ chunk`) of a message, built one by one.
pub fn chunks(message: &[u8]) -> impl ExactSizeIterator<Item = Vec<u8>> + '_ {
    let count = chunk_count(message.len());
    (0..count).map(move |index| {
        let start = index * CHUNK_LEN;
        let end = message.len().min(start + CHUNK_LEN);
        let mut chunk = Vec::with_capacity(end - start + 1);
        chunk.push(u8::from(index + 1 < count));
        chunk.extend_from_slice(&message[start..end]);
        chunk
    })
}

/// Split one application message into transport plaintexts (`flags ‖ chunk`).
pub fn chunk_message(message: &[u8]) -> Vec<Vec<u8>> {
    chunks(message).collect()
}

/// Reassembly failure.
#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub enum ChunkError {
    /// Empty plaintext or reserved flag bits set (close `4400`).
    #[error("bad inner chunk")]
    Bad,
    /// Assembled message over 32 MiB (close `4413`).
    #[error("inner message too large")]
    TooLarge,
}

impl ChunkError {
    /// Close code for this failure.
    pub fn close_code(&self) -> u16 {
        match self {
            Self::Bad => 4400,
            Self::TooLarge => 4413,
        }
    }
}

/// Reassembles chunks into complete messages.
#[derive(Default)]
pub struct Reassembler {
    buffer: Vec<u8>,
}

impl Reassembler {
    /// Push one transport plaintext; returns a complete message when final.
    pub fn push(&mut self, plaintext: &[u8]) -> Result<Option<Vec<u8>>, ChunkError> {
        let (&flags, body) = plaintext.split_first().ok_or(ChunkError::Bad)?;
        if flags & !1 != 0 {
            return Err(ChunkError::Bad);
        }
        if self.buffer.len() + body.len() > MAX_ASSEMBLED {
            return Err(ChunkError::TooLarge);
        }
        self.buffer.extend_from_slice(body);
        if flags & 1 == 1 {
            return Ok(None);
        }
        Ok(Some(std::mem::take(&mut self.buffer)))
    }
}
