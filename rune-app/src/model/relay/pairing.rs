//! Pairing with a computer through a relay (port of `frontend/src/relay/pairing.ts`).

use std::fmt;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use polling::{Event as Ready, Events, Poller};
use tungstenite::Connector;
use url::Url;

use super::link::{CloseInfo, Link, LinkOpenParams, relay_socket_url};
use super::proto::ids::{b64url, decode_key, is_hex_id, is_pairing_code};
use super::proto::inner::Inner;
use super::proto::noise::{Purpose, fingerprint, generate_private_key, prologue, public_key, sas};
use super::proto::pairing::gate_hash;
use super::proto::{CLIENT_PROTOCOL, PAIR_PROTOCOL_PREFIX};
use super::secrets::{RelayInfo, RelaySecrets};
use crate::model::auth::{DEFAULT_RETRY_AFTER_S, format_retry_in, now_ms};

pub const PAIR_HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(15);
const STREAM_KEY: usize = 1;

/// Reason a pairing link was rejected during parsing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LinkErrorReason {
    Invalid,
    Version,
    Expired,
}

/// Error returned by [`parse_pairing_link`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LinkError {
    pub reason: LinkErrorReason,
    pub message: String,
}

impl LinkError {
    fn new(reason: LinkErrorReason, message: impl Into<String>) -> Self {
        Self {
            reason,
            message: message.into(),
        }
    }
}

impl fmt::Display for LinkError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for LinkError {}

/// Parsed `mahcode://pair?...` link. `Debug` never prints the pairing code.
#[derive(Clone, PartialEq, Eq)]
pub struct PairingLink {
    pub relay_url: String,
    pub machine_id: String,
    pub name: String,
    pub daemon_key: String,
    pub code: String,
    /// Expiry, Unix milliseconds.
    pub expires_at: i64,
}

impl fmt::Debug for PairingLink {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PairingLink")
            .field("relay_url", &self.relay_url)
            .field("machine_id", &self.machine_id)
            .field("name", &self.name)
            .field("daemon_key", &self.daemon_key)
            .field("code", &"<redacted>")
            .field("expires_at", &self.expires_at)
            .finish()
    }
}

/// Strips ANSI escapes, control characters and bidi overrides; trims and caps to `max` chars.
pub fn sanitize_label(text: &str, max: usize) -> String {
    let mut out = String::new();
    let mut chars = text.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '\u{1b}' {
            if chars.peek() == Some(&'[') {
                chars.next();
                for next in chars.by_ref() {
                    if ('\u{40}'..='\u{7e}').contains(&next) {
                        break;
                    }
                }
            } else {
                chars.next();
            }
            continue;
        }
        let is_bidi = matches!(
            ch,
            '\u{061C}' | '\u{200E}' | '\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}'
        );
        if ch.is_control() || is_bidi {
            continue;
        }
        out.push(ch);
    }
    out.trim()
        .chars()
        .take(max)
        .collect::<String>()
        .trim()
        .to_owned()
}

fn is_allowed_relay_url(url: &Url) -> bool {
    match url.scheme() {
        "https" => true,
        "http" => matches!(url.host_str(), Some("localhost" | "127.0.0.1")),
        _ => false,
    }
}

fn is_valid_base64url_key(text: &str) -> bool {
    !text.contains(['+', '/', '=']) && decode_key(text).is_some()
}

