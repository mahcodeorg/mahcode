//! Background health probes for the saved servers that are *not* currently open.
//!
//! Mirrors `frontend/src/session/probeScheduler.ts` and `useServerProbes.ts`:
//! - at most one probe per server per `interval` (default 30 s), never two in flight for one id;
//! - nothing runs while the window is unfocused; refocusing probes overdue servers right away;
//! - relay entries, servers missing their token, and rejected/throttled servers are skipped;
//! - each probe runs on its own short-lived thread with a 4 s timeout so a hanging server never
//!   holds up the others;
//! - unchanged results are dropped before calling `on_result` so they never redraw the window.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::time::{Duration, Instant};

use super::servers::{self, Server, Token};

pub const PROBE_INTERVAL: Duration = Duration::from_secs(30);
/// How long a server that refused us is left alone; the daemon locks out for as long.
pub const REFUSED_PAUSE: Duration = Duration::from_secs(300);
pub const PROBE_TIMEOUT: Duration = Duration::from_secs(4);

/// Result of the last background `GET /api/health` probe of a non-active server.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Probe {
    Ok,
    Unreachable,
    Rejected,
}

/// Snapshot of a server needed by the probe worker.
#[derive(Clone, Debug, PartialEq)]
pub struct ProbeTarget {
    pub id: String,
    pub base_url: String,
    pub token: Option<Token>,
    pub has_token: bool,
    pub relay: bool,
}

impl ProbeTarget {
    pub fn from_server(server: &Server, token: Option<Token>) -> Self {
        Self {
            id: server.id.clone(),
            base_url: server.base_url.clone(),
            token,
            has_token: server.has_token,
            relay: server.is_relay(),
        }
    }

    pub fn is_probeable(&self) -> bool {
        if self.relay {
            return false;
        }
        if self.has_token && self.token.is_none() {
            return false;
        }
        true
    }
}

/// Whether a saved server can be health-probed in the background at all.
pub fn is_probeable(server: &Server, has_token_value: bool) -> bool {
    !server.is_relay() && (!server.has_token || has_token_value)
}

/// Performs a single `GET /api/health` probe against `base_url`.
pub fn probe_http(base_url: &str, token: Option<&Token>, timeout: Duration) -> Probe {
    let base = base_url.trim_end_matches('/');
    let url = format!("{base}/api/health");
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_connect(Some(timeout))
        .timeout_global(Some(timeout))
        .http_status_as_error(false)
        .redirect_auth_headers(ureq::config::RedirectAuthHeaders::Never)
        .build()
        .into();
    let mut req = agent.get(&url);
    if let Some(tok) = token {
        let trimmed = tok.expose().trim();
        if !trimmed.is_empty() && servers::can_send_token(&url) {
            req = req.header("authorization", format!("Bearer {trimmed}"));
        }
    }
    match req.call() {
        Ok(resp) => match resp.status().as_u16() {
            200..=299 => Probe::Ok,
            401 | 429 => Probe::Rejected,
            _ => Probe::Unreachable,
        },
        Err(_) => Probe::Unreachable,
    }
}

enum Event {
    SetTargets(Vec<ProbeTarget>),
    SetFocused(bool),
    MarkBlocked(String),
    ClearBlocked(String),
    Done { id: String, result: Probe },
    Stop,
}

pub type ProbeFn = Arc<dyn Fn(&ProbeTarget) -> Probe + Send + Sync>;

/// Handle to the background probe coordinator thread. Dropping it stops the worker.
pub struct ProbeWorker {
    tx: Sender<Event>,
}

impl ProbeWorker {
    pub fn start(on_result: impl Fn(String, Probe) + Send + Sync + 'static) -> Self {
        let probe_fn: ProbeFn =
            Arc::new(|target| probe_http(&target.base_url, target.token.as_ref(), PROBE_TIMEOUT));
        Self::start_with(PROBE_INTERVAL, true, probe_fn, on_result)
    }

    pub fn start_with(
        interval: Duration,
        initial_focused: bool,
        probe_fn: ProbeFn,
        on_result: impl Fn(String, Probe) + Send + Sync + 'static,
    ) -> Self {
        let (tx, rx) = mpsc::channel();
        let reply_tx = tx.clone();
        let on_result = Arc::new(on_result);
        let _ = std::thread::Builder::new()
            .name("mahcode-probes".into())
            .spawn(move || run(interval, initial_focused, rx, reply_tx, probe_fn, on_result));
        Self { tx }
    }

