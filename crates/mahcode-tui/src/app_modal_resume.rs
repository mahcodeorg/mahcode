//! Transcript-card updates for resumed child sessions.

use mahcode_core::SessionId;

use crate::TranscriptItem;
use crate::app::App;

pub(super) fn reset_resumed_subagent_card(app: &mut App, child_session_id: SessionId) {
    let reset = |card: &mut crate::widgets::ToolCardState| {
        if card.subagent_session_id != Some(child_session_id) {
            return false;
        }
        card.completed = false;
        card.is_error = false;
        card.subagent_started_at = Some(std::time::Instant::now());
        card.subagent_elapsed = None;
        true
    };
    let pending_updated = app
        .pending_assistant
        .as_mut()
        .is_some_and(|pending| pending.tools.iter_mut().any(|tool| reset(&mut tool.card)));
    if pending_updated {
        app.refresh_pending();
        return;
    }
    for (index, item) in app.transcript.items().iter().enumerate() {
        let TranscriptItem::Assistant { tools, .. } = item else {
            continue;
        };
        if !tools
            .iter()
            .any(|card| card.subagent_session_id == Some(child_session_id))
        {
            continue;
        }
        let mut updated = item.clone();
        if let TranscriptItem::Assistant { tools, .. } = &mut updated {
            for card in tools {
                reset(card);
            }
        }
        app.transcript.replace_at(index, updated);
        break;
    }
}

pub(super) fn mark_subagent_running(
    app: &mut App,
    child_session_id: SessionId,
    model_id: Option<String>,
    prompt: Option<String>,
) {
    let view = app.subagent_views.entry(child_session_id).or_default();
    view.is_running = true;
    if model_id.is_some() {
        view.model_id = model_id;
    }
    view.subagent_started_at = Some(std::time::Instant::now());
    view.subagent_elapsed = None;
    view.history_loaded = false;
    view.mark_status_updated_now();
    if view.transcript.items().is_empty()
        && let Some(prompt) = prompt.filter(|text| !text.trim().is_empty())
    {
        view.transcript.push(TranscriptItem::User(prompt));
    }
}