/// Parses and validates a `mahcode://pair?...` link against `now_ms` (Unix milliseconds).
pub fn parse_pairing_link(text: &str, now_ms: i64) -> Result<PairingLink, LinkError> {
    let trimmed = text.trim();
    let lower = trimmed.to_ascii_lowercase();
    let rest = if let Some(after) = lower.strip_prefix("mahcode://pair?") {
        &trimmed[trimmed.len() - after.len()..]
    } else if let Some(after) = lower.strip_prefix("mahcode://pair/?") {
        &trimmed[trimmed.len() - after.len()..]
    } else {
        return Err(LinkError::new(
            LinkErrorReason::Invalid,
            "Not a mahcode pairing link (mahcode://pair?…).",
        ));
    };
    let query = rest.split('#').next().unwrap_or("");
    let mut version: Option<String> = None;
    let mut relay: Option<String> = None;
    let mut machine: Option<String> = None;
    let mut name: Option<String> = None;
    let mut key: Option<String> = None;
    let mut code: Option<String> = None;
    let mut exp: Option<String> = None;

    for (k, v) in url::form_urlencoded::parse(query.as_bytes()) {
        match k.as_ref() {
            "v" => version = Some(v.into_owned()),
            "relay" => relay = Some(v.into_owned()),
            "machine" => machine = Some(v.into_owned()),
            "name" => name = Some(v.into_owned()),
            "key" => key = Some(v.into_owned()),
            "code" => code = Some(v.into_owned()),
            "exp" => exp = Some(v.into_owned()),
            _ => {}
        }
    }

    if version.as_deref() != Some("1") {
        return Err(LinkError::new(
            LinkErrorReason::Version,
            "This pairing link needs a newer app. Update the app.",
        ));
    }

    let relay_str = relay.unwrap_or_default();
    let relay_url = Url::parse(&relay_str).map_err(|_| {
        LinkError::new(
            LinkErrorReason::Invalid,
            "The pairing link has no valid relay address.",
        )
    })?;
    if !is_allowed_relay_url(&relay_url) {
        return Err(LinkError::new(
            LinkErrorReason::Invalid,
            "The relay address must use https://.",
        ));
    }

    let machine_id = machine.unwrap_or_default();
    if !is_hex_id(&machine_id, 32) {
        return Err(LinkError::new(
            LinkErrorReason::Invalid,
            "The pairing link has an invalid machine id.",
        ));
    }

    let daemon_key = key.unwrap_or_default();
    if !is_valid_base64url_key(&daemon_key) {
        return Err(LinkError::new(
            LinkErrorReason::Invalid,
            "The pairing link has an invalid machine key.",
        ));
    }

    let code = code.unwrap_or_default();
    if !is_pairing_code(&code) {
        return Err(LinkError::new(
            LinkErrorReason::Invalid,
            "The pairing link has an invalid code.",
        ));
    }

    let exp_secs = exp
        .as_deref()
        .and_then(|s| s.parse::<i64>().ok())
        .filter(|&n| n > 0 && n <= 9_007_199_254_740_991)
        .ok_or_else(|| {
            LinkError::new(
                LinkErrorReason::Invalid,
                "The pairing link has no valid expiry.",
            )
        })?;
    let expires_at = exp_secs.saturating_mul(1000);
    if expires_at <= now_ms {
        return Err(LinkError::new(
            LinkErrorReason::Expired,
            "This pairing link has expired. Start a new pairing on your computer.",
        ));
    }

    let origin = relay_url.origin().ascii_serialization();
    let path = relay_url.path().trim_end_matches('/');
    let clean_name = sanitize_label(name.as_deref().unwrap_or(""), 64);

    Ok(PairingLink {
        relay_url: format!("{origin}{path}"),
        machine_id,
        name: if clean_name.is_empty() {
            "mahcode machine".to_owned()
        } else {
            clean_name
        },
        daemon_key,
        code,
        expires_at,
    })
}

/// Formats a 6-digit SAS code as `"123 456"`.
pub fn format_sas(code: &str) -> String {
    if code.len() == 6 && code.bytes().all(|b| b.is_ascii_digit()) {
        format!("{} {}", &code[..3], &code[3..])
    } else {
        code.to_owned()
    }
}

/// Failure category for a pairing attempt.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PairFailureKind {
    BadCode,
    Busy,
    Expired,
    Rejected,
    Throttled,
    Offline,
    Error,
}

/// Pairing failure with the exact user-facing text from the web app.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PairingFailure {
    pub kind: PairFailureKind,
    pub message: String,
}

impl PairingFailure {
    fn from_kind(kind: PairFailureKind) -> Self {
        let message = match kind {
            PairFailureKind::BadCode => {
                "The computer did not accept the pairing code. Start a new pairing there."
            }
            PairFailureKind::Busy => {
                "Another device is already using this pairing link. Start a new pairing on your computer."
            }
            PairFailureKind::Expired => {
                "This pairing link has expired or was cancelled. Start a new pairing on your computer."
            }
            PairFailureKind::Rejected => "Pairing was rejected on the computer.",
            PairFailureKind::Offline => {
                "The computer is offline (it has no connection to the relay)."
            }
            PairFailureKind::Error => {
                "Pairing failed. Start a new pairing on your computer and try again."
            }
            PairFailureKind::Throttled => "Too many failed attempts — try again later",
        };
        Self {
            kind,
            message: message.to_owned(),
        }
    }

    fn throttled(seconds: i64, now: i64) -> Self {
        let secs = if seconds > 0 {
            seconds
        } else {
            DEFAULT_RETRY_AFTER_S
        };
        let detail = format_retry_in(now.saturating_add(secs.saturating_mul(1000)), now);
        Self {
            kind: PairFailureKind::Throttled,
            message: format!("Too many failed attempts — {detail}"),
        }
    }
}

