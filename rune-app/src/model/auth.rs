//! Per-server auth gate shared by the HTTP client and the WebSocket.
//!
//! The daemon counts failed bearer tokens per IP (10 in 60 s) and then answers every request from
//! that IP with `429` + `Retry-After`. Mirrors `frontend/src/store/authState.ts`: while a server's
//! auth status is unknown only one request goes out; a 401 or 429 closes the gate locally so no
//! more requests hit the network until the user reconnects or `Retry-After` expires.

use std::fmt;
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

/// Default lockout when `Retry-After` is missing or unparseable (seconds).
pub const DEFAULT_RETRY_AFTER_S: i64 = 300;
pub const TOKEN_REJECTED_MESSAGE: &str = "Token rejected — update the token";
pub const RELAY_REVOKED_MESSAGE: &str = "This device's access was revoked. Pair again.";

/// Auth health of a server connection.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AuthState {
    #[default]
    Ok,
    TokenRejected,
    Throttled {
        until_ms: i64,
    },
}

pub fn now_ms() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

/// Absolute expiry (epoch ms) for a `Retry-After` header: delta-seconds or an HTTP-date.
/// Missing, malformed, or non-future values fall back to [`DEFAULT_RETRY_AFTER_S`].
pub fn parse_retry_after(header: Option<&str>, now_ms: i64) -> i64 {
    let fallback = now_ms.saturating_add(DEFAULT_RETRY_AFTER_S * 1000);
    let Some(value) = header.map(str::trim).filter(|s| !s.is_empty()) else {
        return fallback;
    };
    if value.bytes().all(|b| b.is_ascii_digit()) {
        return match value.parse::<i64>() {
            Ok(seconds) if seconds > 0 => now_ms.saturating_add(seconds.saturating_mul(1000)),
            _ => fallback,
        };
    }
    match chrono::DateTime::parse_from_rfc2822(value) {
        Ok(dt) => {
            let ms = dt.timestamp_millis();
            if ms > now_ms { ms } else { fallback }
        }
        Err(_) => fallback,
    }
}

/// "retry in N min" / "retry in N s" for the remaining throttle time.
pub fn format_retry_in(until_ms: i64, now_ms: i64) -> String {
    let diff = (until_ms - now_ms).max(0);
    let seconds = (diff + 999) / 1000;
    if seconds < 60 {
        format!("retry in {seconds} s")
    } else {
        let minutes = (seconds + 59) / 60;
        format!("retry in {minutes} min")
    }
}

pub fn throttled_message(until_ms: i64, now_ms: i64) -> String {
    format!(
        "Too many failed attempts — {}",
        format_retry_in(until_ms, now_ms)
    )
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum GatePhase {
    Unknown,
    Open,
    TokenRejected,
    Throttled {
        until_ms: i64,
    },
    /// The token is still being fetched: requests wait.
    Held,
    /// The connection is gone: requests that waited give up.
    Closed,
}

type OnChangeFn = Arc<dyn Fn(AuthState) + Send + Sync>;

struct Inner {
    phase: GatePhase,
    in_flight: bool,
    on_change: Option<OnChangeFn>,
}

/// Single-flight gate around a server's HTTP and WebSocket calls.
pub struct AuthGate {
    inner: Mutex<Inner>,
    cond: Condvar,
    rejected_message: &'static str,
}

impl Default for AuthGate {
    fn default() -> Self {
        Self::new()
    }
}

impl fmt::Debug for AuthGate {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("AuthGate")
            .field("state", &self.state())
            .finish()
    }
}

impl AuthGate {
    pub fn new() -> Self {
        Self::with_rejected_message(TOKEN_REJECTED_MESSAGE)
    }

    /// Creates a gate for a relay connection, which shows [`RELAY_REVOKED_MESSAGE`] on rejection.
    pub fn for_relay() -> Self {
        Self::with_rejected_message(RELAY_REVOKED_MESSAGE)
    }

    fn with_rejected_message(rejected_message: &'static str) -> Self {
        Self {
            inner: Mutex::new(Inner {
                phase: GatePhase::Unknown,
                in_flight: false,
                on_change: None,
            }),
            cond: Condvar::new(),
            rejected_message,
        }
    }

    /// A gate that lets nothing through until [`reject`](Self::reject) or [`close`](Self::close).
    pub fn held() -> Self {
        let gate = Self::new();
        gate.lock().phase = GatePhase::Held;
        gate
    }

    /// A held gate for a relay server whose secrets are still being loaded from the keychain.
    pub fn held_for_relay() -> Self {
        let gate = Self::for_relay();
        gate.lock().phase = GatePhase::Held;
        gate
    }

    /// There is no usable token, so nothing is sent.
    pub fn reject(&self) {
        self.report_status(401, None, false);
    }

    /// Closes the gate for `seconds` (falling back to [`DEFAULT_RETRY_AFTER_S`] if non-positive).
    pub fn throttle(&self, seconds: i64) {
        let secs = if seconds > 0 {
            seconds
        } else {
            DEFAULT_RETRY_AFTER_S
        };
        let header = secs.to_string();
        self.report_status(429, Some(&header), false);
    }

    /// Reports a daemon HTTP response status without holding a single-flight permit.
    /// Used by the relay HTTP transport so it never deadlocks with the channel worker's `enter()`.
    pub fn report_response(&self, status: u16, retry_after: Option<&str>) {
        self.report_status(status, retry_after, false);
    }

