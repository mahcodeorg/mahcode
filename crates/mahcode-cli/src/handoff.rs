//! CLI client for `/handoff` streaming summarization and session switching.

use mahcode_core::SessionId;
use mahcode_tui::{App, TranscriptItem, TuiModal};
use serde::Deserialize;

#[derive(Deserialize)]
pub(super) struct HandoffApiSession {
    pub id: SessionId,
    pub title: Option<String>,
}

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum HandoffWireEvent {
    Status {
        stage: String,
        model: Option<String>,
    },
    Thinking {
        #[allow(dead_code)]
        delta: String,
    },
    Delta {
        delta: String,
    },
    Retry {
        attempt: usize,
        max_retries: usize,
        retry_in_seconds: u64,
        discard: bool,
    },
    Done {
        session: HandoffApiSession,
    },
    Error {
        message: String,
    },
}

pub(super) enum HandoffStreamUpdate {
    Stage(String),
    Delta(String),
    /// Drop the text streamed by a failed attempt.
    Discard,
    Done(HandoffApiSession),
    Error(String),
    /// Which utility model section the dialog's chat uses.
    Section {
        session_id: SessionId,
        answer: Result<HandoffModelAnswer, String>,
    },
}

#[derive(Deserialize)]
pub(super) struct HandoffModelAnswer {
    #[serde(default)]
    pub model: Option<String>,
    /// Present only for a Private chat.
    #[serde(default)]
    pub section: Option<String>,
}

/// Asks `GET /api/handoff/model` for the dialog's chat when it was just opened.
fn dispatch_section_lookup(
    app: &mut App,
    client: &reqwest::Client,
    base_url: &str,
    tx: &tokio::sync::mpsc::UnboundedSender<HandoffStreamUpdate>,
) {
    let Some(session_id) = app.pending_handoff_lookup.take() else {
        return;
    };
    let request = client
        .get(format!("{base_url}/api/handoff/model?session={session_id}"))
        .timeout(std::time::Duration::from_secs(30));
    let tx = tx.clone();
    tokio::spawn(async move {
        let answer = async {
            request
                .send()
                .await?
                .error_for_status()?
                .json::<HandoffModelAnswer>()
                .await
        };
        let answer = answer.await.map_err(|err| err.to_string());
        let _ = tx.send(HandoffStreamUpdate::Section { session_id, answer });
    });
}

/// Spawns `POST /api/sessions/{id}/handoff/stream` when `app.pending_handoff` is set.
pub(super) fn dispatch_pending_handoff(
    app: &mut App,
    client: &reqwest::Client,
    base_url: &str,
    tx: &tokio::sync::mpsc::UnboundedSender<HandoffStreamUpdate>,
) {
    dispatch_section_lookup(app, client, base_url, tx);
    let Some((session_id, model, override_current)) = app.pending_handoff.take() else {
        return;
    };
    let client = client.clone();
    let url = format!("{base_url}/api/sessions/{session_id}/handoff/stream");
    let tx = tx.clone();
    tokio::spawn(async move {
        let res = client
            .post(&url)
            .json(&serde_json::json!({
                "model": model,
                "override_current": override_current,
            }))
            .timeout(std::time::Duration::from_secs(3600))
            .send()
            .await;
        let mut response = match res {
            Ok(response) if response.status().is_success() => response,
            Ok(response) => {
                let status = response.status();
                let body = response.text().await.unwrap_or_default();
                let _ = tx.send(HandoffStreamUpdate::Error(format!("HTTP {status}: {body}")));
                return;
            }
            Err(err) => {
                let _ = tx.send(HandoffStreamUpdate::Error(err.to_string()));
                return;
            }
        };

        let mut buf = String::new();
        let mut saw_done = false;
        while let Ok(Some(chunk)) = response.chunk().await {
            buf.push_str(&String::from_utf8_lossy(&chunk));
            while let Some(nl) = buf.find('\n') {
                let line = buf[..nl].trim().to_string();
                buf.drain(..=nl);
                if line.is_empty() {
                    continue;
                }
                if let Ok(event) = serde_json::from_str::<HandoffWireEvent>(&line) {
                    match event {
                        HandoffWireEvent::Status { stage, model } => {
                            let label = match stage.as_str() {
                                "creating_session" => "Creating new session...".to_string(),
                                "replacing_session" => "Replacing current session...".to_string(),
                                _ => format!(
                                    "Summarizing with {}...",
                                    model.as_deref().unwrap_or("model")
                                ),
                            };
                            let _ = tx.send(HandoffStreamUpdate::Stage(label));
                        }
                        HandoffWireEvent::Thinking { .. } => {}
                        HandoffWireEvent::Delta { delta } => {
                            let _ = tx.send(HandoffStreamUpdate::Delta(delta));
                        }
                        HandoffWireEvent::Retry {
                            attempt,
                            max_retries,
                            retry_in_seconds,
                            discard,
                        } => {
                            if discard {
                                let _ = tx.send(HandoffStreamUpdate::Discard);
                            }
                            let _ = tx.send(HandoffStreamUpdate::Stage(format!(
                                "Retrying {attempt} of {max_retries} in {retry_in_seconds}s..."
                            )));
                        }
                        HandoffWireEvent::Done { session } => {
                            saw_done = true;
                            let _ = tx.send(HandoffStreamUpdate::Done(session));
                        }
                        HandoffWireEvent::Error { message } => {
                            let _ = tx.send(HandoffStreamUpdate::Error(message));
                            return;
                        }
                    }
                }
            }
        }
        if !saw_done {
            let _ = tx.send(HandoffStreamUpdate::Error(
                "Handoff stream ended before completing".to_string(),
            ));
        }
    });
}

