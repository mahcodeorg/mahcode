//! Daemon side of `/v1/push`: what the relay can do (cached), and sending.

use std::sync::Mutex;
use std::time::{Duration, Instant};

use mahcode_core::SessionId;
use reqwest::StatusCode;

use super::db::PushDeviceRow;
use crate::AppState;
use crate::push_types::{
    MAX_DEVICES_PER_REQUEST, MAX_TITLE_CHARS, PLAIN_TITLE, PushKind, PushStatus,
    RelayPushCapabilities, RelayPushDevice, RelayPushRequest, RelayPushResponse, RelayPushResult,
};
use crate::relay_client::RelayHandle;

const CAPABILITIES_TIMEOUT: Duration = Duration::from_secs(5);
/// Longer than the relay's two APNs attempts.
const PUSH_TIMEOUT: Duration = Duration::from_secs(30);
const ANSWER_TTL: Duration = Duration::from_secs(10 * 60);
/// A relay without the route gets one question per hour.
const OLD_RELAY_TTL: Duration = Duration::from_secs(60 * 60);
const UNREACHABLE_TTL: Duration = Duration::from_secs(30);

/// Whether pushes can be sent at all.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Availability {
    /// This daemon is not connected to a relay.
    NoRelay,
    /// The relay has no keys, is too old, or did not answer.
    RelayNotConfigured,
    Available,
}

