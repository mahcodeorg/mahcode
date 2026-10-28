//! Sign in with ChatGPT credentials for the documented open-source plan flow.
//!
//! This module deliberately stores app-owned OAuth credentials, never reads
//! Codex CLI state, and only grants inference access when the direct-use scope
//! was returned by OpenAI.

use std::{
    path::PathBuf,
    time::{SystemTime, UNIX_EPOCH},
};

use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use jsonwebtoken::{Algorithm, DecodingKey, Validation, decode, decode_header};
use reqwest::Client;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpListener,
};
use url::form_urlencoded;
use uuid::Uuid;

const AUTH_ENDPOINT: &str = "https://auth.openai.com/api/accounts/authorize";
const TOKEN_ENDPOINT: &str = "https://auth.openai.com/api/accounts/oauth/token";
const JWKS_ENDPOINT: &str = "https://auth.openai.com/.well-known/jwks.json";
const RESOURCE: &str = "https://api.openai.com/v1";
const REQUIRED_SCOPE: &str = "chatgpt.tokens.use.direct";
const CALLBACK_PATH: &str = "/auth/callback";

/// Return the path used for mahcode's private per-user configuration.
pub fn default_config_dir() -> PathBuf {
    std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".config")))
        .unwrap_or_else(|| std::env::temp_dir().join("mahcode-config"))
        .join("mahcode")
}

