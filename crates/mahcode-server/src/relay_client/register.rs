//! Machine registration with a relay (`POST /v1/machines`).

use serde_json::{Value, json};

use super::RelayError;

/// Accept `https://…`, plus `http://localhost` / `http://127.0.0.1` for dev and tests.
pub fn normalize_relay_url(raw: &str) -> Result<String, RelayError> {
    let url = url::Url::parse(raw.trim())
        .map_err(|_| RelayError::BadRequest("invalid relay URL".into()))?;
    let local = matches!(url.host_str(), Some("localhost" | "127.0.0.1" | "[::1]"));
    let ok = url.scheme() == "https" || (url.scheme() == "http" && local);
    if !ok || url.query().is_some() || !url.username().is_empty() {
        return Err(RelayError::BadRequest("relay URL must be https://".into()));
    }
    Ok(url.as_str().trim_end_matches('/').to_string())
}

pub(crate) async fn register(
    relay_url: &str,
    enroll_token: &str,
    name: &str,
) -> Result<(String, String), RelayError> {
    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(20))
        .build()
        .map_err(|e| RelayError::Internal(e.to_string()))?;
    let response = client
        .post(format!("{relay_url}/v1/machines"))
        .bearer_auth(enroll_token.trim())
        .json(&json!({ "name": name }))
        .send()
        .await
        .map_err(|e| RelayError::Upstream(format!("cannot reach relay: {e}")))?;
    let status = response.status();
    let body: Value = response.json().await.unwrap_or(Value::Null);
    if !status.is_success() {
        let code = body["error"].as_str().unwrap_or("error");
        return Err(RelayError::Upstream(format!(
            "relay registration failed ({status}): {code}"
        )));
    }
    match (body["machine_id"].as_str(), body["machine_secret"].as_str()) {
        (Some(id), Some(secret)) => Ok((id.to_string(), secret.to_string())),
        _ => Err(RelayError::Upstream(
            "malformed relay registration response".into(),
        )),
    }
}
