//! Relay limits (design §2.2) and the per-IP client socket counter.

use std::collections::HashMap;
use std::net::IpAddr;
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// Concurrent connect streams per machine.
pub const MAX_CONNECT_STREAMS: usize = 32;
/// Concurrent pair streams per machine.
pub const MAX_PAIR_STREAMS: usize = 4;
/// Pair streams per pairing window lifetime.
pub const MAX_PAIR_ATTEMPTS: u32 = 3;
/// Open pairing windows per machine.
pub const MAX_WINDOWS: usize = 8;
/// Concurrent client sockets per client IP.
pub const MAX_CLIENTS_PER_IP: usize = 16;
/// Largest client → relay binary message.
pub const MAX_CLIENT_MESSAGE: usize = 65_535;
/// WS ping interval.
pub const PING_INTERVAL: Duration = Duration::from_secs(25);
/// Idle timeout (no inbound frame).
pub const IDLE_TIMEOUT: Duration = Duration::from_secs(75);
/// Maximum machine name length.
pub const MAX_NAME: usize = 64;

/// Counts concurrent client sockets per IP.
#[derive(Clone, Default)]
pub struct IpCounter {
    counts: Arc<Mutex<HashMap<IpAddr, usize>>>,
}

/// Decrements the counter on drop.
pub struct IpSlot {
    counter: IpCounter,
    ip: IpAddr,
}

impl IpCounter {
    /// Take a slot for `ip`, or `None` when over the limit.
    pub fn acquire(&self, ip: IpAddr) -> Option<IpSlot> {
        let mut counts = self
            .counts
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let count = counts.entry(ip).or_default();
        if *count >= MAX_CLIENTS_PER_IP {
            return None;
        }
        *count += 1;
        Some(IpSlot {
            counter: self.clone(),
            ip,
        })
    }
}

impl Drop for IpSlot {
    fn drop(&mut self) {
        let mut counts = self
            .counter
            .counts
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(count) = counts.get_mut(&self.ip) {
            *count = count.saturating_sub(1);
            if *count == 0 {
                counts.remove(&self.ip);
            }
        }
    }
}
