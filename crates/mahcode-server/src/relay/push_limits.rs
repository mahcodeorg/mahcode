//! What one registered machine may send through `/v1/push`. Kept in memory:
//! a relay restart resets it.

use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const MINUTE: Duration = Duration::from_secs(60);
const DAY: Duration = Duration::from_secs(24 * 60 * 60);

/// Notifications (one per device) a machine may send per minute.
pub const MAX_SENDS_PER_MINUTE: usize = 60;
/// Notifications a machine may send per day.
pub const MAX_SENDS_PER_DAY: usize = 1000;
/// Different device tokens a machine may address per day.
pub const MAX_TOKENS_PER_DAY: usize = 32;

#[derive(Default)]
struct Usage {
    sends: VecDeque<Instant>,
    tokens: HashMap<String, Instant>,
}

#[derive(Clone, Default)]
pub struct PushLimiter {
    machines: Arc<Mutex<HashMap<String, Usage>>>,
}

impl PushLimiter {
    /// Count one request addressing `token_hashes`. `Err` is the number of
    /// seconds to wait; nothing is counted then.
    pub fn admit(
        &self,
        machine_id: &str,
        token_hashes: &[String],
        now: Instant,
    ) -> Result<(), u64> {
        let mut machines = self
            .machines
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let usage = machines.entry(machine_id.to_string()).or_default();
        while usage
            .sends
            .front()
            .is_some_and(|at| now.duration_since(*at) >= DAY)
        {
            usage.sends.pop_front();
        }
        usage.tokens.retain(|_, at| now.duration_since(*at) < DAY);

        let count = token_hashes.len();
        let wait = |oldest: Option<&Instant>, window: Duration| {
            oldest.map_or(1, |at| {
                window
                    .saturating_sub(now.duration_since(*at))
                    .as_secs()
                    .max(1)
            })
        };
        if usage.sends.len() + count > MAX_SENDS_PER_DAY {
            return Err(wait(usage.sends.front(), DAY));
        }
        let recent = usage
            .sends
            .iter()
            .rev()
            .take_while(|at| now.duration_since(**at) < MINUTE)
            .count();
        if recent + count > MAX_SENDS_PER_MINUTE {
            let oldest = usage
                .sends
                .iter()
                .find(|at| now.duration_since(**at) < MINUTE);
            return Err(wait(oldest, MINUTE));
        }
        let new_tokens = token_hashes
            .iter()
            .filter(|hash| !usage.tokens.contains_key(*hash))
            .collect::<std::collections::HashSet<_>>()
            .len();
        if usage.tokens.len() + new_tokens > MAX_TOKENS_PER_DAY {
            return Err(wait(usage.tokens.values().min(), DAY));
        }
        usage.sends.extend(std::iter::repeat_n(now, count));
        for hash in token_hashes {
            usage.tokens.insert(hash.clone(), now);
        }
        Ok(())
    }
}
