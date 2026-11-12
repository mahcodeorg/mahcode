//! Noise IK channel helpers (design §4, §7.3).

use blake2::{Blake2s256, Digest};
use snow::params::DHChoice;
use snow::resolvers::{CryptoResolver, DefaultResolver};
use snow::{HandshakeState, TransportState};

/// Noise protocol name.
pub const PROTOCOL: &str = "Noise_IK_25519_ChaChaPoly_BLAKE2s";
/// Maximum Noise message length.
pub const MAX_NOISE_MESSAGE: usize = 65_535;
/// Maximum transport plaintext length.
pub const MAX_TRANSPORT_PLAINTEXT: usize = MAX_NOISE_MESSAGE - 16;
const NONCE_LIMIT: u64 = 1 << 63;

/// Purpose bound into the prologue.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Purpose {
    /// Data session.
    Connect,
    /// Pairing session.
    Pair,
}

impl Purpose {
    /// Wire text.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Connect => "connect",
            Self::Pair => "pair",
        }
    }
}

/// Noise failure; the stream must be closed `4400`.
#[derive(Debug, thiserror::Error)]
pub enum NoiseError {
    /// snow reported an error (bad MAC, bad state, …).
    #[error("noise: {0}")]
    Snow(#[from] snow::Error),
    /// Message or plaintext over the size limit.
    #[error("noise message too large")]
    TooLarge,
    /// The nonce space is exhausted (no rekey in v1).
    #[error("noise nonce exhausted")]
    NonceExhausted,
    /// The handshake ended without the expected keys.
    #[error("noise handshake incomplete")]
    Incomplete,
}

/// `mahcode-relay-v1|<machine_id>|<purpose>`.
pub fn prologue(machine_id: &str, purpose: Purpose) -> Vec<u8> {
    format!("mahcode-relay-v1|{machine_id}|{}", purpose.as_str()).into_bytes()
}

/// X25519 public key of a 32-byte private key.
pub fn public_key(private: &[u8; 32]) -> [u8; 32] {
    let mut dh = DefaultResolver
        .resolve_dh(&DHChoice::Curve25519)
        .expect("default resolver supports Curve25519");
    dh.set(private);
    let mut public = [0_u8; 32];
    public.copy_from_slice(dh.pubkey());
    public
}

/// Fresh random static private key.
pub fn generate_private_key() -> [u8; 32] {
    super::ids::random_bytes::<32>()
}

/// Device fingerprint: BLAKE2s-256(pub)[0..6], uppercase hex `XXXX-XXXX-XXXX`.
pub fn fingerprint(public: &[u8]) -> String {
    let digest = Blake2s256::digest(public);
    let hex = hex::encode_upper(&digest[..6]);
    format!("{}-{}-{}", &hex[0..4], &hex[4..8], &hex[8..12])
}

/// Short authentication string from the handshake hash (6 digits).
pub fn sas(handshake_hash: &[u8]) -> String {
    let mut hasher = Blake2s256::new();
    hasher.update(b"mahcode-sas-v1");
    hasher.update(handshake_hash);
    let digest = hasher.finalize();
    let value = u32::from_be_bytes([digest[0], digest[1], digest[2], digest[3]]) % 1_000_000;
    format!("{value:06}")
}

/// An in-progress IK handshake with empty payloads.
pub struct Handshake {
    state: HandshakeState,
}

impl Handshake {
    /// Initiator (client) knowing the responder static key.
    pub fn initiator(
        static_private: &[u8; 32],
        responder_public: &[u8; 32],
        prologue: &[u8],
    ) -> Result<Self, NoiseError> {
        Self::build(static_private, Some(responder_public), prologue, None)
    }

    /// Responder (daemon).
    pub fn responder(static_private: &[u8; 32], prologue: &[u8]) -> Result<Self, NoiseError> {
        Self::build(static_private, None, prologue, None)
    }

