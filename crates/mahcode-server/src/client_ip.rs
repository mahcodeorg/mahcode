//! Client address resolution behind trusted reverse proxies.
//!
//! In Kubernetes the daemon only sees the ingress (Traefik) as its TCP peer.
//! `X-Forwarded-For` / `X-Forwarded-Proto` are honored **only** when that peer
//! is a trusted proxy, configured with `MAHCODE_TRUSTED_PROXIES` (a
//! comma-separated list of IPs or CIDRs). When the variable is unset the
//! daemon trusts loopback and the private ranges (`10/8`, `172.16/12`,
//! `192.168/16`, `fc00::/7`), which matches an in-cluster deployment that is
//! only reachable through the ingress. Set it to an empty string to trust no
//! proxy at all.
//!
//! The client address is the right-most `X-Forwarded-For` entry that is not
//! itself a trusted proxy: a client can prepend arbitrary values to the
//! header, but it cannot forge the entries appended by trusted hops.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};

use axum::body::Body;
use axum::extract::ConnectInfo;
use axum::http::{HeaderMap, Request};

/// Environment variable listing trusted proxy IPs/CIDRs.
pub const TRUSTED_PROXIES_ENV: &str = "MAHCODE_TRUSTED_PROXIES";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct IpNet {
    addr: IpAddr,
    prefix: u8,
}

impl IpNet {
    fn parse(raw: &str) -> Option<Self> {
        let (addr, prefix) = match raw.split_once('/') {
            Some((addr, prefix)) => (addr, Some(prefix.parse::<u8>().ok()?)),
            None => (raw, None),
        };
        let addr = canonical(addr.trim().parse::<IpAddr>().ok()?);
        let max = if addr.is_ipv4() { 32 } else { 128 };
        let prefix = prefix.unwrap_or(max);
        (prefix <= max).then_some(Self { addr, prefix })
    }

    fn contains(&self, ip: IpAddr) -> bool {
        match (self.addr, canonical(ip)) {
            (IpAddr::V4(net), IpAddr::V4(ip)) => {
                let mask = u32::MAX
                    .checked_shl(32 - u32::from(self.prefix))
                    .unwrap_or(0);
                u32::from(net) & mask == u32::from(ip) & mask
            }
            (IpAddr::V6(net), IpAddr::V6(ip)) => {
                let mask = u128::MAX
                    .checked_shl(128 - u32::from(self.prefix))
                    .unwrap_or(0);
                u128::from(net) & mask == u128::from(ip) & mask
            }
            _ => false,
        }
    }
}

/// Map IPv4-mapped IPv6 addresses (`::ffff:a.b.c.d`) to plain IPv4.
pub(crate) fn canonical(ip: IpAddr) -> IpAddr {
    match ip {
        IpAddr::V6(v6) => v6.to_ipv4_mapped().map_or(ip, IpAddr::V4),
        IpAddr::V4(_) => ip,
    }
}

/// Set of proxy networks whose forwarding headers are believed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TrustedProxies {
    nets: Vec<IpNet>,
}

impl Default for TrustedProxies {
    /// Loopback plus RFC 1918 / RFC 4193 private ranges.
    fn default() -> Self {
        Self::parse("127.0.0.0/8,::1/128,10.0.0.0/8,172.16.0.0/12,192.168.0.0/16,fc00::/7")
    }
}

impl TrustedProxies {
    /// Trust no proxy: forwarding headers are always ignored.
    pub fn none() -> Self {
        Self { nets: Vec::new() }
    }

    /// Parse a comma-separated IP/CIDR list. Invalid entries are skipped
    /// with a warning.
    pub fn parse(raw: &str) -> Self {
        let nets = raw
            .split(',')
            .map(str::trim)
            .filter(|entry| !entry.is_empty())
            .filter_map(|entry| {
                let net = IpNet::parse(entry);
                if net.is_none() {
                    tracing::warn!(entry, "ignoring invalid {TRUSTED_PROXIES_ENV} entry");
                }
                net
            })
            .collect();
        Self { nets }
    }

    /// Read [`TRUSTED_PROXIES_ENV`]; unset means [`TrustedProxies::default`].
    pub fn from_env() -> Self {
        std::env::var(TRUSTED_PROXIES_ENV)
            .map(|raw| Self::parse(&raw))
            .unwrap_or_default()
    }

    /// Whether `ip` belongs to a trusted proxy network.
    pub fn contains(&self, ip: IpAddr) -> bool {
        self.nets.iter().any(|net| net.contains(ip))
    }

    /// Resolve the originating client address for a request whose TCP peer
    /// is `peer` (see the module docs).
    pub fn client_ip(&self, peer: Option<IpAddr>, headers: &HeaderMap) -> Option<IpAddr> {
        let mut client = canonical(peer?);
        if !self.contains(client) {
            return Some(client);
        }
        let forwarded: Vec<&str> = headers
            .get_all("x-forwarded-for")
            .iter()
            .filter_map(|value| value.to_str().ok())
            .flat_map(|value| value.split(','))
            .collect();
        for hop in forwarded.into_iter().rev() {
            let Some(ip) = parse_forwarded_ip(hop) else {
                break;
            };
            client = ip;
            if !self.contains(ip) {
                break;
            }
        }
        Some(client)
    }

    /// Whether the original request used HTTPS according to a trusted
    /// proxy's `X-Forwarded-Proto`.
    pub fn forwarded_https(&self, peer: Option<IpAddr>, headers: &HeaderMap) -> bool {
        peer.is_some_and(|peer| self.contains(peer))
            && headers
                .get("x-forwarded-proto")
                .and_then(|value| value.to_str().ok())
                .and_then(|value| value.split(',').next())
                .is_some_and(|proto| proto.trim().eq_ignore_ascii_case("https"))
    }
}

/// Parse one `X-Forwarded-For` hop: a bare IP, `ip:port`, or `[v6]:port`.
fn parse_forwarded_ip(hop: &str) -> Option<IpAddr> {
    let hop = hop.trim();
    if let Ok(ip) = hop.parse::<IpAddr>() {
        return Some(canonical(ip));
    }
    hop.parse::<SocketAddr>()
        .ok()
        .map(|addr| canonical(addr.ip()))
}

/// TCP peer address of `request`, when the server recorded it.
pub(crate) fn peer_ip(request: &Request<Body>) -> Option<IpAddr> {
    request
        .extensions()
        .get::<ConnectInfo<SocketAddr>>()
        .map(|ConnectInfo(addr)| addr.ip())
}

/// Bucket key for per-client accounting: IPv6 clients are grouped by their
/// `/64` so one host cannot evade limits by rotating interface identifiers.
pub(crate) fn throttle_key(ip: Option<IpAddr>) -> IpAddr {
    match ip.map(canonical) {
        Some(IpAddr::V6(v6)) => IpAddr::V6(Ipv6Addr::from(u128::from(v6) & (u128::MAX << 64))),
        Some(ip) => ip,
        None => IpAddr::V4(Ipv4Addr::UNSPECIFIED),
    }
}

#[cfg(test)]
#[path = "client_ip_tests.rs"]
mod tests;
