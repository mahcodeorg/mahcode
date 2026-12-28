//! Pairing windows: creation, long-poll state, typed-SAS decisions (design §7).

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::Duration;

use serde_json::{Value, json};
use tokio::sync::{oneshot, watch};

use super::{RelayError, RelayHandle, lock};
use crate::relay_proto::control::Control;
use crate::relay_proto::ids::{
    b64url, constant_time_eq, new_pairing_code, new_secret, new_short_id, unix_now,
};
use crate::relay_proto::noise::public_key;
use crate::relay_proto::pairing::{PAIRING_TTL_SECS, PairLink, gate_hash};

const MAX_SAS_ATTEMPTS: u32 = 3;

/// Pairing lifecycle.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PairState {
    /// Waiting for a device.
    Waiting,
    /// A device presented the code; waiting for the human.
    PendingApproval,
    /// Device added.
    Approved,
    /// Rejected by the human or too many SAS mismatches.
    Rejected,
    /// TTL elapsed.
    Expired,
    /// Stream lost or relay error.
    Failed,
}

impl PairState {
    /// Wire text.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Waiting => "waiting",
            Self::PendingApproval => "pending_approval",
            Self::Approved => "approved",
            Self::Rejected => "rejected",
            Self::Expired => "expired",
            Self::Failed => "failed",
        }
    }

    pub(super) fn is_final(self) -> bool {
        !matches!(self, Self::Waiting | Self::PendingApproval)
    }
}

pub(super) enum Decision {
    Approve,
    Reject,
    Expire,
}

pub(super) struct Pairing {
    pub(super) code: String,
    pub(super) approve_key: String,
    pub(super) expires_at: i64,
    pub(super) state: PairState,
    pub(super) device: Option<(String, String, String)>,
    pub(super) sas: Option<String>,
    pub(super) attempts_left: u32,
    pub(super) decision: Option<oneshot::Sender<Decision>>,
}

/// All pairing windows of this daemon.
pub struct Pairings {
    map: Mutex<HashMap<String, Pairing>>,
    changed: watch::Sender<u64>,
}

impl Default for Pairings {
    fn default() -> Self {
        Self {
            map: Mutex::new(HashMap::new()),
            changed: watch::channel(0).0,
        }
    }
}

impl Pairings {
    pub(super) fn update<T>(&self, id: &str, f: impl FnOnce(&mut Pairing) -> T) -> Option<T> {
        let result = lock(&self.map).get_mut(id).map(f);
        self.changed.send_modify(|version| *version += 1);
        result
    }

    fn view(&self, id: &str) -> Option<Value> {
        let map = lock(&self.map);
        let pairing = map.get(id)?;
        let (name, platform, fp) = pairing.device.clone().unzip3();
        Some(json!({
            "state": pairing.state.as_str(),
            "device_name": name,
            "platform": platform,
            "fingerprint": fp,
            "attempts_left": pairing.attempts_left,
            "expires_at": pairing.expires_at,
        }))
    }
}

trait Unzip3 {
    fn unzip3(self) -> (Option<String>, Option<String>, Option<String>);
}

impl Unzip3 for Option<(String, String, String)> {
    fn unzip3(self) -> (Option<String>, Option<String>, Option<String>) {
        match self {
            Some((a, b, c)) => (Some(a), Some(b), Some(c)),
            None => (None, None, None),
        }
    }
}

