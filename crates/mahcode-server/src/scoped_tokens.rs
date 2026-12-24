//! Process-wide registry of short-lived, session-scoped bearer tokens for
//! per-launch external-engine `--mcp-config` files.
//!
//! Tokens are random 32-byte secrets prefixed with `mcs_`. Only the SHA-256
//! digest of each active token is retained in memory; dropping the returned
//! [`ScopedToken`] guard immediately revokes it.

use std::collections::HashMap;
use std::fmt;
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant};

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use mahcode_core::SessionId;
use sha2::{Digest, Sha256};

/// Default lifetime for a per-turn scoped MCP token (12 hours).
///
/// Revocation on [`ScopedToken`] drop is the primary lifecycle bound; the TTL
/// acts as a backstop if a guard outlives its expected turn.
pub const DEFAULT_SCOPED_TOKEN_TTL: Duration = Duration::from_secs(12 * 60 * 60);

const TOKEN_PREFIX: &str = "mcs_";
const TOKEN_RANDOM_BYTES: usize = 32;

static REGISTRY: LazyLock<ScopedTokenRegistry> = LazyLock::new(ScopedTokenRegistry::default);

/// Authorization scope bound to a valid [`ScopedToken`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Scope {
    pub(crate) session_id: SessionId,
    pub(crate) allowed_tools: std::sync::Arc<[String]>,
    pub(crate) expires_at: Instant,
}

/// Request extension inserted by `api_auth` when a request authenticates with
/// a valid scoped MCP token on `POST /api/mcp` from a loopback peer.
#[derive(Clone, Debug)]
pub struct ScopedMcpCaller {
    pub(crate) session_id: SessionId,
    pub(crate) allowed_tools: std::sync::Arc<[String]>,
}

/// RAII guard owning a freshly issued scoped token.
///
/// Dropping the guard revokes the token from the process-wide registry.
pub(crate) struct ScopedToken {
    token: String,
    hash: [u8; 32],
}

impl fmt::Debug for ScopedToken {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ScopedToken")
            .field("token", &"[REDACTED]")
            .finish()
    }
}

impl Drop for ScopedToken {
    fn drop(&mut self) {
        REGISTRY.revoke(&self.hash);
    }
}

impl ScopedToken {
    /// Raw bearer token string (prefixed with `mcs_`).
    pub(crate) fn as_str(&self) -> &str {
        &self.token
    }
}

#[derive(Default)]
pub(crate) struct ScopedTokenRegistry {
    entries: Mutex<HashMap<[u8; 32], Scope>>,
}

impl ScopedTokenRegistry {
    #[cfg(test)]
    pub(crate) fn new() -> Self {
        Self::default()
    }

    pub(crate) fn insert_at(
        &self,
        session_id: SessionId,
        allowed_tools: std::sync::Arc<[String]>,
        ttl: Duration,
        now: Instant,
    ) -> (String, [u8; 32]) {
        let token = generate_token();
        let hash = hash_token(&token);
        let expires_at = now.checked_add(ttl).unwrap_or(now);
        let scope = Scope {
            session_id,
            allowed_tools,
            expires_at,
        };
        let mut guard = self.entries.lock().unwrap_or_else(|e| e.into_inner());
        guard.retain(|_, existing| existing.expires_at > now);
        guard.insert(hash, scope);
        (token, hash)
    }

    pub(crate) fn lookup_at(&self, token: &str, now: Instant) -> Option<Scope> {
        if !token.starts_with(TOKEN_PREFIX) {
            return None;
        }
        let hash = hash_token(token);
        let mut guard = self.entries.lock().unwrap_or_else(|e| e.into_inner());
        guard.retain(|_, scope| scope.expires_at > now);
        guard.get(&hash).cloned()
    }

    pub(crate) fn revoke(&self, hash: &[u8; 32]) {
        let mut guard = self.entries.lock().unwrap_or_else(|e| e.into_inner());
        guard.remove(hash);
    }

    #[cfg(test)]
    pub(crate) fn len(&self) -> usize {
        self.entries
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .len()
    }
}

/// Issue a new scoped token in the process-wide registry.
pub(crate) fn issue(
    session_id: SessionId,
    allowed_tools: &[&str],
    ttl: Duration,
) -> ScopedToken {
    let (token, hash) = REGISTRY.insert_at(session_id, owned(allowed_tools), ttl, Instant::now());
    ScopedToken { token, hash }
}

/// Look up an active, non-expired scoped token in the process-wide registry.
pub(crate) fn lookup(token: &str) -> Option<Scope> {
    REGISTRY.lookup_at(token, Instant::now())
}

/// Tool names as a scope stores them.
pub(crate) fn owned(tools: &[&str]) -> std::sync::Arc<[String]> {
    tools.iter().map(|t| t.to_string()).collect()
}

fn generate_token() -> String {
    let mut raw = [0u8; TOKEN_RANDOM_BYTES];
    if getrandom::getrandom(&mut raw).is_err() {
        let a = uuid::Uuid::new_v4();
        let b = uuid::Uuid::new_v4();
        raw[..16].copy_from_slice(a.as_bytes());
        raw[16..].copy_from_slice(b.as_bytes());
    }
    format!("{TOKEN_PREFIX}{}", URL_SAFE_NO_PAD.encode(raw))
}

fn hash_token(token: &str) -> [u8; 32] {
    let digest = Sha256::digest(token.as_bytes());
    let mut out = [0u8; 32];
    out.copy_from_slice(&digest);
    out
}
