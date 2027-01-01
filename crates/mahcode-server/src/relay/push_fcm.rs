//! FCM HTTP v1 delivery with an OAuth token of the service account.

use std::time::{Duration, Instant};

use jsonwebtoken::{Algorithm, EncodingKey, Header};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tokio::sync::Mutex;

use super::push::{Notice, result, safe_reason};
use crate::push_types::{PushStatus, RelayPushDevice, RelayPushResult};
use crate::relay_proto::ids::unix_now;

const DEFAULT_TOKEN_URI: &str = "https://oauth2.googleapis.com/token";
const DEFAULT_BASE_URL: &str = "https://fcm.googleapis.com";
const SCOPE: &str = "https://www.googleapis.com/auth/firebase.messaging";
const REQUEST_TIMEOUT: Duration = Duration::from_secs(10);
/// How long a failed token request answers for the ones that follow.
const FAILURE_TTL: Duration = Duration::from_secs(5);

/// The last answer of the token endpoint, and until when it holds.
type Access = Option<(Result<String, &'static str>, Instant)>;

/// The service account file (`MAHCODE_FCM_SERVICE_ACCOUNT_FILE`).
#[derive(Clone, Deserialize)]
pub struct FcmConfig {
    pub project_id: String,
    pub client_email: String,
    pub private_key: String,
    #[serde(default = "default_token_uri")]
    pub token_uri: String,
    #[serde(skip, default = "default_base_url")]
    pub base_url: String,
}

fn default_token_uri() -> String {
    DEFAULT_TOKEN_URI.to_string()
}

fn default_base_url() -> String {
    DEFAULT_BASE_URL.to_string()
}

impl FcmConfig {
    pub fn from_env() -> Option<Self> {
        let path =
            std::env::var_os("MAHCODE_FCM_SERVICE_ACCOUNT_FILE").filter(|v| !v.is_empty())?;
        let parsed = std::fs::read(path)
            .map_err(|error| error.to_string())
            // The parse error may quote the file, which holds the key.
            .and_then(|raw| {
                serde_json::from_slice(&raw).map_err(|_| "not a service account file".to_string())
            });
        match parsed {
            Ok(config) => Some(config),
            Err(error) => {
                tracing::warn!(%error, "relay push: cannot use MAHCODE_FCM_SERVICE_ACCOUNT_FILE");
                None
            }
        }
    }
}

#[derive(Serialize)]
struct Claims<'a> {
    iss: &'a str,
    scope: &'a str,
    aud: &'a str,
    iat: i64,
    exp: i64,
}

#[derive(Deserialize)]
struct TokenResponse {
    access_token: String,
    #[serde(default)]
    expires_in: u64,
}

pub struct FcmClient {
    config: FcmConfig,
    key: EncodingKey,
    http: reqwest::Client,
    access: Mutex<Access>,
}

impl FcmClient {
    pub fn new(config: FcmConfig) -> Result<Self, String> {
        Self::with_timeout(config, REQUEST_TIMEOUT)
    }

    pub(crate) fn with_timeout(config: FcmConfig, timeout: Duration) -> Result<Self, String> {
        let key = EncodingKey::from_rsa_pem(config.private_key.as_bytes())
            .map_err(|_| "the FCM private key is not an RSA key in PEM form".to_string())?;
        let http = reqwest::Client::builder()
            .timeout(timeout)
            .build()
            .map_err(|e| e.to_string())?;
        Ok(Self {
            config,
            key,
            http,
            access: Mutex::new(None),
        })
    }

    /// One request at a time; those waiting for it take its answer, a
    /// failure included, so that a hanging endpoint is waited for once.
    async fn access_token(&self) -> Result<String, &'static str> {
        let mut cached = self.access.lock().await;
        if let Some((answer, until)) = cached.as_ref()
            && Instant::now() < *until
        {
            return answer.clone();
        }
        let (answer, lifetime) = match self.request_token().await {
            Ok((token, lifetime)) => (Ok(token), lifetime),
            Err(reason) => (Err(reason), FAILURE_TTL),
        };
        *cached = Some((answer.clone(), Instant::now() + lifetime));
        answer
    }

    async fn request_token(&self) -> Result<(String, Duration), &'static str> {
        let now = unix_now();
        let claims = Claims {
            iss: &self.config.client_email,
            scope: SCOPE,
            aud: &self.config.token_uri,
            iat: now,
            exp: now + 3600,
        };
        let assertion = jsonwebtoken::encode(&Header::new(Algorithm::RS256), &claims, &self.key)
            .map_err(|_| "signing_failed")?;
        // Both values are URL-safe except the colons of the grant type.
        let form = format!(
            "grant_type=urn%3Aietf%3Aparams%3Aoauth%3Agrant-type%3Ajwt-bearer&assertion={assertion}"
        );
        let response = self
            .http
            .post(&self.config.token_uri)
            .header("content-type", "application/x-www-form-urlencoded")
            .body(form)
            .send()
            .await
            .map_err(|_| "oauth_unreachable")?;
        if !response.status().is_success() {
            return Err("oauth_refused");
        }
        let body: TokenResponse = response.json().await.map_err(|_| "oauth_bad_response")?;
        let lifetime = body.expires_in.saturating_sub(60).max(10);
        Ok((body.access_token, Duration::from_secs(lifetime)))
    }

    pub async fn send(&self, device: &RelayPushDevice, notice: &Notice<'_>) -> RelayPushResult {
        let access = match self.access_token().await {
            Ok(token) => token,
            Err(reason) => {
                tracing::warn!(reason, "relay push: no FCM access token");
                return result(&device.id, PushStatus::Failed, Some(reason));
            }
        };
        let tag = notice.collapse_id();
        let payload = serde_json::json!({
            "message": {
                "token": device.token,
                "notification": { "title": device.title, "body": notice.kind.body() },
                "data": {
                    "session_id": notice.session_id,
                    "kind": notice.kind.as_str(),
                    "machine_id": notice.machine_id,
                },
                "android": {
                    "priority": "high",
                    "ttl": "86400s",
                    "notification": { "channel_id": "sessions", "tag": tag },
                },
            }
        });
        let sent = self
            .http
            .post(format!(
                "{}/v1/projects/{}/messages:send",
                self.config.base_url, self.config.project_id
            ))
            .bearer_auth(&access)
            .json(&payload)
            .send()
            .await;
        let response = match sent {
            Ok(response) => response,
            Err(error) => {
                tracing::warn!(error = %error.without_url(), "relay push: FCM unreachable");
                return result(&device.id, PushStatus::Failed, Some("transport_error"));
            }
        };
        let status = response.status().as_u16();
        if response.status().is_success() {
            return result(&device.id, PushStatus::Sent, None);
        }
        if status == 401 {
            *self.access.lock().await = None;
        }
        let body: Value = response.json().await.unwrap_or(Value::Null);
        let code = body["error"]["details"]
            .as_array()
            .and_then(|details| details.iter().find_map(|d| d["errorCode"].as_str()))
            .or_else(|| body["error"]["status"].as_str());
        let reason = safe_reason(code);
        tracing::info!(device_id = %device.id, status, %reason, "relay push: FCM refused");
        // Only this code says the token is gone; a plain 404 may be our project id.
        let outcome = if reason == "UNREGISTERED" {
            PushStatus::InvalidToken
        } else {
            PushStatus::Failed
        };
        result(&device.id, outcome, Some(&reason))
    }
}