    pub fn set_targets(&self, targets: Vec<ProbeTarget>) {
        let _ = self.tx.send(Event::SetTargets(targets));
    }

    pub fn set_focused(&self, focused: bool) {
        let _ = self.tx.send(Event::SetFocused(focused));
    }

    pub fn mark_blocked(&self, id: String) {
        let _ = self.tx.send(Event::MarkBlocked(id));
    }

    pub fn clear_blocked(&self, id: String) {
        let _ = self.tx.send(Event::ClearBlocked(id));
    }
}

impl Drop for ProbeWorker {
    fn drop(&mut self) {
        let _ = self.tx.send(Event::Stop);
    }
}

fn run(
    interval: Duration,
    mut focused: bool,
    rx: Receiver<Event>,
    reply_tx: Sender<Event>,
    probe_fn: ProbeFn,
    on_result: Arc<dyn Fn(String, Probe) + Send + Sync>,
) {
    let mut targets: Vec<ProbeTarget> = Vec::new();
    let mut last: HashMap<String, Instant> = HashMap::new();
    let mut in_flight: HashSet<String> = HashSet::new();
    let mut blocked: HashMap<String, Instant> = HashMap::new();
    let mut last_results: HashMap<String, Probe> = HashMap::new();

    loop {
        let next_wait = if focused {
            let now = Instant::now();
            blocked.retain(|_, until| *until > now);
            let mut soonest: Option<Duration> = None;
            for target in &targets {
                if !target.is_probeable()
                    || in_flight.contains(&target.id)
                    || blocked.contains_key(&target.id)
                {
                    continue;
                }
                let due_in = match last.get(&target.id) {
                    None => Duration::ZERO,
                    Some(prev) => interval.saturating_sub(now.saturating_duration_since(*prev)),
                };
                if due_in.is_zero() {
                    last.insert(target.id.clone(), now);
                    in_flight.insert(target.id.clone());
                    let id = target.id.clone();
                    let t = target.clone();
                    let pf = Arc::clone(&probe_fn);
                    let rtx = reply_tx.clone();
                    let _ = std::thread::Builder::new()
                        .name(format!("mahcode-probe-{id}"))
                        .spawn(move || {
                            let result = pf(&t);
                            let _ = rtx.send(Event::Done { id, result });
                        });
                    soonest = Some(match soonest {
                        Some(s) => s.min(interval),
                        None => interval,
                    });
                } else {
                    soonest = Some(match soonest {
                        Some(s) => s.min(due_in),
                        None => due_in,
                    });
                }
            }
            let blocked_for = blocked.values().map(|until| *until - now).min();
            soonest.into_iter().chain(blocked_for).min()
        } else {
            None
        };

        let event = match next_wait {
            Some(wait) => match rx.recv_timeout(wait) {
                Ok(ev) => ev,
                Err(RecvTimeoutError::Timeout) => continue,
                Err(RecvTimeoutError::Disconnected) => return,
            },
            None => match rx.recv() {
                Ok(ev) => ev,
                Err(_) => return,
            },
        };

        match event {
            Event::SetTargets(new_targets) => {
                // A new address or token, or a server just left: what was known is outdated.
                for target in new_targets.iter().filter(|t| !targets.contains(t)) {
                    blocked.remove(&target.id);
                    last.remove(&target.id);
                    last_results.remove(&target.id);
                }
                targets = new_targets;
            }
            Event::SetFocused(f) => focused = f,
            Event::MarkBlocked(id) => {
                blocked.insert(id, Instant::now() + REFUSED_PAUSE);
            }
            Event::ClearBlocked(id) => {
                blocked.remove(&id);
                last.remove(&id);
            }
            Event::Done { id, result } => {
                in_flight.remove(&id);
                if result == Probe::Rejected {
                    blocked.insert(id.clone(), Instant::now() + REFUSED_PAUSE);
                }
                if last_results.get(&id) != Some(&result) {
                    last_results.insert(id.clone(), result);
                    on_result(id, result);
                }
            }
            Event::Stop => return,
        }
    }
}
