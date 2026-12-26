//! The model side of split-tail compaction: update the previous checkpoint with
//! the older turns, and never let its content vanish.

use std::time::Duration;

use mahcode_agent::summary_guard::{
    Baseline, CHECKPOINT_BUDGET_CHARS, baseline_from_messages, checkpoint_body, guarded_summary,
    with_carry_over, with_checkpoint_rules,
};
use mahcode_agent::summary_request::{
    TRUNCATED_SUMMARY, publish_summary_progress,
};
use mahcode_agent::CancellationToken;
use mahcode_agent::utility::UtilityEvent;
use mahcode_core::{Message, SessionId};

use crate::AppState;
use crate::bot_compactor_split::format_transcript_for_prompt;
use crate::db_bots::BotCheckpointRecord;
use crate::error::ServerError;
use crate::utility_model::{CancelScope, base_model_id, failure, publish_retry, utility_call};

const COMPACTION_STREAM_IDLE_TIMEOUT: Duration = Duration::from_secs(90);

/// The knowledge the new checkpoint must preserve: the previous checkpoint, or
/// a newer one found in `older`, else a briefing the session started from.
fn baseline(previous: Option<&BotCheckpointRecord>, older: &[Message]) -> Option<String> {
    let Some(previous) = previous else {
        return baseline_from_messages(older);
    };
    older
        .iter()
        .rev()
        .filter(|m| m.created_at.timestamp_millis() > previous.created_at)
        .find_map(checkpoint_body)
        .map_or_else(
            || Some(previous.summary.clone()),
            |body| Some(body.to_string()),
        )
}

/// `preview` streams the model's output as live progress events.
async fn request_summary(
    state: &AppState,
    session_id: SessionId,
    selected_model_id: &str,
    system_prompt: &str,
    user_prompt: String,
    preview: bool,
    cancel: CancellationToken,
) -> Result<String, ServerError> {
    let messages = vec![
        Message::system(session_id, system_prompt),
        Message::user(session_id, user_prompt),
    ];
    let reply = utility_call(state, selected_model_id, messages)?
        .output_limit(base_model_id(state, selected_model_id))
        .idle_timeout(COMPACTION_STREAM_IDLE_TIMEOUT)
        .cancel(cancel)
        .run(|event| {
            publish_retry(state, session_id, &event, preview);
            match event {
                UtilityEvent::Content(delta) => {
                    crate::compaction_live::push_output(session_id, delta);
                    if preview {
                        publish_summary_progress(&state.event_bus, session_id, delta, false);
                    }
                }
                UtilityEvent::Thinking(delta) => {
                    crate::compaction_live::push_thinking(session_id, delta);
                    if preview {
                        publish_summary_progress(&state.event_bus, session_id, delta, true);
                    }
                }
                UtilityEvent::Queued => {
                    crate::compaction_live::set_queued(session_id, true);
                }
                UtilityEvent::Dequeued => {
                    crate::compaction_live::set_queued(session_id, false);
                }
                UtilityEvent::Retrying(notice) => {
                    crate::compaction_live::set_retry(session_id, notice);
                }
            }
        })
        .await
        .map_err(|error| failure("bot compactor", error))?;
    if reply.truncated {
        return Err(ServerError::BadRequest(TRUNCATED_SUMMARY.into()));
    }
    Ok(reply.text().trim().to_string())
}

/// Produce the next checkpoint from the `previous` one and the `older` turns.
pub(crate) async fn summarize_older(
    state: &AppState,
    session_id: SessionId,
    selected_model_id: &str,
    prompt: &str,
    previous: Option<&BotCheckpointRecord>,
    older: &[Message],
) -> Result<String, ServerError> {
    let mut content_parts = Vec::new();
    if let Some(prev) = previous
        .map(|cp| cp.summary.trim())
        .filter(|s| !s.is_empty())
    {
        content_parts.push(format!(
            "<previous-checkpoint>\n{prev}\n</previous-checkpoint>"
        ));
    }
    let mut older_bounded = older.to_vec();
    mahcode_agent::context::ContextAssembler::bound_tool_history(&mut older_bounded);
    crate::automated_messages::senders(&state.db, session_id).mark_messages(&mut older_bounded);
    let older_text = format_transcript_for_prompt(&older_bounded);
    content_parts.push(format!(
        "<older-transcript>\n{older_text}\n</older-transcript>"
    ));
    content_parts.push(
        "Update the previous checkpoint (when there is one) with the older transcript above: keep its still-valid content and add what is new. Do not duplicate the recent tail."
            .to_string(),
    );
    let user_prompt = content_parts.join("\n\n");
    let system_prompt = with_checkpoint_rules(prompt);
    crate::compaction_live::set_input(
        session_id,
        selected_model_id.to_string(),
        previous.map(|cp| cp.summary.as_str()),
        &older_bounded,
        system_prompt.chars().count() + user_prompt.chars().count(),
    );
    let stop = CancelScope::register(session_id);

    let baseline = baseline(previous, older);
    let baselines: Vec<Baseline> = baseline
        .as_deref()
        .map(Baseline::whole)
        .into_iter()
        .collect();
    let guarded = guarded_summary(&baselines, CHECKPOINT_BUDGET_CHARS, |feedback| {
        // A retry must not append a second document to the live preview.
        let preview = feedback.is_none();
        let user_prompt = match feedback {
            Some(feedback) => {
                crate::compaction_live::start_quality_retry(session_id, &feedback);
                let _ = state.event_bus.publish(mahcode_core::SystemEvent::UtilityRetry {
                    session_id,
                    attempt: 1,
                    max_retries: 1,
                    retry_in_seconds: 0,
                    error: feedback.clone(),
                    discard_preview: true,
                });
                format!("{user_prompt}\n\n{feedback}")
            }
            None => user_prompt.clone(),
        };
        request_summary(
            state,
            session_id,
            selected_model_id,
            &system_prompt,
            user_prompt,
            preview,
            stop.token(),
        )
    })
    .await?;
    // A stop during the quality retry must not commit the first attempt.
    if stop.token().is_cancelled() {
        return Err(ServerError::UtilityModel("compaction was stopped".into()));
    }
    Ok(match (&baseline, &guarded.loss) {
        (Some(baseline), Some(_)) => {
            with_carry_over(&guarded.text, baseline, CHECKPOINT_BUDGET_CHARS)
        }
        _ => guarded.text,
    })
}