    /// Deterministic handshake for test vectors only: never use in production.
    #[doc(hidden)]
    pub fn with_fixed_ephemeral_for_testing_only(
        static_private: &[u8; 32],
        responder_public: Option<&[u8; 32]>,
        prologue: &[u8],
        ephemeral_private: &[u8; 32],
    ) -> Result<Self, NoiseError> {
        Self::build(
            static_private,
            responder_public,
            prologue,
            Some(ephemeral_private),
        )
    }

    fn build(
        static_private: &[u8; 32],
        responder_public: Option<&[u8; 32]>,
        prologue: &[u8],
        ephemeral: Option<&[u8; 32]>,
    ) -> Result<Self, NoiseError> {
        let params = PROTOCOL.parse().expect("valid noise protocol name");
        let mut builder = snow::Builder::new(params)
            .local_private_key(static_private)
            .prologue(prologue);
        if let Some(ephemeral) = ephemeral {
            builder = builder.fixed_ephemeral_key_for_testing_only(ephemeral);
        }
        let state = match responder_public {
            Some(remote) => builder.remote_public_key(remote).build_initiator()?,
            None => builder.build_responder()?,
        };
        Ok(Self { state })
    }

    /// Write the next handshake message with an empty payload.
    pub fn write(&mut self) -> Result<Vec<u8>, NoiseError> {
        let mut out = vec![0_u8; MAX_NOISE_MESSAGE];
        let len = self.state.write_message(&[], &mut out)?;
        out.truncate(len);
        Ok(out)
    }

    /// Read the next handshake message, ignoring any payload.
    pub fn read(&mut self, message: &[u8]) -> Result<(), NoiseError> {
        if message.len() > MAX_NOISE_MESSAGE {
            return Err(NoiseError::TooLarge);
        }
        let mut payload = vec![0_u8; MAX_NOISE_MESSAGE];
        self.state.read_message(message, &mut payload)?;
        Ok(())
    }

    /// The peer's static key once known (responder: after message 1).
    pub fn remote_static(&self) -> Option<[u8; 32]> {
        self.state.get_remote_static()?.try_into().ok()
    }

    /// Current handshake hash.
    pub fn handshake_hash(&self) -> [u8; 32] {
        let mut hash = [0_u8; 32];
        hash.copy_from_slice(&self.state.get_handshake_hash()[..32]);
        hash
    }

    /// Finish into transport mode, returning the final handshake hash.
    pub fn finish(self) -> Result<(Transport, [u8; 32]), NoiseError> {
        if !self.state.is_handshake_finished() {
            return Err(NoiseError::Incomplete);
        }
        let hash = self.handshake_hash();
        Ok((
            Transport {
                state: self.state.into_transport_mode()?,
            },
            hash,
        ))
    }
}

/// Established transport cipher pair.
pub struct Transport {
    state: TransportState,
}

impl Transport {
    /// Encrypt one transport message (plaintext ≤ 65519 bytes).
    pub fn encrypt(&mut self, plaintext: &[u8]) -> Result<Vec<u8>, NoiseError> {
        if plaintext.len() > MAX_TRANSPORT_PLAINTEXT {
            return Err(NoiseError::TooLarge);
        }
        if self.state.sending_nonce() >= NONCE_LIMIT {
            return Err(NoiseError::NonceExhausted);
        }
        let mut out = vec![0_u8; plaintext.len() + 16];
        let len = self.state.write_message(plaintext, &mut out)?;
        out.truncate(len);
        Ok(out)
    }

    /// Decrypt one transport message.
    pub fn decrypt(&mut self, message: &[u8]) -> Result<Vec<u8>, NoiseError> {
        if message.len() > MAX_NOISE_MESSAGE {
            return Err(NoiseError::TooLarge);
        }
        if self.state.receiving_nonce() >= NONCE_LIMIT {
            return Err(NoiseError::NonceExhausted);
        }
        let mut out = vec![0_u8; message.len()];
        let len = self.state.read_message(message, &mut out)?;
        out.truncate(len);
        Ok(out)
    }

    /// Peer static key.
    pub fn remote_static(&self) -> Option<[u8; 32]> {
        self.state.get_remote_static()?.try_into().ok()
    }
}