impl Availability {
    /// The `reason` of `GET /api/push`.
    pub(crate) fn reason(self) -> Option<&'static str> {
        match self {
            Self::NoRelay => Some("no_relay"),
            Self::RelayNotConfigured => Some("relay_not_configured"),
            Self::Available => None,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Answer {
    Capabilities(RelayPushCapabilities),
    OldRelay,
    Unreachable,
}

/// The relay's last answer, kept in the [`RelayHandle`].
#[derive(Default)]
pub(crate) struct CapabilityCache {
    last: Mutex<Option<(String, Instant, Answer)>>,
    asking: tokio::sync::Mutex<()>,
}

impl CapabilityCache {
    fn get(&self, key: &str) -> Option<Answer> {
        let last = self.last.lock().unwrap_or_else(|e| e.into_inner());
        let (cached_key, at, answer) = last.as_ref()?;
        let ttl = match answer {
            Answer::Capabilities(_) => ANSWER_TTL,
            Answer::OldRelay => OLD_RELAY_TTL,
            Answer::Unreachable => UNREACHABLE_TTL,
        };
        (cached_key == key && at.elapsed() < ttl).then_some(*answer)
    }

    fn put(&self, key: &str, answer: Answer) {
        let mut last = self.last.lock().unwrap_or_else(|e| e.into_inner());
        let was_old = matches!(last.as_ref(), Some((k, _, Answer::OldRelay)) if k == key);
        if answer == Answer::OldRelay && !was_old {
            tracing::debug!("push: this relay has no push route; nothing is sent");
        }
        *last = Some((key.to_string(), Instant::now(), answer));
    }
}

struct Target {
    url: String,
    machine_id: String,
    credential: String,
}

fn target(relay: &RelayHandle) -> Option<Target> {
    if std::env::var("MAHCODE_RELAY_DISABLED").is_ok_and(|value| value == "1") {
        return None;
    }
    let runtime = relay.runtime()?;
    let state = runtime.files.state().filter(|state| state.enabled)?;
    let secret = runtime.files.machine_secret()?;
    Some(Target {
        url: format!("{}/v1/push", state.relay_url),
        credential: format!("{}.{secret}", state.machine_id),
        machine_id: state.machine_id,
    })
}

fn client(timeout: Duration) -> Option<reqwest::Client> {
    reqwest::Client::builder().timeout(timeout).build().ok()
}

async fn ask(target: &Target) -> Answer {
    let Some(http) = client(CAPABILITIES_TIMEOUT) else {
        return Answer::Unreachable;
    };
    match http
        .get(&target.url)
        .bearer_auth(&target.credential)
        .send()
        .await
    {
        Ok(response) if response.status() == StatusCode::NOT_FOUND => Answer::OldRelay,
        Ok(response) if response.status().is_success() => response
            .json()
            .await
            .map_or(Answer::Unreachable, Answer::Capabilities),
        _ => Answer::Unreachable,
    }
}

async fn resolve(relay: &RelayHandle) -> (Availability, Option<Target>) {
    let Some(target) = target(relay) else {
        return (Availability::NoRelay, None);
    };
    let cache = relay.push_cache();
    let key = format!("{} {}", target.url, target.credential);
    let answer = match cache.get(&key) {
        Some(answer) => answer,
        None => {
            let _asking = cache.asking.lock().await;
            match cache.get(&key) {
                Some(answer) => answer,
                None => {
                    let answer = ask(&target).await;
                    cache.put(&key, answer);
                    answer
                }
            }
        }
    };
    match answer {
        Answer::Capabilities(c) if c.apns || c.fcm => (Availability::Available, Some(target)),
        _ => (Availability::RelayNotConfigured, None),
    }
}

/// The id this daemon has at its relay, by which a phone connected directly
/// finds the server a notification came from.
pub(crate) fn machine_id(relay: &RelayHandle) -> Option<String> {
    target(relay).map(|target| target.machine_id)
}

pub(crate) async fn availability(relay: &RelayHandle) -> Availability {
    resolve(relay).await.0
}

/// The title a device gets: fixed, or the session's title if the device asked
/// for it and the chat is not a private one.
fn title_for(state: &AppState, device: &PushDeviceRow, session_id: Option<SessionId>) -> String {
    let Some(session_id) = session_id else {
        return PLAIN_TITLE.to_string();
    };
    // When it cannot be told whether the chat is private, it is.
    if !device.include_title
        || crate::privacy::Hidden::check_session(&state.db, session_id).unwrap_or(true)
    {
        return PLAIN_TITLE.to_string();
    }
    let title = state
        .db
        .get_session(&session_id)
        .ok()
        .flatten()
        .and_then(|record| record.title)
        .unwrap_or_default();
    let title = title.trim();
    if title.is_empty() {
        PLAIN_TITLE.to_string()
    } else if title.chars().count() > MAX_TITLE_CHARS {
        let mut cut: String = title.chars().take(MAX_TITLE_CHARS - 1).collect();
        cut.push('…');
        cut
    } else {
        title.to_string()
    }
}

/// What the relay said; devices it declared dead are removed and a corrected
/// environment is stored. `Err` is why nothing was delivered.
pub(crate) async fn deliver(
    state: &AppState,
    kind: PushKind,
    session_id: Option<SessionId>,
    devices: &[PushDeviceRow],
) -> Result<Vec<RelayPushResult>, (PushStatus, &'static str)> {
    let (availability, target) = resolve(&state.relay).await;
    let Some(target) = target else {
        let reason = availability.reason().unwrap_or("no_relay");
        return Err((PushStatus::Unconfigured, reason));
    };
    let failed = |reason| (PushStatus::Failed, reason);
    let http = client(PUSH_TIMEOUT).ok_or(failed("client_error"))?;
    let session = session_id.map_or_else(String::new, |id| id.to_string());
    let mut all = Vec::new();
    for chunk in devices.chunks(MAX_DEVICES_PER_REQUEST) {
        let request = RelayPushRequest {
            kind,
            session_id: session.clone(),
            devices: chunk
                .iter()
                .map(|device| RelayPushDevice {
                    id: device.id.clone(),
                    platform: device.platform,
                    token: device.token.clone(),
                    app_id: device.app_id.clone(),
                    environment: device.environment,
                    title: title_for(state, device, session_id),
                })
                .collect(),
        };
        let response = http
            .post(&target.url)
            .bearer_auth(&target.credential)
            .json(&request)
            .send()
            .await
            .map_err(|_| failed("relay_unreachable"))?;
        match response.status() {
            status if status.is_success() => {}
            StatusCode::SERVICE_UNAVAILABLE => {
                return Err((PushStatus::Unconfigured, "relay_not_configured"));
            }
            StatusCode::TOO_MANY_REQUESTS => return Err(failed("rate_limited")),
            status => {
                tracing::debug!(status = status.as_u16(), "push: the relay refused");
                return Err(failed("relay_refused"));
            }
        }
        let body: RelayPushResponse = response
            .json()
            .await
            .map_err(|_| failed("relay_bad_response"))?;
        for result in &body.results {
            apply(state, chunk, result);
        }
        all.extend(body.results);
    }
    Ok(all)
}

fn apply(state: &AppState, sent: &[PushDeviceRow], result: &RelayPushResult) {
    let Some(device) = sent.iter().find(|device| device.id == result.id) else {
        return;
    };
    let outcome = match (result.status, result.environment) {
        (PushStatus::InvalidToken, _) => state
            .db
            .delete_dead_push_device(&device.id, &device.token)
            .map(|removed| {
                if removed {
                    tracing::info!(device_id = %device.id, "push: removed a dead device");
                }
            }),
        (PushStatus::Sent, Some(environment)) => {
            state.db.set_push_environment(&device.id, environment)
        }
        _ => Ok(()),
    };
    if let Err(error) = outcome {
        tracing::warn!(%error, device_id = %device.id, "push: cannot update a device");
    }
}
