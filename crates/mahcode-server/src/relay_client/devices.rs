//! Paired-device listing and revocation (design §6.4).

use serde_json::{Value, json};

use super::{RelayError, RelayHandle};
use crate::relay_proto::control::Control;
use crate::relay_proto::noise::fingerprint;

impl RelayHandle {
    /// `GET /api/v1/relay/devices`; `current` marks the caller's device.
    pub fn list_devices(&self, current: Option<&str>) -> Result<Vec<Value>, RelayError> {
        let runtime = self.runtime().ok_or(RelayError::NotConfigured)?;
        let devices = runtime
            .db
            .list_relay_devices()
            .map_err(|e| RelayError::Internal(e.to_string()))?;
        Ok(devices
            .into_iter()
            .map(|device| {
                json!({
                    "id": device.id,
                    "name": device.name,
                    "platform": device.platform,
                    "fingerprint": fingerprint(&device.public_key),
                    "created_at": device.created_at,
                    "last_seen_at": device.last_seen_at,
                    "current": current == Some(device.id.as_str()),
                })
            })
            .collect())
    }

    /// Delete a device, close its live streams and revoke its relay token.
    pub async fn revoke_device(&self, id: &str) -> Result<(), RelayError> {
        let runtime = self.runtime().ok_or(RelayError::NotConfigured)?;
        let device = runtime
            .db
            .delete_relay_device(id)
            .map_err(|e| RelayError::Internal(e.to_string()))?
            .ok_or(RelayError::NotFound)?;
        self.notify_revoked(&device.id);
        tracing::info!(device_id = %device.id, device = %device.name, fingerprint = %fingerprint(&device.public_key), "relay: device revoked");
        if let Some(link) = self.link() {
            let token_id = device.token_id;
            if let Err(error) = link
                .request(|req| Control::RevokeClientToken { req, token_id })
                .await
            {
                tracing::warn!(%error, "relay: token revocation deferred to next reconnect");
            }
        }
        Ok(())
    }
}
