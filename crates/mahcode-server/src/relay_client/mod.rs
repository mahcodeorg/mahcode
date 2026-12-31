//! Daemon side of the relay (design §6): outbound tunnel, Noise responder,
//! loopback dispatch, pairing and device admission.

pub mod devices;
pub mod pair_stream;
pub mod pairing;
pub mod proxy_http;
pub mod proxy_ws;
pub mod register;
pub mod session;
pub mod state;
pub mod tunnel;

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Instant;

use serde_json::{Value, json};
use tokio::sync::broadcast;
use tokio::task::JoinHandle;

use crate::Database;
use crate::relay_proto::ids::{b64url, new_secret, unix_now};
use crate::relay_proto::noise::public_key;
use state::{RelayFiles, RelayStateFile};

/// Request extension marking a request dispatched by the relay client.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RelayCaller {
    /// Paired device on whose behalf the request runs.
    pub device_id: String,
}

/// Errors surfaced by relay operations (mapped to HTTP by `routes_relay`).
#[derive(Debug, thiserror::Error)]
pub enum RelayError {
    /// Invalid input.
    #[error("{0}")]
    BadRequest(String),
    /// Relay not configured (`mc relay connect` first).
    #[error("relay is not configured")]
    NotConfigured,
    /// Tunnel is down.
    #[error("relay tunnel is offline")]
    Offline,
    /// Unknown id.
    #[error("not found")]
    NotFound,
    /// Wrong approve key.
    #[error("forbidden")]
    Forbidden,
    /// Wrong SAS.
    #[error("sas mismatch")]
    SasMismatch(u32),
    /// Pairing not awaiting a decision.
    #[error("pairing is {0}")]
    WrongState(&'static str),
    /// Relay answered with an error.
    #[error("relay error: {0}")]
    Upstream(String),
    /// Local failure.
    #[error("internal error: {0}")]
    Internal(String),
}

/// Connection state reported by `GET /api/v1/relay/status`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LinkState {
    /// Not configured or disabled.
    Disabled,
    /// Dialing.
    Connecting,
    /// Tunnel up.
    Online,
    /// Waiting to reconnect.
    Offline,
    /// Relay rejected the machine credential.
    CredentialRejected,
}

impl LinkState {
    fn as_str(self) -> &'static str {
        match self {
            Self::Disabled => "disabled",
            Self::Connecting => "connecting",
            Self::Online => "online",
            Self::Offline => "offline",
            Self::CredentialRejected => "credential_rejected",
        }
    }
}

#[derive(Clone)]
pub(crate) struct Runtime {
    pub(crate) files: RelayFiles,
    pub(crate) db: Arc<Database>,
    /// `host:port` of the daemon listener reachable over loopback.
    pub(crate) loopback: String,
}

struct Status {
    state: LinkState,
    last_error: Option<String>,
    connected_since: Option<i64>,
}

pub(crate) struct Inner {
    internal_token: String,
    runtime: Mutex<Option<Runtime>>,
    status: Mutex<Status>,
    link: Mutex<Option<tunnel::Link>>,
    task: Mutex<Option<JoinHandle<()>>>,
    pub(crate) pairings: pairing::Pairings,
    revoked: broadcast::Sender<String>,
    handshake_failures: Mutex<HashMap<String, Vec<Instant>>>,
    live: Mutex<Vec<(String, u32, tunnel::Link)>>,
    push: crate::push::delivery::CapabilityCache,
}

/// Shared handle to the daemon relay client (cheap to clone).
#[derive(Clone)]
pub struct RelayHandle {
    pub(crate) inner: Arc<Inner>,
}

impl Default for RelayHandle {
    fn default() -> Self {
        Self {
            inner: Arc::new(Inner {
                internal_token: new_secret(),
                runtime: Mutex::new(None),
                status: Mutex::new(Status {
                    state: LinkState::Disabled,
                    last_error: None,
                    connected_since: None,
                }),
                link: Mutex::new(None),
                task: Mutex::new(None),
                pairings: pairing::Pairings::default(),
                revoked: broadcast::channel(64).0,
                handshake_failures: Mutex::new(HashMap::new()),
                live: Mutex::new(Vec::new()),
                push: Default::default(),
            }),
        }
    }
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

impl RelayHandle {
    /// In-memory credential the relay client presents to its own listener.
    pub fn internal_token(&self) -> &str {
        &self.inner.internal_token
    }

    /// Attach persistence and the loopback address of the bound listener.
    pub fn configure(&self, db: Arc<Database>, relay_dir: PathBuf, loopback: String) {
        *lock(&self.inner.runtime) = Some(Runtime {
            files: RelayFiles::new(relay_dir),
            db,
            loopback,
        });
    }

    pub(crate) fn push_cache(&self) -> &crate::push::delivery::CapabilityCache {
        &self.inner.push
    }

    pub(crate) fn runtime(&self) -> Option<Runtime> {
        lock(&self.inner.runtime).clone()
    }

    /// Start the tunnel when `state.json` says enabled (unless `MAHCODE_RELAY_DISABLED=1`).
    pub fn start_if_enabled(&self) {
        if std::env::var("MAHCODE_RELAY_DISABLED").is_ok_and(|value| value == "1") {
            return;
        }
        let enabled = self
            .runtime()
            .and_then(|rt| rt.files.state())
            .is_some_and(|s| s.enabled);
        if enabled {
            self.start();
        }
    }

    fn start(&self) {
        self.stop();
        let handle = self.clone();
        *lock(&self.inner.task) = Some(tokio::spawn(tunnel::run(handle)));
    }

    /// Stop the tunnel task.
    pub fn stop(&self) {
        if let Some(task) = lock(&self.inner.task).take() {
            task.abort();
        }
        *lock(&self.inner.link) = None;
        self.set_status(LinkState::Disabled, None);
    }