/// Successful pairing outcome.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PairingResult {
    pub machine_name: String,
    pub relay: RelayInfo,
    pub secrets: RelaySecrets,
}

/// Events emitted during pairing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PairingEvent {
    WaitingApproval { sas: String, fingerprint: String },
    Done(Result<PairingResult, PairingFailure>),
}

/// Handle to an in-progress pairing attempt. Dropping it cancels without emitting events.
pub struct PairingHandle {
    cancelled: Arc<AtomicBool>,
    poller: Arc<Poller>,
}

impl PairingHandle {
    /// Cancels pairing, closes the socket, and ensures no further events are delivered.
    pub fn cancel(&self) {
        self.cancelled.store(true, Ordering::Release);
        let _ = self.poller.notify();
    }
}

impl Drop for PairingHandle {
    fn drop(&mut self) {
        self.cancel();
    }
}

fn parse_retry_after_secs(reason: &str) -> i64 {
    let Some(idx) = reason.find("retry_after=") else {
        return DEFAULT_RETRY_AFTER_S;
    };
    let rest = &reason[idx + "retry_after=".len()..];
    let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
    digits.parse::<i64>().unwrap_or(DEFAULT_RETRY_AFTER_S)
}

fn close_to_failure(close: &CloseInfo, now: i64) -> PairingFailure {
    match close.code {
        4408 => PairingFailure::from_kind(PairFailureKind::Expired),
        4429 => PairingFailure::throttled(parse_retry_after_secs(&close.reason), now),
        4503 => PairingFailure::from_kind(PairFailureKind::Offline),
        _ => PairingFailure::from_kind(PairFailureKind::Error),
    }
}

/// Starts pairing on its own thread. Emits `WaitingApproval`, then at most one `Done` event
/// (none if cancelled or dropped).
pub fn start_pairing(
    link: PairingLink,
    device_name: String,
    platform: String,
    connector: Option<Connector>,
    on_event: impl Fn(PairingEvent) + Send + Sync + 'static,
) -> PairingHandle {
    let cancelled = Arc::new(AtomicBool::new(false));
    let poller = Arc::new(Poller::new().expect("poller available"));
    let cancel_c = Arc::clone(&cancelled);
    let poller_c = Arc::clone(&poller);
    let on_event = Arc::new(on_event);

    let _ = std::thread::Builder::new()
        .name("mahcode-pair".into())
        .spawn(move || {
            run_pairing(
                link,
                device_name,
                platform,
                connector,
                cancel_c,
                poller_c,
                on_event,
            );
        });

    PairingHandle { cancelled, poller }
}

fn run_pairing(
    link: PairingLink,
    device_name: String,
    platform: String,
    connector: Option<Connector>,
    cancelled: Arc<AtomicBool>,
    poller: Arc<Poller>,
    on_event: Arc<dyn Fn(PairingEvent) + Send + Sync>,
) {
    let emit_done = |res: Result<PairingResult, PairingFailure>| {
        if !cancelled.load(Ordering::Acquire) {
            on_event(PairingEvent::Done(res));
        }
    };

    let Ok(target) = relay_socket_url(&link.relay_url, &format!("/v1/pair/{}", link.machine_id))
    else {
        emit_done(Err(PairingFailure::from_kind(PairFailureKind::Error)));
        return;
    };
    let Some(daemon_key) = decode_key(&link.daemon_key) else {
        emit_done(Err(PairingFailure::from_kind(PairFailureKind::Error)));
        return;
    };

    let device_private = generate_private_key();
    let device_public = public_key(&device_private);
    let own_fingerprint = fingerprint(&device_public);
    let protocols = vec![
        CLIENT_PROTOCOL.to_owned(),
        format!(
            "{PAIR_PROTOCOL_PREFIX}{}",
            gate_hash(&link.machine_id, &link.code)
        ),
    ];
    let prologue_bytes = prologue(&link.machine_id, Purpose::Pair);
    let deadline = Instant::now() + PAIR_HANDSHAKE_TIMEOUT;

    let mut ws_link = match Link::open(LinkOpenParams {
        target: &target,
        protocols: &protocols,
        prologue: &prologue_bytes,
        static_key: &device_private,
        remote_static: &daemon_key,
        connector: connector.as_ref(),
        deadline,
        cancel: &cancelled,
    }) {
        Ok(ws_link) => ws_link,
        Err(close) => {
            emit_done(Err(close_to_failure(&close, now_ms())));
            return;
        }
    };

    if cancelled.load(Ordering::Acquire) {
        ws_link.close(1000, "cancelled");
        return;
    }

    let sas_code = sas(ws_link.handshake_hash());
    let clean_device = sanitize_label(&device_name, 64);
    let pair_req = Inner::PairRequest {
        v: 1,
        code: link.code.clone(),
        device_name: if clean_device.is_empty() {
            "mahcode device".to_owned()
        } else {
            clean_device
        },
        platform,
    };
    ws_link.queue_json(&pair_req.to_bytes());

    let Ok(stream) = ws_link.clone_raw_stream() else {
        emit_done(Err(PairingFailure::from_kind(PairFailureKind::Error)));
        return;
    };
    // SAFETY: `stream` is removed from `poller` before returning.
    if unsafe { poller.add(&stream, Ready::all(STREAM_KEY)) }.is_err() {
        emit_done(Err(PairingFailure::from_kind(PairFailureKind::Error)));
        return;
    }

    let outcome = serve_pair(
        &mut ws_link,
        &stream,
        &link,
        &device_private,
        &sas_code,
        &own_fingerprint,
        &cancelled,
        &poller,
        &on_event,
    );
    let _ = poller.delete(&stream);
    ws_link.close(1000, "");
    emit_done(outcome);
}

