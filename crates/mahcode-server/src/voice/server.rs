//! A transcription server of the owner's, speaking OpenAI's
//! `/v1/audio/transcriptions`. Only addresses on this computer: the name is
//! resolved first, every result must be loopback, the connection is pinned to
//! them, and there are no redirects or proxies.

use std::net::SocketAddr;
use std::time::Duration;

use super::VoiceError;

const TIMEOUT: Duration = Duration::from_secs(10 * 60);
const PATH: &str = "/v1/audio/transcriptions";
/// Longest answer read.
const MAX_ANSWER: usize = 1024 * 1024;

pub(super) struct Endpoint {
    url: url::Url,
    host: String,
    addrs: Vec<SocketAddr>,
}

/// Where to send audio for the address the owner typed, or why not.
pub(super) async fn endpoint(address: &str) -> Result<Endpoint, String> {
    let mut url = url::Url::parse(address.trim())
        .map_err(|_| "Enter an address like http://127.0.0.1:8000".to_string())?;
    if !matches!(url.scheme(), "http" | "https")
        || !url.username().is_empty()
        || url.password().is_some()
        || url.query().is_some()
    {
        return Err("Use a plain http or https address, without a password or query.".into());
    }
    let host = url.host_str().ok_or("The address has no host.")?.to_string();
    let port = url.port_or_known_default().ok_or("The address has no port.")?;
    let name = host.trim_start_matches('[').trim_end_matches(']');
    let addrs: Vec<SocketAddr> = tokio::net::lookup_host((name, port))
        .await
        .map_err(|_| "That host name could not be resolved.".to_string())?
        .collect();
    if addrs.is_empty() || !addrs.iter().all(|a| a.ip().is_loopback()) {
        return Err("Only a server on this computer (localhost) is allowed.".into());
    }
    let base = url.path().trim_end_matches('/');
    // Both "http://host:8000" and ".../v1" are common.
    let path = match base {
        "" => PATH.to_string(),
        _ if base.ends_with(PATH) => base.to_string(),
        _ if base.ends_with("/v1") => format!("{base}/audio/transcriptions"),
        _ => format!("{base}{PATH}"),
    };
    url.set_path(&path);
    Ok(Endpoint { url, host, addrs })
}

fn body(model: &str, wav: &[u8], boundary: &str) -> Vec<u8> {
    let mut body = Vec::with_capacity(wav.len() + 512);
    for (name, value) in [("model", model), ("response_format", "json")] {
        body.extend_from_slice(
            format!(
                "--{boundary}\r\nContent-Disposition: form-data; name=\"{name}\"\r\n\r\n{value}\r\n"
            )
            .as_bytes(),
        );
    }
    body.extend_from_slice(
        format!(
            "--{boundary}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"voice.wav\"\r\nContent-Type: audio/wav\r\n\r\n"
        )
        .as_bytes(),
    );
    body.extend_from_slice(wav);
    body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
    body
}

pub(super) async fn transcribe(
    address: &str,
    model: &str,
    wav: Vec<u8>,
) -> Result<String, VoiceError> {
    let endpoint = endpoint(address).await.map_err(|_| VoiceError::NotSetUp)?;
    let failed = |error: reqwest::Error| {
        tracing::warn!(error = %error.without_url(), "voice: the local server failed");
        VoiceError::Failed
    };
    let client = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        // A proxy from the environment would take the audio elsewhere.
        .no_proxy()
        .resolve_to_addrs(&endpoint.host, &endpoint.addrs)
        .timeout(TIMEOUT)
        .build()
        .map_err(failed)?;
    let mut random = [0_u8; 16];
    getrandom::getrandom(&mut random).map_err(|_| VoiceError::Failed)?;
    let boundary = format!("mahcode{}", hex::encode(random));
    let mut response = client
        .post(endpoint.url)
        .header(
            reqwest::header::CONTENT_TYPE,
            format!("multipart/form-data; boundary={boundary}"),
        )
        .body(body(model, &wav, &boundary))
        .send()
        .await
        .map_err(failed)?;
    if !response.status().is_success() {
        tracing::warn!(status = response.status().as_u16(), "voice: the local server refused");
        return Err(VoiceError::Failed);
    }
    let mut answer = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(failed)? {
        if answer.len() + chunk.len() > MAX_ANSWER {
            return Err(VoiceError::Failed);
        }
        answer.extend_from_slice(&chunk);
    }
    let answer: serde_json::Value =
        serde_json::from_slice(&answer).map_err(|_| VoiceError::Failed)?;
    match answer.get("text").and_then(|t| t.as_str()).map(str::trim) {
        Some("") => Err(VoiceError::Silent),
        Some(text) => Ok(text.to_string()),
        None => Err(VoiceError::Failed),
    }
}

#[cfg(test)]
#[path = "server_tests.rs"]
mod tests;