    /// Lets go of every request that waits here; none goes out any more.
    pub fn close(&self) {
        self.lock().phase = GatePhase::Closed;
        self.cond.notify_all();
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Inner> {
        self.inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Registers a callback invoked once whenever [`AuthState`] changes (outside the lock).
    pub fn set_on_change(&self, f: impl Fn(AuthState) + Send + Sync + 'static) {
        let mut inner = self
            .inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        inner.on_change = Some(Arc::new(f));
    }

    /// Current auth state; an expired throttle reads as [`AuthState::Ok`].
    pub fn state(&self) -> AuthState {
        let inner = self
            .inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        match inner.phase {
            GatePhase::Unknown | GatePhase::Open | GatePhase::Held | GatePhase::Closed => {
                AuthState::Ok
            }
            GatePhase::TokenRejected => AuthState::TokenRejected,
            GatePhase::Throttled { until_ms } => {
                if until_ms <= now_ms() {
                    AuthState::Ok
                } else {
                    AuthState::Throttled { until_ms }
                }
            }
        }
    }

    /// Remaining duration if currently throttled and not expired.
    pub fn retry_wait(&self) -> Option<Duration> {
        match self.state() {
            AuthState::Throttled { until_ms } => {
                let left = until_ms - now_ms();
                (left > 0).then(|| Duration::from_millis(left as u64))
            }
            _ => None,
        }
    }

    /// Asks permission to send one request over the network.
    ///
    /// While the gate is unknown, only the first caller proceeds and concurrent callers wait.
    /// Once a non-401/429 response arrives, the gate opens and callers proceed in parallel.
    /// While rejected or throttled, returns `Err(message)` immediately.
    pub fn enter(&self) -> Result<AuthPermit<'_>, String> {
        let mut notify: Option<(OnChangeFn, AuthState)> = None;
        let result = {
            let mut inner = self
                .inner
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            loop {
                match inner.phase {
                    GatePhase::TokenRejected => break Err(self.rejected_message.to_owned()),
                    GatePhase::Closed => break Err("Disconnected".to_owned()),
                    GatePhase::Held => {
                        inner = self
                            .cond
                            .wait(inner)
                            .unwrap_or_else(std::sync::PoisonError::into_inner);
                    }
                    GatePhase::Throttled { until_ms } => {
                        let now = now_ms();
                        if until_ms > now {
                            break Err(throttled_message(until_ms, now));
                        }
                        inner.phase = GatePhase::Unknown;
                        if let Some(cb) = &inner.on_change {
                            notify = Some((Arc::clone(cb), AuthState::Ok));
                        }
                        self.cond.notify_all();
                    }
                    GatePhase::Open => {
                        break Ok(AuthPermit {
                            gate: self,
                            is_probe: false,
                            reported: true,
                        });
                    }
                    GatePhase::Unknown => {
                        if !inner.in_flight {
                            inner.in_flight = true;
                            break Ok(AuthPermit {
                                gate: self,
                                is_probe: true,
                                reported: false,
                            });
                        }
                        inner = self
                            .cond
                            .wait(inner)
                            .unwrap_or_else(std::sync::PoisonError::into_inner);
                    }
                }
            }
        };
        if let Some((cb, state)) = notify {
            cb(state);
        }
        result
    }

    fn report_status(&self, status: u16, retry_after: Option<&str>, is_probe: bool) {
        let notify = {
            let mut inner = self
                .inner
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            if is_probe {
                inner.in_flight = false;
            }
            if inner.phase == GatePhase::Closed {
                return;
            }
            let mut changed = None;
            match status {
                401 => {
                    if inner.phase != GatePhase::TokenRejected {
                        inner.phase = GatePhase::TokenRejected;
                        changed = Some(AuthState::TokenRejected);
                    }
                }
                429 => {
                    let until_ms = parse_retry_after(retry_after, now_ms());
                    let update = match inner.phase {
                        GatePhase::Throttled { until_ms: cur } => until_ms > cur,
                        _ => true,
                    };
                    if update {
                        inner.phase = GatePhase::Throttled { until_ms };
                        changed = Some(AuthState::Throttled { until_ms });
                    }
                }
                _ => match inner.phase {
                    GatePhase::Unknown => inner.phase = GatePhase::Open,
                    GatePhase::Throttled { until_ms } if until_ms <= now_ms() => {
                        inner.phase = GatePhase::Open;
                        changed = Some(AuthState::Ok);
                    }
                    _ => {}
                },
            }
            self.cond.notify_all();
            changed.and_then(|st| inner.on_change.clone().map(|cb| (cb, st)))
        };
        if let Some((cb, st)) = notify {
            cb(st);
        }
    }

    fn release_probe(&self, is_probe: bool) {
        if !is_probe {
            return;
        }
        let mut inner = self
            .inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        inner.in_flight = false;
        self.cond.notify_all();
    }
}

/// Permit returned by [`AuthGate::enter`]. Releases the single-flight slot on drop if unreported.
pub struct AuthPermit<'a> {
    gate: &'a AuthGate,
    is_probe: bool,
    reported: bool,
}

impl AuthPermit<'_> {
    /// Reports the HTTP status received for this request (and optional `Retry-After` header).
    pub fn report_status(mut self, status: u16, retry_after: Option<&str>) {
        self.reported = true;
        self.gate.report_status(status, retry_after, self.is_probe);
    }

    /// Reports a network/transport failure: leaves the gate unknown so the next caller can try.
    pub fn report_connection_error(mut self) {
        self.reported = true;
        self.gate.release_probe(self.is_probe);
    }
}

impl Drop for AuthPermit<'_> {
    fn drop(&mut self) {
        if !self.reported {
            self.gate.release_probe(self.is_probe);
        }
    }
}
