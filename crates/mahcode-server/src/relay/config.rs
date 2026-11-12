//! Relay server configuration (design §2).

use std::path::PathBuf;

use crate::client_ip::TrustedProxies;

/// Minimum enrollment-token length.
pub const MIN_ENROLL_TOKEN_LEN: usize = 32;

/// Runtime configuration of `mahcode relay-server`.
#[derive(Clone)]
pub struct RelayConfig {
    /// Directory holding `relay.db`.
    pub data_dir: PathBuf,
    /// Enrollment token (trimmed).
    pub enroll_token: String,
    /// Proxies whose forwarding headers are trusted.
    pub trusted_proxies: TrustedProxies,
    /// Maximum registered machines.
    pub max_machines: usize,
}

impl std::fmt::Debug for RelayConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RelayConfig")
            .field("data_dir", &self.data_dir)
            .field("max_machines", &self.max_machines)
            .finish_non_exhaustive()
    }
}

/// Validate an enrollment token read from its file.
pub fn validate_enroll_token(raw: &str) -> Result<String, String> {
    let token = raw.trim();
    if token.len() < MIN_ENROLL_TOKEN_LEN {
        return Err(format!(
            "relay enroll token must be at least {MIN_ENROLL_TOKEN_LEN} characters"
        ));
    }
    Ok(token.to_string())
}

static PRELOADED_TOKEN: std::sync::OnceLock<String> = std::sync::OnceLock::new();

fn read_enroll_token_file() -> Result<String, String> {
    let path = std::env::var_os("RELAY_ENROLL_TOKEN_FILE")
        .filter(|value| !value.is_empty())
        .ok_or("RELAY_ENROLL_TOKEN_FILE is required")?;
    let raw = std::fs::read_to_string(&path)
        .map_err(|error| format!("cannot read RELAY_ENROLL_TOKEN_FILE: {error}"))?;
    validate_enroll_token(&raw)
}

/// Read the enrollment token now (e.g. as root, before a privilege drop
/// makes the 0400 file unreadable); [`RelayConfig::from_env`] then uses it.
pub fn preload_enroll_token() -> Result<(), String> {
    let token = read_enroll_token_file()?;
    let _ = PRELOADED_TOKEN.set(token);
    Ok(())
}

impl RelayConfig {
    /// Build from the environment: `RELAY_ENROLL_TOKEN_FILE` (required),
    /// `MAHCODE_TRUSTED_PROXIES`, `RELAY_MAX_MACHINES` (default 64).
    pub fn from_env(data_dir: PathBuf) -> Result<Self, String> {
        let enroll_token = match PRELOADED_TOKEN.get() {
            Some(token) => token.clone(),
            None => read_enroll_token_file()?,
        };
        let max_machines = match std::env::var("RELAY_MAX_MACHINES") {
            Ok(value) => value
                .trim()
                .parse()
                .map_err(|_| "RELAY_MAX_MACHINES must be a positive integer".to_string())?,
            Err(_) => 64,
        };
        Ok(Self {
            data_dir,
            enroll_token,
            trusted_proxies: TrustedProxies::from_env(),
            max_machines,
        })
    }
}
