//! In-memory limiter for failed bearer authentication attempts.
//!
//! After [`ThrottleConfig::max_failures`] `401` responses inside
//! [`ThrottleConfig::window`] from one client key (see
//! [`crate::client_ip::throttle_key`]), every protected request from that
//! key is answered with `429 Too Many Requests` for
//! [`ThrottleConfig::block`]. Successful requests never count. Memory is
//! bounded by [`ThrottleConfig::max_entries`]: expired entries are pruned
//! first, then the least recently seen unblocked entry is evicted.

use std::collections::HashMap;
use std::net::IpAddr;
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// Tunables for [`AuthThrottle`].
#[derive(Clone, Copy, Debug)]
pub(crate) struct ThrottleConfig {
    pub(crate) max_failures: u32,
    pub(crate) window: Duration,
    pub(crate) block: Duration,
    pub(crate) max_entries: usize,
}

impl Default for ThrottleConfig {
    fn default() -> Self {
        Self {
            max_failures: 10,
            window: Duration::from_secs(60),
            block: Duration::from_secs(300),
            max_entries: 10_000,
        }
    }
}

#[derive(Clone, Copy, Debug)]
struct Entry {
    window_start: Instant,
    failures: u32,
    blocked_until: Option<Instant>,
    last_seen: Instant,
}

impl Entry {
    fn expired(&self, now: Instant, config: &ThrottleConfig) -> bool {
        let blocked = self.blocked_until.is_some_and(|until| until > now);
        !blocked && now.duration_since(self.window_start) >= config.window
    }
}

/// Per-client failed-auth counter shared by every request of a router.
#[derive(Debug, Default)]
pub(crate) struct AuthThrottle {
    config: ThrottleConfig,
    entries: Mutex<HashMap<IpAddr, Entry>>,
}

impl AuthThrottle {
    pub(crate) fn new(config: ThrottleConfig) -> Self {
        Self {
            config,
            entries: Mutex::default(),
        }
    }

    /// Remaining block time for `key`, if it is currently blocked.
    pub(crate) fn blocked_for(&self, key: IpAddr, now: Instant) -> Option<Duration> {
        let entries = self.entries.lock().unwrap_or_else(|e| e.into_inner());
        entries
            .get(&key)
            .and_then(|entry| entry.blocked_until)
            .and_then(|until| until.checked_duration_since(now))
            .filter(|remaining| !remaining.is_zero())
    }

    /// Record one failed authentication; returns the block duration when this
    /// failure trips the limit.
    pub(crate) fn record_failure(&self, key: IpAddr, now: Instant) -> Option<Duration> {
        let config = self.config;
        let mut entries = self.entries.lock().unwrap_or_else(|e| e.into_inner());
        if !entries.contains_key(&key) && entries.len() >= config.max_entries {
            entries.retain(|_, entry| !entry.expired(now, &config));
            if entries.len() >= config.max_entries {
                if let Some(oldest) = entries
                    .iter()
                    // Prefer evicting unblocked entries so a flood of new
                    // addresses cannot wash out an active block.
                    .min_by_key(|(_, entry)| {
                        (
                            entry.blocked_until.is_some_and(|until| until > now),
                            entry.last_seen,
                        )
                    })
                    .map(|(key, _)| *key)
                {
                    entries.remove(&oldest);
                }
            }
        }
        let entry = entries.entry(key).or_insert(Entry {
            window_start: now,
            failures: 0,
            blocked_until: None,
            last_seen: now,
        });
        entry.last_seen = now;
        if entry.expired(now, &config) {
            entry.window_start = now;
            entry.failures = 0;
            entry.blocked_until = None;
        }
        entry.failures = entry.failures.saturating_add(1);
        if entry.failures >= config.max_failures && entry.blocked_until.is_none() {
            entry.blocked_until = Some(now + config.block);
            return Some(config.block);
        }
        None
    }

    #[cfg(test)]
    pub(crate) fn len(&self) -> usize {
        self.entries.lock().unwrap_or_else(|e| e.into_inner()).len()
    }
}

#[cfg(test)]
#[path = "auth_throttle_tests.rs"]
mod tests;
