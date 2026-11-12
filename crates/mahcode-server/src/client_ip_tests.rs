use super::*;
use axum::http::HeaderValue;

fn ip(raw: &str) -> IpAddr {
    raw.parse().unwrap()
}

fn xff(value: &str) -> HeaderMap {
    let mut headers = HeaderMap::new();
    headers.insert("x-forwarded-for", HeaderValue::from_str(value).unwrap());
    headers
}

#[test]
fn default_trusts_loopback_and_private_ranges() {
    let trusted = TrustedProxies::default();
    for addr in [
        "127.0.0.1",
        "::1",
        "10.1.2.3",
        "172.16.0.1",
        "172.31.255.255",
        "192.168.1.1",
        "fd00::1",
        "::ffff:10.0.0.1",
    ] {
        assert!(trusted.contains(ip(addr)), "{addr}");
    }
    for addr in ["8.8.8.8", "172.32.0.1", "2001:db8::1", "11.0.0.1"] {
        assert!(!trusted.contains(ip(addr)), "{addr}");
    }
}

#[test]
fn parse_handles_single_ips_cidrs_and_garbage() {
    let trusted = TrustedProxies::parse(" 203.0.113.7 , 198.51.100.0/24, nonsense, 10.0.0.0/99 ");
    assert!(trusted.contains(ip("203.0.113.7")));
    assert!(!trusted.contains(ip("203.0.113.8")));
    assert!(trusted.contains(ip("198.51.100.200")));
    assert!(!trusted.contains(ip("10.0.0.1")));
    assert!(TrustedProxies::parse("").nets.is_empty());
    assert!(TrustedProxies::parse("0.0.0.0/0").contains(ip("1.2.3.4")));
}

#[test]
fn untrusted_peer_ignores_forwarded_for() {
    let trusted = TrustedProxies::default();
    let client = trusted.client_ip(Some(ip("8.8.8.8")), &xff("1.1.1.1"));
    assert_eq!(client, Some(ip("8.8.8.8")));
}

#[test]
fn trusted_peer_uses_rightmost_untrusted_hop() {
    let trusted = TrustedProxies::default();
    let peer = Some(ip("10.0.0.5"));
    assert_eq!(
        trusted.client_ip(peer, &xff("203.0.113.9")),
        Some(ip("203.0.113.9"))
    );
    // A spoofed left-most value cannot override the hop Traefik appended.
    assert_eq!(
        trusted.client_ip(peer, &xff("6.6.6.6, 203.0.113.9, 10.0.0.7")),
        Some(ip("203.0.113.9"))
    );
    assert_eq!(
        trusted.client_ip(peer, &xff("[2001:db8::1]:443")),
        Some(ip("2001:db8::1"))
    );
    assert_eq!(
        trusted.client_ip(peer, &HeaderMap::new()),
        Some(ip("10.0.0.5"))
    );
    assert_eq!(
        trusted.client_ip(peer, &xff("garbage")),
        Some(ip("10.0.0.5"))
    );
}

#[test]
fn no_trusted_proxies_means_peer_only() {
    let trusted = TrustedProxies::none();
    assert_eq!(
        trusted.client_ip(Some(ip("10.0.0.5")), &xff("203.0.113.9")),
        Some(ip("10.0.0.5"))
    );
    assert_eq!(trusted.client_ip(None, &xff("203.0.113.9")), None);
}

#[test]
fn forwarded_https_requires_trusted_peer() {
    let trusted = TrustedProxies::default();
    let mut headers = HeaderMap::new();
    headers.insert("x-forwarded-proto", HeaderValue::from_static("HTTPS"));
    assert!(trusted.forwarded_https(Some(ip("10.0.0.5")), &headers));
    assert!(!trusted.forwarded_https(Some(ip("8.8.8.8")), &headers));
    assert!(!trusted.forwarded_https(None, &headers));
    headers.insert("x-forwarded-proto", HeaderValue::from_static("http"));
    assert!(!trusted.forwarded_https(Some(ip("10.0.0.5")), &headers));
}

#[test]
fn throttle_key_groups_ipv6_by_prefix() {
    assert_eq!(
        throttle_key(Some(ip("2001:db8:1:2:aaaa::1"))),
        ip("2001:db8:1:2::")
    );
    assert_eq!(throttle_key(Some(ip("::ffff:1.2.3.4"))), ip("1.2.3.4"));
    assert_eq!(throttle_key(None), ip("0.0.0.0"));
}