impl RelayHandle {
    /// Open a pairing window (`POST /api/v1/relay/pairings`).
    pub async fn create_pairing(&self) -> Result<Value, RelayError> {
        let runtime = self.runtime().ok_or(RelayError::NotConfigured)?;
        let file = runtime.files.state().ok_or(RelayError::NotConfigured)?;
        let key = runtime
            .files
            .static_key()
            .ok_or(RelayError::NotConfigured)?;
        let link = self.link().ok_or(RelayError::Offline)?;
        let (pairing_id, code, approve_key) = (new_short_id(), new_pairing_code(), new_secret());
        let expires_at = unix_now() + PAIRING_TTL_SECS;
        let gate = gate_hash(&file.machine_id, &code);
        let id = pairing_id.clone();
        link.request(|req| Control::OpenPairing {
            req,
            pairing_id: id,
            gate_hash: gate,
            expires_at,
        })
        .await?;
        let mut map = lock(&self.inner.pairings.map);
        map.retain(|_, p| p.expires_at > unix_now() - 600);
        map.insert(
            pairing_id.clone(),
            Pairing {
                code: code.clone(),
                approve_key: approve_key.clone(),
                expires_at,
                state: PairState::Waiting,
                device: None,
                sas: None,
                attempts_left: MAX_SAS_ATTEMPTS,
                decision: None,
            },
        );
        drop(map);
        let handle = self.clone();
        let id = pairing_id.clone();
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_secs(PAIRING_TTL_SECS as u64)).await;
            handle
                .finish_pairing(&id, PairState::Expired, Some(Decision::Expire))
                .await;
        });
        tracing::info!(%pairing_id, "relay: pairing window opened");
        let link_text = PairLink {
            relay: file.relay_url,
            machine: file.machine_id,
            name: file.machine_name.clone(),
            key: b64url(&public_key(&key)),
            code: code.clone(),
            exp: expires_at,
        }
        .to_link();
        Ok(json!({
            "pairing_id": pairing_id, "link": link_text, "code": code, "expires_at": expires_at,
            "approve_key": approve_key, "machine_name": file.machine_name,
        }))
    }

    /// Current state; waits up to `wait` seconds while the state is `waiting`.
    pub async fn pairing_state(&self, id: &str, wait: u64) -> Result<Value, RelayError> {
        let mut changes = self.inner.pairings.changed.subscribe();
        let deadline = tokio::time::Instant::now() + Duration::from_secs(wait.min(25));
        loop {
            let view = self.inner.pairings.view(id).ok_or(RelayError::NotFound)?;
            if view["state"] != "waiting" {
                return Ok(view);
            }
            if tokio::time::timeout_at(deadline, changes.changed())
                .await
                .is_err()
            {
                return Ok(view);
            }
        }
    }

    /// Approve (with the SAS typed by the human) or reject.
    pub async fn decide_pairing(
        &self,
        id: &str,
        approve_key: &str,
        approve: bool,
        sas: Option<&str>,
    ) -> Result<Value, RelayError> {
        let mut changes = self.inner.pairings.changed.subscribe();
        let result = self.inner.pairings.update(id, |p| {
            if !constant_time_eq(p.approve_key.as_bytes(), approve_key.as_bytes()) {
                return Err(RelayError::Forbidden);
            }
            if p.state != PairState::PendingApproval {
                return Err(RelayError::WrongState(p.state.as_str()));
            }
            if approve {
                let expected = p.sas.clone().unwrap_or_default();
                let typed: String = sas
                    .unwrap_or_default()
                    .chars()
                    .filter(char::is_ascii_digit)
                    .collect();
                if !constant_time_eq(expected.as_bytes(), typed.as_bytes()) {
                    p.attempts_left = p.attempts_left.saturating_sub(1);
                    if p.attempts_left > 0 {
                        return Err(RelayError::SasMismatch(p.attempts_left));
                    }
                    p.state = PairState::Rejected;
                    if let Some(tx) = p.decision.take() {
                        let _ = tx.send(Decision::Reject);
                    }
                    return Ok(());
                }
            }
            if let Some(tx) = p.decision.take() {
                let _ = tx.send(if approve {
                    Decision::Approve
                } else {
                    Decision::Reject
                });
            }
            Ok(())
        });
        result.ok_or(RelayError::NotFound)??;
        let deadline = tokio::time::Instant::now() + Duration::from_secs(15);
        loop {
            let view = self.inner.pairings.view(id).ok_or(RelayError::NotFound)?;
            let final_state = view["state"] != "pending_approval";
            if final_state
                || tokio::time::timeout_at(deadline, changes.changed())
                    .await
                    .is_err()
            {
                return Ok(json!({ "state": view["state"] }));
            }
        }
    }

    /// Cancel a pairing (`DELETE`).
    pub async fn cancel_pairing(&self, id: &str) -> Result<(), RelayError> {
        if self.inner.pairings.view(id).is_none() {
            return Err(RelayError::NotFound);
        }
        self.finish_pairing(id, PairState::Failed, Some(Decision::Reject))
            .await;
        Ok(())
    }

    pub(super) async fn finish_pairing(
        &self,
        id: &str,
        state: PairState,
        decision: Option<Decision>,
    ) {
        let changed = self.inner.pairings.update(id, |p| {
            if p.state.is_final() {
                return false;
            }
            p.state = state;
            if let (Some(tx), Some(decision)) = (p.decision.take(), decision) {
                let _ = tx.send(decision);
            }
            true
        });
        if changed == Some(true) {
            tracing::info!(pairing_id = %id, state = state.as_str(), "relay: pairing finished");
        }
        if let Some(link) = self.link() {
            let pairing_id = id.to_string();
            let _ = link
                .request(|req| Control::ClosePairing { req, pairing_id })
                .await;
        }
    }

    pub(super) fn check_pairing_active(&self, id: &str) -> Result<(), &'static str> {
        let mut map = lock(&self.inner.pairings.map);
        let Some(p) = map.get_mut(id) else {
            return Err("expired");
        };
        if p.state == PairState::Expired || p.expires_at <= unix_now() {
            if !p.state.is_final() {
                p.state = PairState::Expired;
            }
            return Err("expired");
        }
        if p.state == PairState::Rejected {
            return Err("rejected");
        }
        if p.state.is_final() {
            return Err("error");
        }
        Ok(())
    }

    /// Atomically verify the pairing is still active, insert the device row,
    /// and transition the pairing state to [`PairState::Approved`].
    pub(super) fn commit_approved_device(
        &self,
        id: &str,
        db: &crate::db::Database,
        record: &crate::db::RelayDeviceRecord,
    ) -> Result<(), &'static str> {
        let result = self.inner.pairings.update(id, |p| {
            if p.state == PairState::Expired || p.expires_at <= unix_now() {
                if !p.state.is_final() {
                    p.state = PairState::Expired;
                }
                return Err("expired");
            }
            if p.state == PairState::Rejected {
                return Err("rejected");
            }
            if p.state.is_final() {
                return Err("error");
            }
            db.insert_relay_device(record).map_err(|_| "error")?;
            p.state = PairState::Approved;
            Ok(())
        });
        result.unwrap_or(Err("expired"))
    }

    #[cfg(test)]
    pub(super) fn insert_test_pairing(&self, id: &str, state: PairState, expires_at: i64) {
        lock(&self.inner.pairings.map).insert(
            id.to_string(),
            Pairing {
                code: "123456".into(),
                approve_key: "key".into(),
                expires_at,
                state,
                device: None,
                sas: None,
                attempts_left: MAX_SAS_ATTEMPTS,
                decision: None,
            },
        );
    }

    #[cfg(test)]
    pub(super) fn test_pairing_state(&self, id: &str) -> Option<PairState> {
        lock(&self.inner.pairings.map).get(id).map(|p| p.state)
    }
}
