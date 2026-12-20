//! Skip imported MCP servers that point back at this daemon's own `/api/mcp`
//! endpoint (e.g. a Claude Code `local-mahcode` entry). Connecting the daemon
//! to itself only duplicates its own tools and wastes a connection.

use std::net::IpAddr;
use std::sync::atomic::{AtomicU16, Ordering};

use super::McpServerStatus;
use super::config::{McpServerConfig, ServerTransport};

/// Status shown for a skipped self-reference.
pub const SELF_REFERENCE: &str = "skipped: points at this mahcode daemon";

static LISTEN_PORT: AtomicU16 = AtomicU16::new(0);

/// Record the port this daemon listens on (called once after binding).
pub fn set_listen_port(port: u16) {
    LISTEN_PORT.store(port, Ordering::Relaxed);
}

#[cfg_attr(test, allow(dead_code))]
pub fn listen_port() -> Option<u16> {
    match LISTEN_PORT.load(Ordering::Relaxed) {
        0 => None,
        port => Some(port),
    }
}

/// Whether `url` is this daemon's MCP endpoint on a loopback address.
pub fn is_self_url(url: &str, port: u16) -> bool {
    let Ok(parsed) = url::Url::parse(url) else {
        return false;
    };
    let loopback = match parsed.host() {
        Some(url::Host::Domain(d)) => d.eq_ignore_ascii_case("localhost"),
        Some(url::Host::Ipv4(ip)) => IpAddr::V4(ip).is_loopback(),
        Some(url::Host::Ipv6(ip)) => IpAddr::V6(ip).is_loopback(),
        None => false,
    };
    loopback
        && parsed.port_or_known_default() == Some(port)
        && parsed.path().trim_end_matches('/') == "/api/mcp"
}

/// Move configs pointing at this daemon (listening on `port`) to statuses.
pub(super) fn drop_self_references(
    configs: Vec<McpServerConfig>,
    statuses: &mut Vec<McpServerStatus>,
    port: Option<u16>,
) -> Vec<McpServerConfig> {
    let Some(port) = port else {
        return configs;
    };
    configs
        .into_iter()
        .filter(|config| {
            let own = matches!(&config.transport, ServerTransport::Http { url, .. } if is_self_url(url, port));
            if own {
                statuses.push(McpServerStatus {
                    name: config.name.clone(),
                    source: config.source.clone(),
                    status: SELF_REFERENCE.into(),
                });
            }
            !own
        })
        .collect()
}

/// [`drop_self_references`] with the recorded listen port.
#[cfg_attr(test, allow(dead_code))]
pub(super) fn without_self(
    (configs, mut statuses): (Vec<McpServerConfig>, Vec<McpServerStatus>),
) -> (Vec<McpServerConfig>, Vec<McpServerStatus>) {
    let configs = drop_self_references(configs, &mut statuses, listen_port());
    (configs, statuses)
}

#[cfg(test)]
#[path = "self_ref_tests.rs"]
mod tests;