#[derive(Debug, thiserror::Error)]
pub enum ChatGptAuthError {
    #[error("ChatGPT sign-in failed: {0}")]
    Message(String),
    #[error("HTTP error: {0}")]
    Http(#[from] reqwest::Error),
    #[error("credential file error: {0}")]
    Io(#[from] std::io::Error),
    #[error("credential JSON error: {0}")]
    Json(#[from] serde_json::Error),
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ChatGptCredentials {
    pub client_id: String,
    pub ext_agent_host_id: String,
    pub subject: String,
    pub email: Option<String>,
    pub id_token: String,
    pub access_token: String,
    pub refresh_token: String,
    pub scopes: Vec<String>,
    pub expires_at: u64,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
pub struct CatalogModel {
    pub slug: String,
    #[serde(default)]
    pub display_name: String,
}

#[derive(Deserialize)]
struct ModelCatalogResponse {
    models: Vec<ModelCatalogEntry>,
}

#[derive(Deserialize)]
struct ModelCatalogEntry {
    slug: String,
    #[serde(default)]
    display_name: String,
    #[serde(default)]
    visibility: String,
}

#[derive(Deserialize)]
struct TokenResponse {
    access_token: String,
    refresh_token: String,
    id_token: Option<String>,
    expires_in: u64,
    scope: String,
}

#[derive(Deserialize)]
struct IdClaims {
    iss: String,
    sub: String,
    aud: serde_json::Value,
    exp: u64,
    nonce: Option<String>,
    email: Option<String>,
}

#[derive(Deserialize)]
struct Jwks {
    keys: Vec<jsonwebtoken::jwk::Jwk>,
}

#[derive(Deserialize)]
struct CallbackQuery {
    code: Option<String>,
    state: Option<String>,
    client_id: Option<String>,
    error: Option<String>,
}

pub struct LoginAttempt {
    listener: TcpListener,
    redirect_uri: String,
    state: String,
    nonce: String,
    verifier: String,
    client_id: String,
    host_id: String,
    expected_subject: Option<String>,
    credentials_path: PathBuf,
}

/// Pending browser authorization. Caller opens `authorization_url` then calls
/// [`LoginAttempt::finish`] to receive the credentials after callback checks.
pub struct LoginStart {
    pub authorization_url: String,
    attempt: LoginAttempt,
}

impl LoginStart {
    pub async fn finish(self) -> Result<ChatGptCredentials, ChatGptAuthError> {
        let callback = receive_callback(self.attempt.listener).await?;
        if callback.state.as_deref() != Some(&self.attempt.state) {
            return Err(ChatGptAuthError::Message(
                "OAuth state did not match; sign-in was rejected".into(),
            ));
        }
        if let Some(error) = callback.error {
            return Err(ChatGptAuthError::Message(format!(
                "authorization was denied: {error}"
            )));
        }
        let code = callback.code.ok_or_else(|| {
            ChatGptAuthError::Message("authorization callback did not contain a code".into())
        })?;
        let client_id = callback
            .client_id
            .unwrap_or_else(|| self.attempt.client_id.clone());
        if self.attempt.client_id != "dynamic_agent_client" && client_id != self.attempt.client_id {
            return Err(ChatGptAuthError::Message(
                "authorization returned a different client ID than requested".into(),
            ));
        }
        if client_id == "dynamic_agent_client" {
            return Err(ChatGptAuthError::Message(
                "new registration callback omitted the issued client ID".into(),
            ));
        }
        let response: TokenResponse = Client::new()
            .post(TOKEN_ENDPOINT)
            .form(&[
                ("grant_type", "authorization_code"),
                ("client_id", client_id.as_str()),
                ("code", code.as_str()),
                ("code_verifier", self.attempt.verifier.as_str()),
                ("redirect_uri", self.attempt.redirect_uri.as_str()),
                ("resource", RESOURCE),
            ])
            .send()
            .await?
            .error_for_status()?
            .json()
            .await?;
        let scopes: Vec<String> = response
            .scope
            .split_whitespace()
            .map(str::to_owned)
            .collect();
        if !scopes.iter().any(|scope| scope == REQUIRED_SCOPE) {
            return Err(ChatGptAuthError::Message("this account did not grant chatgpt.tokens.use.direct; subscription inference is unavailable for this sign-in".into()));
        }
        let id_token = response
            .id_token
            .ok_or_else(|| ChatGptAuthError::Message("token response omitted id_token".into()))?;
        let claims = validate_id_token(&id_token, &client_id, &self.attempt.nonce).await?;
        if self
            .attempt
            .expected_subject
            .as_deref()
            .is_some_and(|subject| subject != claims.sub)
        {
            return Err(ChatGptAuthError::Message(
                "the signed-in account does not match the account being reauthorized".into(),
            ));
        }
        let credentials = ChatGptCredentials {
            client_id,
            ext_agent_host_id: self.attempt.host_id,
            subject: claims.sub,
            email: claims.email,
            id_token,
            access_token: response.access_token,
            refresh_token: response.refresh_token,
            scopes,
            expires_at: now_seconds() + response.expires_in,
        };
        write_credentials(&self.attempt.credentials_path, &credentials)?;
        Ok(credentials)
    }
}

/// Start an OAuth authorization attempt using a loopback callback and PKCE.
pub async fn begin_login(config_dir: PathBuf) -> Result<LoginStart, ChatGptAuthError> {
    let credentials_path = config_dir.join("chatgpt-auth.json");
    let existing = read_credentials(&credentials_path)?;
    let host_id_path = config_dir.join("chatgpt-host-id");
    let host_id = if let Ok(value) = std::fs::read_to_string(&host_id_path) {
        value.trim().to_string()
    } else {
        let value = format!("urn:uuid:{}", Uuid::new_v4());
        write_private_atomic(&host_id_path, value.as_bytes())?;
        value
    };
    let listener = TcpListener::bind(("127.0.0.1", 0)).await?;
    let port = listener.local_addr()?.port();
    let redirect_uri = format!("http://127.0.0.1:{port}{CALLBACK_PATH}");
    let state = Uuid::new_v4().to_string();
    let nonce = Uuid::new_v4().to_string();
    let verifier = format!("{}{}", Uuid::new_v4().simple(), Uuid::new_v4().simple());
    let challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()));
    let client_id = existing
        .as_ref()
        .map_or("dynamic_agent_client", |c| c.client_id.as_str());
    let mut query = vec![
        ("client_id", client_id.to_string()),
        ("response_type", "code".into()),
        ("redirect_uri", redirect_uri.clone()),
        (
            "scope",
            "openid profile email offline_access resource.invoke chatgpt.tokens.use.direct".into(),
        ),
        ("resource", RESOURCE.into()),
        ("state", state.clone()),
        ("nonce", nonce.clone()),
        ("code_challenge_method", "S256".into()),
        ("code_challenge", challenge),
        ("ext_agent_host_id", host_id.clone()),
    ];
    if client_id == "dynamic_agent_client" {
        query.push(("agent_name_hint", "mahcode".into()));
    } else if let Some(credentials) = existing.as_ref() {
        query.push(("id_token_hint", credentials.id_token.clone()));
        if let Some(email) = credentials.email.as_ref() {
            query.push(("login_hint", email.clone()));
        }
    }
    let encoded = form_urlencoded::Serializer::new(String::new())
        .extend_pairs(query)
        .finish();
    Ok(LoginStart {
        authorization_url: format!("{AUTH_ENDPOINT}?{encoded}"),
        attempt: LoginAttempt {
            listener,
            redirect_uri,
            state,
            nonce,
            verifier,
            client_id: client_id.to_string(),
            host_id,
            expected_subject: existing
                .as_ref()
                .map(|credentials| credentials.subject.clone()),
            credentials_path,
        },
    })
}

/// Read status without exposing or logging credential material.
pub fn credential_status(
    config_dir: &std::path::Path,
) -> Result<Option<(String, bool)>, ChatGptAuthError> {
    let Some(credentials) = read_credentials(&config_dir.join("chatgpt-auth.json"))? else {
        return Ok(None);
    };
    Ok(Some((
        credentials
            .email
            .unwrap_or_else(|| "signed-in account".into()),
        credentials.scopes.iter().any(|s| s == REQUIRED_SCOPE),
    )))
}

pub fn logout(config_dir: &std::path::Path) -> Result<bool, ChatGptAuthError> {
    let path = config_dir.join("chatgpt-auth.json");
    match std::fs::remove_file(path) {
        Ok(()) => Ok(true),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e.into()),
    }
}

/// Get an access token, refreshing and atomically replacing the complete
/// rotating credential set when the stored access token is near expiry.
pub async fn access_token(config_dir: &std::path::Path) -> Result<String, ChatGptAuthError> {
    static REFRESH_LOCK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
    let _guard = REFRESH_LOCK.lock().await;
    let path = config_dir.join("chatgpt-auth.json");
    let mut credentials = read_credentials(&path)?.ok_or_else(|| {
        ChatGptAuthError::Message("no ChatGPT credentials; run `mahcode auth login`".into())
    })?;
    if !credentials.scopes.iter().any(|s| s == REQUIRED_SCOPE) {
        return Err(ChatGptAuthError::Message("stored ChatGPT authorization lacks chatgpt.tokens.use.direct; sign in again and grant plan inference".into()));
    }
    if credentials.expires_at > now_seconds() + 60 {
        return Ok(credentials.access_token);
    }
    let response: TokenResponse = Client::new()
        .post(TOKEN_ENDPOINT)
        .form(&[
            ("grant_type", "refresh_token"),
            ("client_id", credentials.client_id.as_str()),
            ("refresh_token", credentials.refresh_token.as_str()),
            ("resource", RESOURCE),
        ])
        .send()
        .await?
        .error_for_status()?
        .json()
        .await?;
    let scopes: Vec<String> = response
        .scope
        .split_whitespace()
        .map(str::to_owned)
        .collect();
    if !scopes.iter().any(|scope| scope == REQUIRED_SCOPE) {
        return Err(ChatGptAuthError::Message(
            "refreshed credentials no longer include chatgpt.tokens.use.direct".into(),
        ));
    }
    credentials.access_token = response.access_token;
    credentials.refresh_token = response.refresh_token;
    credentials.expires_at = now_seconds() + response.expires_in;
    credentials.scopes = scopes;
    // Keep the previously validated ID token for account hinting. Refresh ID
    // tokens have no fresh login nonce to validate against in this flow.
    write_credentials(&path, &credentials)?;
    Ok(credentials.access_token)
}

/// Fetch the account-specific display catalog without changing local config.
pub async fn list_models(
    config_dir: &std::path::Path,
) -> Result<Vec<CatalogModel>, ChatGptAuthError> {
    let token = access_token(config_dir).await?;
    let response: ModelCatalogResponse = Client::new()
        .get("https://api.openai.com/v1/models")
        .bearer_auth(token)
        .send()
        .await?
        .error_for_status()?
        .json()
        .await?;
    Ok(response
        .models
        .into_iter()
        .filter(|model| model.visibility == "list")
        .map(|model| CatalogModel {
            slug: model.slug,
            display_name: model.display_name,
        })
        .collect())
}

async fn receive_callback(listener: TcpListener) -> Result<CallbackQuery, ChatGptAuthError> {
    let (mut stream, peer) = listener.accept().await?;
    if !peer.ip().is_loopback() {
        return Err(ChatGptAuthError::Message(
            "OAuth callback was not from loopback".into(),
        ));
    }
    let mut request = vec![0; 16_384];
    let read = stream.read(&mut request).await?;
    let request = String::from_utf8_lossy(&request[..read]);
    let target = request
        .lines()
        .next()
        .and_then(|line| line.split_whitespace().nth(1))
        .ok_or_else(|| ChatGptAuthError::Message("malformed OAuth callback".into()))?;
    let (path, query) = target.split_once('?').unwrap_or((target, ""));
    let html =
        "<!doctype html><title>mahcode sign-in</title><p>Sign-in received. Return to mahcode.</p>";
    let response = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{html}",
        html.len()
    );
    stream.write_all(response.as_bytes()).await?;
    if path != CALLBACK_PATH {
        return Err(ChatGptAuthError::Message(
            "unexpected OAuth callback path".into(),
        ));
    }
    let mut values = CallbackQuery {
        code: None,
        state: None,
        client_id: None,
        error: None,
    };
    for (key, value) in form_urlencoded::parse(query.as_bytes()) {
        match key.as_ref() {
            "code" => values.code = Some(value.into_owned()),
            "state" => values.state = Some(value.into_owned()),
            "client_id" => values.client_id = Some(value.into_owned()),
            "error" => values.error = Some(value.into_owned()),
            _ => {}
        }
    }
    Ok(values)
}

async fn validate_id_token(
    token: &str,
    client_id: &str,
    nonce: &str,
) -> Result<IdClaims, ChatGptAuthError> {
    let header = decode_header(token)
        .map_err(|e| ChatGptAuthError::Message(format!("invalid ID token header: {e}")))?;
    if header.alg != Algorithm::RS256 {
        return Err(ChatGptAuthError::Message(
            "ID token uses an unsupported signing algorithm".into(),
        ));
    }
    let jwks: Jwks = Client::new()
        .get(JWKS_ENDPOINT)
        .send()
        .await?
        .error_for_status()?
        .json()
        .await?;
    let key = jwks
        .keys
        .iter()
        .find(|key| key.common.key_id.as_deref() == header.kid.as_deref())
        .ok_or_else(|| {
            ChatGptAuthError::Message("ID token signing key was not found in OpenAI JWKS".into())
        })?;
    let key = DecodingKey::from_jwk(key)
        .map_err(|e| ChatGptAuthError::Message(format!("invalid OpenAI JWKS key: {e}")))?;
    let mut validation = Validation::new(Algorithm::RS256);
    validation.set_issuer(&["https://auth.openai.com"]);
    validation.set_audience(&[client_id]);
    validation.validate_exp = true;
    let claims = decode::<IdClaims>(token, &key, &validation)
        .map_err(|e| ChatGptAuthError::Message(format!("ID token validation failed: {e}")))?
        .claims;
    if claims.iss != "https://auth.openai.com"
        || !audience_contains(&claims.aud, client_id)
        || claims.exp <= now_seconds()
        || claims.nonce.as_deref() != Some(nonce)
    {
        return Err(ChatGptAuthError::Message(
            "ID token issuer, audience, expiration, or nonce validation failed".into(),
        ));
    }
    Ok(claims)
}

fn audience_contains(aud: &serde_json::Value, expected: &str) -> bool {
    aud.as_str() == Some(expected)
        || aud
            .as_array()
            .is_some_and(|values| values.iter().any(|v| v.as_str() == Some(expected)))
}

fn read_credentials(
    path: &std::path::Path,
) -> Result<Option<ChatGptCredentials>, ChatGptAuthError> {
    #[cfg(unix)]
    if let Ok(metadata) = std::fs::metadata(path) {
        use std::os::unix::fs::PermissionsExt;
        if metadata.permissions().mode() & 0o077 != 0 {
            return Err(std::io::Error::new(
                std::io::ErrorKind::PermissionDenied,
                "credential file must not be accessible by group or others",
            )
            .into());
        }
    }
    match std::fs::read(path) {
        Ok(bytes) => Ok(Some(serde_json::from_slice(&bytes)?)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e.into()),
    }
}

fn write_credentials(
    path: &std::path::Path,
    credentials: &ChatGptCredentials,
) -> Result<(), ChatGptAuthError> {
    write_private_atomic(path, &serde_json::to_vec_pretty(credentials)?)?;
    Ok(())
}

fn write_private_atomic(path: &std::path::Path, contents: &[u8]) -> Result<(), std::io::Error> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let temp = path.with_extension(format!("tmp-{}", Uuid::new_v4()));
    #[cfg(unix)]
    use std::os::unix::fs::OpenOptionsExt;
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    options.mode(0o600);
    use std::io::Write;
    let mut file = options.open(&temp)?;
    file.write_all(contents)?;
    file.sync_all()?;
    std::fs::rename(&temp, path)?;
    Ok(())
}

fn now_seconds() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

#[cfg(test)]
#[path = "chatgpt_auth_tests.rs"]
mod tests;
