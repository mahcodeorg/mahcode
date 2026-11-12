use super::*;

fn ip(raw: &str) -> IpAddr {
    raw.parse().unwrap()
}

fn small() -> ThrottleConfig {
    ThrottleConfig {
        max_failures: 3,
        window: Duration::from_secs(60),
        block: Duration::from_secs(300),
        max_entries: 4,
    }
}

#[test]
fn blocks_after_max_failures_within_window() {
    let throttle = AuthThrottle::new(small());
    let now = Instant::now();
    let key = ip("203.0.113.1");
    assert_eq!(throttle.record_failure(key, now), None);
    assert_eq!(throttle.record_failure(key, now), None);
    assert!(throttle.blocked_for(key, now).is_none());
    assert_eq!(
        throttle.record_failure(key, now),
        Some(Duration::from_secs(300))
    );
    let remaining = throttle.blocked_for(key, now + Duration::from_secs(100));
    assert_eq!(remaining, Some(Duration::from_secs(200)));
    assert!(throttle.blocked_for(ip("203.0.113.2"), now).is_none());
}

#[test]
fn block_expires() {
    let throttle = AuthThrottle::new(small());
    let now = Instant::now();
    let key = ip("203.0.113.1");
    for _ in 0..3 {
        throttle.record_failure(key, now);
    }
    let later = now + Duration::from_secs(301);
    assert!(throttle.blocked_for(key, later).is_none());
    // A fresh window starts after the block elapsed.
    assert_eq!(throttle.record_failure(key, later), None);
}

#[test]
fn failures_outside_window_do_not_accumulate() {
    let throttle = AuthThrottle::new(small());
    let now = Instant::now();
    let key = ip("203.0.113.1");
    throttle.record_failure(key, now);
    throttle.record_failure(key, now);
    let later = now + Duration::from_secs(61);
    assert_eq!(throttle.record_failure(key, later), None);
    assert!(throttle.blocked_for(key, later).is_none());
}

#[test]
fn memory_is_bounded() {
    let throttle = AuthThrottle::new(small());
    let now = Instant::now();
    let blocked = ip("198.51.100.1");
    for _ in 0..3 {
        throttle.record_failure(blocked, now);
    }
    for n in 0..100u32 {
        let key = IpAddr::from(std::net::Ipv4Addr::from(0x0A00_0000 + n));
        throttle.record_failure(key, now + Duration::from_millis(u64::from(n) + 1));
        assert!(throttle.len() <= 4);
    }
    assert!(throttle.blocked_for(blocked, now).is_some());
}

#[test]
fn expired_entries_are_pruned_before_eviction() {
    let throttle = AuthThrottle::new(small());
    let now = Instant::now();
    let blocked = ip("198.51.100.1");
    for _ in 0..3 {
        throttle.record_failure(blocked, now);
    }
    for n in 0..3u32 {
        throttle.record_failure(IpAddr::from(std::net::Ipv4Addr::from(n + 1)), now);
    }
    // Two minutes later the three single-failure entries are stale; the
    // blocked entry survives the prune.
    let later = now + Duration::from_secs(120);
    throttle.record_failure(ip("192.0.2.1"), later);
    assert_eq!(throttle.len(), 2);
    assert!(throttle.blocked_for(blocked, later).is_some());
}