/// Applies a streamed handoff update to the TUI modal or switches sessions on completion.
pub(super) fn apply_handoff_update(app: &mut App, update: HandoffStreamUpdate) {
    match update {
        HandoffStreamUpdate::Section { session_id, answer } => {
            if app.active_session_id != Some(session_id) {
                return;
            }
            let Some(TuiModal::Handoff(state)) = &mut app.active_modal else {
                return;
            };
            match answer {
                Ok(answer) => {
                    let private = answer.section.as_deref() == Some("private");
                    state.apply_section(private, answer.model);
                }
                Err(message) => {
                    app.active_modal = None;
                    app.transcript.push(TranscriptItem::System(format!(
                        "Handoff could not check which model to use: {message}"
                    )));
                }
            }
        }
        HandoffStreamUpdate::Stage(stage) => {
            if let Some(TuiModal::Handoff(state)) = &mut app.active_modal {
                state.stage = stage;
            }
        }
        HandoffStreamUpdate::Delta(delta) => {
            if let Some(TuiModal::Handoff(state)) = &mut app.active_modal {
                state.streamed_text.push_str(&delta);
            }
        }
        HandoffStreamUpdate::Discard => {
            if let Some(TuiModal::Handoff(state)) = &mut app.active_modal {
                state.streamed_text.clear();
            }
        }
        HandoffStreamUpdate::Done(session) => {
            let replaced_current = app.active_session_id == Some(session.id);
            if matches!(app.active_modal, Some(TuiModal::Handoff(_))) {
                app.active_modal = None;
            }
            app.active_session_id = Some(session.id);
            app.sidebar_selected_session = Some(session.id);
            app.session_title = session
                .title
                .unwrap_or_else(|| "Handoff Session".to_string());
            app.pending_session_switch = Some(session.id);
            app.status_hint = Some(if replaced_current {
                "Session replaced with handoff".to_string()
            } else {
                "Handoff session created".to_string()
            });
            app.status_hint_ttl = 90;
        }
        HandoffStreamUpdate::Error(message) => {
            if matches!(app.active_modal, Some(TuiModal::Handoff(_))) {
                app.active_modal = None;
            }
            app.transcript.push(TranscriptItem::System(format!(
                "Handoff failed: {message}"
            )));
            app.status_hint = Some("Handoff failed".to_string());
            app.status_hint_ttl = 90;
        }
    }
}
