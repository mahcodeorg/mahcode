//! APNs delivery: HTTP/2 with a provider token signed by the `.p8` key.

use std::sync::Mutex;
use std::time::{Duration, Instant};

use jsonwebtoken::{Algorithm, EncodingKey, Header};
use serde::{Deserialize, Serialize};

use super::push::{Notice, result, safe_reason};
use crate::push_types::{PushEnvironment, PushStatus, RelayPushDevice, RelayPushResult};
use crate::relay_proto::ids::unix_now;

const PRODUCTION_URL: &str = "https://api.push.apple.com";
const SANDBOX_URL: &str = "https://api.sandbox.push.apple.com";
/// Apple wants a provider token renewed at most every 20 and at least every 60 minutes.
const JWT_TTL: Duration = Duration::from_secs(45 * 60);
const JWT_MIN_AGE: Duration = Duration::from_secs(20 * 60);
const EXPIRATION_SECS: i64 = 24 * 60 * 60;
const REQUEST_TIMEOUT: Duration = Duration::from_secs(10);

/// `MAHCODE_APNS_KEY_FILE`, `_KEY_ID`, `_TEAM_ID`.
#[derive(Clone)]
pub struct ApnsConfig {
    pub key_pem: Vec<u8>,
    pub key_id: String,
    pub team_id: String,
    pub production_url: String,
    pub sandbox_url: String,
}

impl ApnsConfig {
    pub fn new(key_pem: Vec<u8>, key_id: String, team_id: String) -> Self {
        Self {
            key_pem,
            key_id,
            team_id,
            production_url: PRODUCTION_URL.to_string(),
            sandbox_url: SANDBOX_URL.to_string(),
        }
    }

    /// `None` when no key file is named, or the configuration is unusable.
    pub fn from_env() -> Option<Self> {
        let path = std::env::var_os("MAHCODE_APNS_KEY_FILE").filter(|v| !v.is_empty())?;
        let var = |name: &str| {
            std::env::var(name)
                .ok()
                .map(|value| value.trim().to_string())
                .filter(|value| !value.is_empty())
        };
        let (Some(key_id), Some(team_id)) =
            (var("MAHCODE_APNS_KEY_ID"), var("MAHCODE_APNS_TEAM_ID"))
        else {
            tracing::warn!("relay push: MAHCODE_APNS_KEY_ID and MAHCODE_APNS_TEAM_ID are required");
            return None;
        };
        match std::fs::read(path) {
            Ok(key_pem) => Some(Self::new(key_pem, key_id, team_id)),
            Err(error) => {
                tracing::warn!(%error, "relay push: cannot read MAHCODE_APNS_KEY_FILE");
                None
            }
        }
    }
}

#[derive(Serialize)]
struct Claims<'a> {
    iss: &'a str,
    iat: i64,
}

#[derive(Deserialize)]
struct ErrorBody {
    reason: Option<String>,
}

enum Attempt {
    Sent,
    /// HTTP status and Apple's reason.
    Refused(u16, String),
    Unreachable,
}

pub struct ApnsClient {
    config: ApnsConfig,
    key: EncodingKey,
    http: reqwest::Client,
    jwt: Mutex<Option<(String, Instant)>>,
}

/// The client builder; APNs speaks HTTP/2 only, negotiated by ALPN.
pub(crate) fn http_builder() -> reqwest::ClientBuilder {
    reqwest::Client::builder().timeout(REQUEST_TIMEOUT)
}

impl ApnsClient {
    pub fn new(config: ApnsConfig) -> Result<Self, String> {
        let http = http_builder().build().map_err(|e| e.to_string())?;
        Self::with_http(config, http)
    }

    pub(crate) fn with_http(config: ApnsConfig, http: reqwest::Client) -> Result<Self, String> {
        let key = EncodingKey::from_ec_pem(&config.key_pem)
            .map_err(|_| "the APNs key is not an EC private key in PEM form".to_string())?;
        Ok(Self {
            config,
            key,
            http,
            jwt: Mutex::new(None),
        })
    }

