//! In-page Stop for browser agents: the native host forwards the extension's
//! `{type: "stop", session}` here, and this cancels the session's running
//! turn through the local daemon (`POST /api/sessions/<id>/cancel`).
//!
//! Only the loopback daemon is contacted, with the same bearer token the CLI
//! uses; the extension never picks the URL or the method.

use std::net::IpAddr;
use std::sync::Arc;
use std::time::Duration;

use mahcode_browser::host::StopHandler;
use mahcode_core::model::SessionId;

use crate::config::MahcodeConfig;

const CANCEL_TIMEOUT: Duration = Duration::from_secs(5);

/// Loopback base URL of the daemon configured in `config`, or `None` when it
/// is bound to a non-loopback address the host must not call.
pub fn loopback_base_url(config: &MahcodeConfig) -> Option<String> {
    let host = config.server_host();
    let port = config.server_port();
    let host = match host.as_str() {
        "localhost" | "0.0.0.0" => "127.0.0.1".to_owned(),
        "::" => "[::1]".to_owned(),
        other => match other.trim_matches(['[', ']']).parse::<IpAddr>().ok()? {
            IpAddr::V4(ip) if ip.is_loopback() => ip.to_string(),
            IpAddr::V6(ip) if ip.is_loopback() => format!("[{ip}]"),
            _ => return None,
        },
    };
    Some(format!("http://{host}:{port}"))
}

/// `POST <base_url>/api/sessions/<session>/cancel`.
pub async fn cancel_session(
    base_url: &str,
    token: Option<&str>,
    session: SessionId,
) -> Result<(), String> {
    let client = reqwest::Client::builder()
        .timeout(CANCEL_TIMEOUT)
        .no_proxy()
        .build()
        .map_err(|e| e.to_string())?;
    let mut request = client.post(format!("{base_url}/api/sessions/{session}/cancel"));
    if let Some(token) = token.filter(|t| !t.trim().is_empty()) {
        request = request.bearer_auth(token);
    }
    let response = request.send().await.map_err(|e| e.to_string())?;
    if response.status().is_success() {
        Ok(())
    } else {
        Err(format!("daemon answered {}", response.status()))
    }
}

/// The host's [`StopHandler`]: resolves the daemon address and token at stop
/// time (so config changes apply without restarting the browser) and logs
/// failures to stderr — never stdout, which carries native messaging frames.
pub fn daemon_stop_handler() -> StopHandler {
    Arc::new(|session| {
        tokio::spawn(async move {
            // Config loading and secret lookup block; keep the relay loop free.
            let resolved = tokio::task::spawn_blocking(|| {
                let config = crate::config::load_config(None, None).unwrap_or_default();
                let token = mahcode_core::secrets::resolve_one("MAHCODE_API_TOKEN").ok().flatten();
                (loopback_base_url(&config), token)
            })
            .await;
            let Ok((Some(base_url), token)) = resolved else {
                tracing::warn!("browser stop: the daemon is not on a loopback address; not cancelling");
                return;
            };
            match cancel_session(&base_url, token.as_deref(), session).await {
                Ok(()) => tracing::info!(%session, "browser stop: cancelled the session turn"),
                Err(error) => tracing::warn!(%session, %error, "browser stop: cancel failed"),
            }
        });
    })
}

#[cfg(test)]
#[path = "browser_stop_tests.rs"]
mod tests;
