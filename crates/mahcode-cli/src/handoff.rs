//! CLI client for `/handoff` session summarization and switching.

use mahcode_core::SessionId;
use mahcode_tui::{App, TranscriptItem};
use serde::Deserialize;

#[derive(Deserialize)]
pub(super) struct HandoffApiSession {
    pub id: SessionId,
    pub title: Option<String>,
}

#[derive(Deserialize)]
pub(super) struct HandoffApiResponse {
    pub session: HandoffApiSession,
}

/// Spawns `POST /api/sessions/{id}/handoff` when `app.pending_handoff` is set.
pub(super) fn dispatch_pending_handoff(
    app: &mut App,
    client: &reqwest::Client,
    base_url: &str,
    tx: &tokio::sync::mpsc::UnboundedSender<Result<HandoffApiResponse, String>>,
) {
    let Some((session_id, model)) = app.pending_handoff.take() else {
        return;
    };
    let client = client.clone();
    let url = format!("{base_url}/api/sessions/{session_id}/handoff");
    let tx = tx.clone();
    tokio::spawn(async move {
        let res = client
            .post(&url)
            .json(&serde_json::json!({ "model": model }))
            .timeout(std::time::Duration::from_secs(120))
            .send()
            .await;
        match res {
            Ok(response) if response.status().is_success() => {
                match response.json::<HandoffApiResponse>().await {
                    Ok(payload) => {
                        let _ = tx.send(Ok(payload));
                    }
                    Err(err) => {
                        let _ = tx.send(Err(err.to_string()));
                    }
                }
            }
            Ok(response) => {
                let status = response.status();
                let body = response.text().await.unwrap_or_default();
                let _ = tx.send(Err(format!("HTTP {status}: {body}")));
            }
            Err(err) => {
                let _ = tx.send(Err(err.to_string()));
            }
        }
    });
}

/// Applies a completed handoff response by switching the TUI to the new session.
pub(super) fn apply_handoff_result(app: &mut App, result: Result<HandoffApiResponse, String>) {
    match result {
        Ok(payload) => {
            app.active_session_id = Some(payload.session.id);
            app.sidebar_selected_session = Some(payload.session.id);
            app.session_title = payload
                .session
                .title
                .unwrap_or_else(|| "Handoff Session".to_string());
            app.pending_session_switch = Some(payload.session.id);
            app.status_hint = Some("Handoff session created".to_string());
            app.status_hint_ttl = 90;
        }
        Err(message) => {
            app.transcript.push(TranscriptItem::System(format!(
                "Handoff failed: {message}"
            )));
            app.status_hint = Some("Handoff failed".to_string());
            app.status_hint_ttl = 90;
        }
    }
}