    fn provider_token(&self) -> Option<String> {
        let mut cached = self
            .jwt
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some((token, at)) = cached.as_ref()
            && at.elapsed() < JWT_TTL
        {
            return Some(token.clone());
        }
        let mut header = Header::new(Algorithm::ES256);
        header.kid = Some(self.config.key_id.clone());
        let claims = Claims {
            iss: &self.config.team_id,
            iat: unix_now(),
        };
        let token = jsonwebtoken::encode(&header, &claims, &self.key).ok()?;
        *cached = Some((token.clone(), Instant::now()));
        Some(token)
    }

    fn expire_provider_token(&self) {
        let mut cached = self
            .jwt
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if cached
            .as_ref()
            .is_some_and(|(_, at)| at.elapsed() >= JWT_MIN_AGE)
        {
            *cached = None;
        }
    }

    async fn attempt(
        &self,
        device: &RelayPushDevice,
        notice: &Notice<'_>,
        environment: PushEnvironment,
        jwt: &str,
    ) -> Attempt {
        let base = match environment {
            PushEnvironment::Production => &self.config.production_url,
            PushEnvironment::Sandbox => &self.config.sandbox_url,
        };
        let payload = serde_json::json!({
            "aps": {
                "alert": { "title": device.title, "body": notice.kind.body() },
                "sound": "default",
                "thread-id": notice.session_id,
            },
            "session_id": notice.session_id,
            "kind": notice.kind.as_str(),
            "machine_id": notice.machine_id,
        });
        let sent = self
            .http
            .post(format!("{base}/3/device/{}", device.token))
            .bearer_auth(jwt)
            .header("apns-topic", &device.app_id)
            .header("apns-push-type", "alert")
            .header("apns-priority", "10")
            .header(
                "apns-collapse-id",
                format!("{}-{}", notice.session_id, notice.kind.as_str()),
            )
            .header("apns-expiration", unix_now() + EXPIRATION_SECS)
            .json(&payload)
            .send()
            .await;
        match sent {
            Ok(response) if response.status().is_success() => Attempt::Sent,
            Ok(response) => {
                let status = response.status().as_u16();
                let body = response.json::<ErrorBody>().await.ok();
                Attempt::Refused(status, safe_reason(body.and_then(|b| b.reason).as_deref()))
            }
            Err(error) => {
                // The URL holds the token.
                tracing::warn!(error = %error.without_url(), "relay push: APNs unreachable");
                Attempt::Unreachable
            }
        }
    }

    /// Send to the device's environment. `BadDeviceToken` can mean the other
    /// environment, so that one is tried before the token counts as dead.
    /// Nothing that is a fault of our key or setup ever drops a device.
    pub async fn send(&self, device: &RelayPushDevice, notice: &Notice<'_>) -> RelayPushResult {
        let Some(jwt) = self.provider_token() else {
            return result(&device.id, PushStatus::Failed, Some("signing_failed"));
        };
        let mut environment = device.environment;
        let mut outcome = self.attempt(device, notice, environment, &jwt).await;
        let retried =
            matches!(&outcome, Attempt::Refused(400, reason) if reason == "BadDeviceToken");
        if retried {
            environment = environment.other();
            outcome = self.attempt(device, notice, environment, &jwt).await;
        }
        match outcome {
            Attempt::Sent => RelayPushResult {
                environment: retried.then_some(environment),
                ..result(&device.id, PushStatus::Sent, None)
            },
            Attempt::Unreachable => result(&device.id, PushStatus::Failed, Some("transport_error")),
            Attempt::Refused(status, reason) => {
                let dead = status == 410
                    || (status == 400
                        && matches!(reason.as_str(), "BadDeviceToken" | "Unregistered"));
                if reason == "ExpiredProviderToken" {
                    self.expire_provider_token();
                }
                tracing::info!(device_id = %device.id, status, %reason, "relay push: APNs refused");
                let outcome = if dead {
                    PushStatus::InvalidToken
                } else {
                    PushStatus::Failed
                };
                result(&device.id, outcome, Some(&reason))
            }
        }
    }
}
