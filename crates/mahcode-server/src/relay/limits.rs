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

/// Byte bounds of the relay's queues.
#[derive(Clone, Copy, Debug)]
pub struct QueueLimits {
    /// Waiting for one client socket. The largest legitimate daemon message
    /// (32 MiB assembled) plus a burst of live events has to fit: the relay
    /// cannot slow one stream down without stalling the whole tunnel.
    pub stream_bytes: usize,
    /// Waiting for all clients of one machine.
    pub machine_bytes: usize,
    /// Waiting for all clients of the relay.
    pub total_bytes: usize,
    /// Client data waiting for one tunnel; clients are slowed beyond this.
    pub tunnel_bytes: usize,
    /// Relay-originated frames waiting for one tunnel; beyond this it closes.
    pub control_bytes: usize,
    /// Longest one socket write (at most 64 KiB) may take.
    pub write_stall: Duration,
}

impl Default for QueueLimits {
    fn default() -> Self {
        const MIB: usize = 1024 * 1024;
        Self {
            stream_bytes: 40 * MIB,
            // The totals fit the Helm chart's 256Mi memory limit.
            machine_bytes: 48 * MIB,
            total_bytes: 64 * MIB,
            tunnel_bytes: 2 * MIB,
            control_bytes: 4 * MIB,
            write_stall: Duration::from_secs(60),
        }
    }
}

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