    pub(crate) fn set_status(&self, state: LinkState, error: Option<String>) {
        let mut status = lock(&self.inner.status);
        if state == LinkState::Online && status.state != LinkState::Online {
            status.connected_since = Some(unix_now());
        } else if state != LinkState::Online {
            status.connected_since = None;
        }
        status.state = state;
        if error.is_some() || state == LinkState::Online {
            status.last_error = error;
        }
    }

    pub(crate) fn link(&self) -> Option<tunnel::Link> {
        lock(&self.inner.link).clone()
    }

    pub(crate) fn set_link(&self, link: Option<tunnel::Link>) {
        *lock(&self.inner.link) = link;
    }

    /// Subscribe to device revocations (device ids).
    pub(crate) fn revocations(&self) -> broadcast::Receiver<String> {
        self.inner.revoked.subscribe()
    }

    /// Close the device's live streams with `4403` (queued before any later
    /// control frame) and tell its sessions to stop.
    pub(crate) fn notify_revoked(&self, device_id: &str) {
        for (device, stream_id, link) in lock(&self.inner.live).iter() {
            if device == device_id {
                link.send(&crate::relay_proto::frame::Frame::close(
                    *stream_id, 4403, "revoked",
                ));
            }
        }
        let _ = self.inner.revoked.send(device_id.to_string());
    }

    pub(crate) fn register_live(&self, device_id: &str, stream_id: u32, link: &tunnel::Link) {
        lock(&self.inner.live).push((device_id.to_string(), stream_id, link.clone()));
    }

    pub(crate) fn unregister_live(&self, stream_id: u32, link: &tunnel::Link) {
        lock(&self.inner.live).retain(|(_, id, l)| !(*id == stream_id && l.same(link)));
    }

    /// Record a failed handshake for `token_id`; true while the token is throttled (≥5/min).
    pub(crate) fn handshake_throttled(&self, token_id: &str, record_failure: bool) -> bool {
        let mut map = lock(&self.inner.handshake_failures);
        let now = Instant::now();
        let entry = map.entry(token_id.to_string()).or_default();
        entry.retain(|at| now.duration_since(*at).as_secs() < 60);
        if record_failure {
            entry.push(now);
        }
        let throttled = entry.len() >= 5;
        if entry.is_empty() {
            map.remove(token_id);
        }
        throttled
    }

    /// `GET /api/v1/relay/status` body.
    pub fn status_json(&self) -> Value {
        let status = lock(&self.inner.status);
        let runtime = self.runtime();
        let file = runtime.as_ref().and_then(|rt| rt.files.state());
        let daemon_key = runtime
            .as_ref()
            .and_then(|rt| rt.files.static_key())
            .map(|key| b64url(&public_key(&key)));
        json!({
            "state": status.state.as_str(),
            "relay_url": file.as_ref().map(|f| f.relay_url.clone()),
            "machine_id": file.as_ref().map(|f| f.machine_id.clone()),
            "machine_name": file.as_ref().map(|f| f.machine_name.clone()),
            "daemon_key": daemon_key,
            "last_error": status.last_error,
            "connected_since": status.connected_since,
        })
    }

    /// Register with a relay (or reuse an existing registration), persist and start.
    pub async fn connect(
        &self,
        relay_url: &str,
        enroll_token: &str,
        name: &str,
    ) -> Result<(), RelayError> {
        let runtime = self.runtime().ok_or(RelayError::NotConfigured)?;
        let relay_url = register::normalize_relay_url(relay_url)?;
        let name = crate::relay_proto::pairing::sanitize_device_name(name);
        runtime
            .files
            .load_or_create_static_key()
            .map_err(|e| RelayError::Internal(e.to_string()))?;
        let existing = runtime.files.state().filter(|s| s.relay_url == relay_url);
        let machine_id = match (existing, runtime.files.machine_secret()) {
            (Some(state), Some(_)) => state.machine_id,
            _ => {
                let (machine_id, secret) =
                    register::register(&relay_url, enroll_token, &name).await?;
                runtime
                    .files
                    .save_machine_secret(&secret)
                    .map_err(|e| RelayError::Internal(e.to_string()))?;
                runtime
                    .db
                    .delete_all_relay_devices()
                    .map_err(|e| RelayError::Internal(e.to_string()))?;
                machine_id
            }
        };
        let file = RelayStateFile {
            relay_url,
            machine_id: machine_id.clone(),
            machine_name: name,
            enabled: true,
        };
        runtime
            .files
            .save_state(&file)
            .map_err(|e| RelayError::Internal(e.to_string()))?;
        tracing::info!(%machine_id, "relay: connected machine");
        self.start();
        Ok(())
    }

    /// Stop the tunnel; `forget` also unregisters and deletes all relay state.
    pub async fn disconnect(&self, forget: bool) -> Result<(), RelayError> {
        let runtime = self.runtime().ok_or(RelayError::NotConfigured)?;
        if forget {
            if let Some(link) = self.link() {
                let _ = link
                    .request(|req| crate::relay_proto::control::Control::UnregisterMachine { req })
                    .await;
            }
            self.stop();
            runtime
                .files
                .remove_all()
                .map_err(|e| RelayError::Internal(e.to_string()))?;
            runtime
                .db
                .delete_all_relay_devices()
                .map_err(|e| RelayError::Internal(e.to_string()))?;
            tracing::info!("relay: machine forgotten");
            return Ok(());
        }
        self.stop();
        if let Some(mut file) = runtime.files.state() {
            file.enabled = false;
            runtime
                .files
                .save_state(&file)
                .map_err(|e| RelayError::Internal(e.to_string()))?;
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "client_tests.rs"]
mod client_tests;
