//! The model side of split-tail compaction: update the previous checkpoint with
//! the older turns, and never let its content vanish.

use std::time::Duration;

use futures_util::StreamExt;
use mahcode_agent::summary_guard::{
    Baseline, CHECKPOINT_BUDGET_CHARS, baseline_from_messages, checkpoint_body, guarded_summary,
    with_carry_over, with_checkpoint_rules,
};
use mahcode_agent::summary_request::{
    TRUNCATED_SUMMARY, open_summary_stream, publish_summary_progress, set_summary_output_limit_for,
};
use mahcode_core::{Message, SessionId};
use mahcode_provider::{CompletionRequest, StreamChunk, ThinkingConfig};

use crate::AppState;
use crate::bot_compactor_split::format_transcript_for_prompt;
use crate::db_bots::BotCheckpointRecord;
use crate::dispatch::resolve_provider_for_model;
use crate::error::ServerError;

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
) -> Result<String, ServerError> {
    let (base_model_id, effort) =
        crate::dispatch_provider::parse_model_and_effort(selected_model_id);
    let api_model = base_model_id
        .split_once('/')
        .map_or(base_model_id.as_str(), |(_, slug)| slug)
        .to_string();
    let provider = resolve_provider_for_model(state, &base_model_id);

    let request_messages = vec![
        Message::system(session_id, system_prompt),
        Message::user(session_id, user_prompt),
    ];
    let mut request = CompletionRequest::new(api_model, request_messages);
    request.supports_images = state.model_supports_images(&base_model_id);
    request.thinking = effort.map(ThinkingConfig::for_effort);

    set_summary_output_limit_for(&mut request, &base_model_id);
    let mut stream = tokio::time::timeout(
        COMPACTION_STREAM_IDLE_TIMEOUT,
        open_summary_stream(provider.as_ref(), &mut request),
    )
    .await
    .map_err(|_| {
        ServerError::BadRequest(format!(
            "bot compactor did not open a response stream within {} seconds",
            COMPACTION_STREAM_IDLE_TIMEOUT.as_secs()
        ))
    })?
    .map_err(|err| ServerError::BadRequest(format!("bot compactor provider error: {err}")))?;

    let mut summary_buf = String::new();
    while let Some(chunk) = tokio::time::timeout(COMPACTION_STREAM_IDLE_TIMEOUT, stream.next())
        .await
        .map_err(|_| {
            ServerError::BadRequest(format!(
                "bot compactor stream stalled for {} seconds",
                COMPACTION_STREAM_IDLE_TIMEOUT.as_secs()
            ))
        })?
    {
        match chunk {
            Ok(chunk) if chunk.is_truncation() => {
                return Err(ServerError::BadRequest(TRUNCATED_SUMMARY.into()));
            }
            Ok(StreamChunk::Content(delta)) => {
                summary_buf.push_str(&delta);
                if preview {
                    publish_summary_progress(&state.event_bus, session_id, &delta, false);
                }
            }
            Ok(StreamChunk::Thinking(delta)) if preview => {
                publish_summary_progress(&state.event_bus, session_id, &delta, true);
            }
            Ok(StreamChunk::Done(_)) => break,
            Ok(_) => {}
            Err(err) => {
                return Err(ServerError::BadRequest(format!(
                    "bot compactor stream failed: {err}"
                )));
            }
        }
    }

    let trimmed = summary_buf.trim().to_string();
    if trimmed.is_empty() {
        return Err(ServerError::BadRequest(
            "bot compactor returned an empty summary".into(),
        ));
    }
    Ok(trimmed)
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
            Some(feedback) => format!("{user_prompt}\n\n{feedback}"),
            None => user_prompt.clone(),
        };
        request_summary(
            state,
            session_id,
            selected_model_id,
            &system_prompt,
            user_prompt,
            preview,
        )
    })
    .await?;
    Ok(match (&baseline, &guarded.loss) {
        (Some(baseline), Some(_)) => {
            with_carry_over(&guarded.text, baseline, CHECKPOINT_BUDGET_CHARS)
        }
        _ => guarded.text,
    })
}
