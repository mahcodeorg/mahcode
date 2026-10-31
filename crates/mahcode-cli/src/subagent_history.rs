//! Lazy async recovery of persisted child-session detail panels.

use std::collections::HashMap;

use super::transcript_hydration::populate_child_view_from_messages;
use mahcode_core::SessionId;
use mahcode_server::{MessageRecord, SessionRecord};
use mahcode_tui::{App, SidePanelMode};
use tokio::sync::mpsc::UnboundedReceiver;
use tokio::sync::mpsc::UnboundedSender;

pub(crate) type ChildHistoryLoadResult = (
    SessionId,
    SessionId,
    u64,
    Result<(SessionRecord, Vec<MessageRecord>), String>,
);

pub(crate) struct ChildHistoryWorker {
    pub(crate) receiver: UnboundedReceiver<ChildHistoryLoadResult>,
    sender: UnboundedSender<ChildHistoryLoadResult>,
    pending: HashMap<(SessionId, SessionId), u64>,
    generations: HashMap<(SessionId, SessionId), u64>,
    client: reqwest::Client,
    base_url: String,
}

impl ChildHistoryWorker {
    pub(crate) fn new(client: reqwest::Client, base_url: String) -> Self {
        let (sender, receiver) = tokio::sync::mpsc::unbounded_channel();
        Self {
            receiver,
            sender,
            pending: HashMap::new(),
            generations: HashMap::new(),
            client,
            base_url,
        }
    }

    pub(crate) fn request_visible(&mut self, app: &App, force: bool) {
        let (Some(parent_id), Some(child_id)) = (app.active_session_id, selected_child(app)) else {
            return;
        };
        self.request(app, parent_id, child_id, force);
    }

    fn request(&mut self, app: &App, parent_id: SessionId, child_id: SessionId, force: bool) {
        if app.active_session_id != Some(parent_id) || selected_child(app) != Some(child_id) {
            return;
        }
        let view = app.subagent_views.get(&child_id);
        if !force && view.is_some_and(|view| view.history_loaded) {
            return;
        }
        let key = (parent_id, child_id);
        if !force && self.pending.contains_key(&key) {
            return;
        }

        let generation = self
            .generations
            .entry(key)
            .and_modify(|generation| *generation = generation.wrapping_add(1))
            .or_insert(1);
        let generation = *generation;
        self.pending.insert(key, generation);

        let client = self.client.clone();
        let base_url = self.base_url.clone();
        let tx = self.sender.clone();
        tokio::spawn(async move {
            let result = async {
                let session = get_json::<SessionRecord>(
                    &client,
                    &format!("{base_url}/api/sessions/{child_id}"),
                )
                .await?;
                let messages = get_json::<Vec<MessageRecord>>(
                    &client,
                    &format!("{base_url}/api/sessions/{child_id}/messages"),
                )
                .await?;
                Ok((session, messages))
            }
            .await;
            let _ = tx.send((parent_id, child_id, generation, result));
        });
    }

    pub(crate) fn apply_result(&mut self, app: &mut App, result: ChildHistoryLoadResult) {
        let (parent_id, child_id, generation, result) = result;
        let key = (parent_id, child_id);
        if self.pending.get(&key) != Some(&generation) {
            return;
        }
        self.pending.remove(&key);
        if app.active_session_id != Some(parent_id) || selected_child(app) != Some(child_id) {
            return;
        }
        match result {
            Ok((session, messages)) => {
                // An explicit child model always wins. Falling back to the
                // parent model is valid only when child metadata is absent.
                let model_id = session.selected_model.or_else(|| app.active_model.clone());
                populate_child_view_from_messages(app, child_id, messages, model_id);
            }
            Err(error) => {
                app.status_hint = Some(format!("Could not load subagent history: {error}"));
                app.status_hint_ttl = 90;
            }
        }
    }
}

pub(crate) fn selected_child(app: &App) -> Option<SessionId> {
    let SidePanelMode::Subagent(index) = app.side_panel else {
        return None;
    };
    app.subagents.get(index).map(|subagent| subagent.session_id)
}

async fn get_json<T>(client: &reqwest::Client, url: &str) -> Result<T, String>
where
    T: serde::de::DeserializeOwned,
{
    let response = client
        .get(url)
        .send()
        .await
        .map_err(|error| error.to_string())?;
    if !response.status().is_success() {
        return Err(format!("server returned {}", response.status()));
    }
    response.json().await.map_err(|error| error.to_string())
}

#[cfg(test)]
#[path = "subagent_history_tests.rs"]
mod tests;
