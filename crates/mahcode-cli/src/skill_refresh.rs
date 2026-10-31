//! Background refreshes for the TUI's active session skill catalog.

use mahcode_core::{SessionId, SystemEvent};
use mahcode_tui::{SkillSuggestion, WsServerMessage};
use tokio::sync::mpsc;

pub(super) struct SkillRefreshWorker {
    requests: mpsc::UnboundedSender<SessionId>,
    pub(super) results: mpsc::UnboundedReceiver<(SessionId, Vec<SkillSuggestion>)>,
}

impl SkillRefreshWorker {
    pub(super) fn start(client: reqwest::Client, base_url: String) -> Self {
        let (request_tx, mut request_rx) = mpsc::unbounded_channel::<SessionId>();
        let (result_tx, result_rx) = mpsc::unbounded_channel();

        tokio::spawn(async move {
            while let Some(mut session_id) = request_rx.recv().await {
                loop {
                    let result = super::get_json::<Vec<SkillSuggestion>>(
                        &client,
                        &format!("{base_url}/api/sessions/{session_id}/skills"),
                    )
                    .await;

                    if let Some(newest) = newest_queued_session(&mut request_rx) {
                        session_id = newest;
                        continue;
                    }

                    match result {
                        Ok(skills) => {
                            let _ = result_tx.send((session_id, skills));
                        }
                        Err(error) => {
                            tracing::debug!(%session_id, %error, "failed to refresh skill catalog");
                        }
                    }
                    break;
                }
            }
        });

        Self {
            requests: request_tx,
            results: result_rx,
        }
    }

    pub(super) fn request(&self, session_id: SessionId) {
        let _ = self.requests.send(session_id);
    }
}

pub(super) fn completed_active_session(
    message: &WsServerMessage,
    active_session_id: Option<SessionId>,
) -> Option<SessionId> {
    let WsServerMessage::Event(SystemEvent::TurnCompleted { session_id, .. }) = message else {
        return None;
    };
    (active_session_id == Some(*session_id)).then_some(*session_id)
}

fn newest_queued_session(requests: &mut mpsc::UnboundedReceiver<SessionId>) -> Option<SessionId> {
    let mut newest = None;
    while let Ok(session_id) = requests.try_recv() {
        newest = Some(session_id);
    }
    newest
}

#[cfg(test)]
#[path = "skill_refresh_tests.rs"]
mod tests;