#[allow(clippy::too_many_arguments)]
fn serve_pair(
    ws_link: &mut Link,
    stream: &std::net::TcpStream,
    link: &PairingLink,
    device_private: &[u8; 32],
    sas_code: &str,
    own_fingerprint: &str,
    cancelled: &AtomicBool,
    poller: &Poller,
    on_event: &Arc<dyn Fn(PairingEvent) + Send + Sync>,
) -> Result<PairingResult, PairingFailure> {
    let mut events = Events::new();
    let expire_deadline_ms = link.expires_at.saturating_add(5_000);
    loop {
        if cancelled.load(Ordering::Acquire) {
            return Err(PairingFailure::from_kind(PairFailureKind::Error));
        }
        if now_ms() >= expire_deadline_ms {
            return Err(PairingFailure::from_kind(PairFailureKind::Expired));
        }

        let mut received = Vec::new();
        let read_res = ws_link.drain_reads(&mut || {}, &mut |bytes| received.push(bytes));
        for bytes in received {
            let Ok(msg) = serde_json::from_slice::<Inner>(&bytes) else {
                continue;
            };
            match msg {
                Inner::PairStatus { status } if status == "waiting_approval" => {
                    if !cancelled.load(Ordering::Acquire) {
                        on_event(PairingEvent::WaitingApproval {
                            sas: sas_code.to_owned(),
                            fingerprint: own_fingerprint.to_owned(),
                        });
                    }
                }
                Inner::PairResult {
                    status,
                    device_id,
                    client_token,
                    machine_id,
                    machine_name,
                } => {
                    if status != "approved" {
                        let kind = match status.as_str() {
                            "bad_code" => PairFailureKind::BadCode,
                            "busy" => PairFailureKind::Busy,
                            "expired" => PairFailureKind::Expired,
                            "rejected" => PairFailureKind::Rejected,
                            _ => PairFailureKind::Error,
                        };
                        return Err(PairingFailure::from_kind(kind));
                    }
                    let (Some(device_id), Some(client_token), Some(mid)) =
                        (device_id, client_token, machine_id)
                    else {
                        return Err(PairingFailure::from_kind(PairFailureKind::Error));
                    };
                    if mid != link.machine_id {
                        return Err(PairingFailure::from_kind(PairFailureKind::Error));
                    }
                    let clean_name = sanitize_label(machine_name.as_deref().unwrap_or(""), 64);
                    return Ok(PairingResult {
                        machine_name: if clean_name.is_empty() {
                            link.name.clone()
                        } else {
                            clean_name
                        },
                        relay: RelayInfo {
                            relay_url: link.relay_url.clone(),
                            machine_id: link.machine_id.clone(),
                            daemon_key: link.daemon_key.clone(),
                            device_id,
                        },
                        secrets: RelaySecrets {
                            client_token,
                            device_private_key: b64url(device_private),
                        },
                    });
                }
                _ => {}
            }
        }
        if let Err(close) = read_res {
            return Err(close_to_failure(&close, now_ms()));
        }

        let flushed = match ws_link.flush_writes() {
            Ok(f) => f,
            Err(close) => return Err(close_to_failure(&close, now_ms())),
        };
        let interest = if flushed && !ws_link.has_pending_write() {
            Ready::readable(STREAM_KEY)
        } else {
            Ready::all(STREAM_KEY)
        };
        if poller.modify(stream, interest).is_err() {
            return Err(PairingFailure::from_kind(PairFailureKind::Error));
        }
        events.clear();
        let _ = poller.wait(&mut events, Some(Duration::from_millis(200)));
    }
}
