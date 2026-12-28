//! The model side of split-tail compaction: update the previous checkpoint with
//! the older turns, and never let its content vanish.

use std::future::Future;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use tokio::time::Instant;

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
const COMPACTION_ATTEMPT_TIMEOUT: Duration = Duration::from_secs(600);
/// How long a whole bot compaction may work (retries, quality retry and
/// chunking included), so a hung provider never blocks a bot or held messages.
/// Time waiting in the utility queue is not work. Measured auto compactions
/// (turn end to checkpoint, queue included) had a median of 6 minutes, a 90th
/// percentile of 9, two of 28 over 10 and a longest of 18, so a limit near 10
/// would leave slow bots unable to compact. Twice this bounds the wall clock,
/// queue and all.
pub(crate) const BOT_COMPACTION_DEADLINE: Duration = Duration::from_secs(30 * 60);

/// Time the running compaction's calls have spent queued.
#[derive(Default)]
struct QueueClock(Mutex<(Duration, Option<Instant>)>);

impl QueueClock {
    fn set_queued(&self, queued: bool) {
        let mut clock = self.0.lock().unwrap_or_else(|e| e.into_inner());
        match (queued, clock.1) {
            (true, None) => clock.1 = Some(Instant::now()),
            (false, Some(since)) => *clock = (clock.0 + since.elapsed(), None),
            _ => {}
        }
    }

    fn queued(&self) -> Duration {
        let clock = self.0.lock().unwrap_or_else(|e| e.into_inner());
        clock.0 + clock.1.map_or(Duration::ZERO, |since| since.elapsed())
    }
}

tokio::task_local! {
    static QUEUE_CLOCK: Arc<QueueClock>;
}

fn set_queued(session_id: SessionId, queued: bool) {
    let _ = QUEUE_CLOCK.try_with(|clock| clock.set_queued(queued));
    crate::compaction_live::set_queued(session_id, queued);
}

/// `future`'s output, or `None` once it has worked for `limit` or taken twice
/// that in all.
async fn within<F: Future>(limit: Duration, future: F) -> Option<F::Output> {
    let clock = Arc::new(QueueClock::default());
    let future = QUEUE_CLOCK.scope(Arc::clone(&clock), future);
    tokio::pin!(future);
    let started = Instant::now();
    loop {
        let elapsed = started.elapsed();
        let left = limit
            .saturating_sub(elapsed.saturating_sub(clock.queued()))
            .min((limit * 2).saturating_sub(elapsed));
        if left.is_zero() {
            return None;
        }
        if let Ok(output) = tokio::time::timeout(left, &mut future).await {
            return Some(output);
        }
    }
}

fn is_context_length_error(error: &ServerError) -> bool {
    let ServerError::UtilityModel(msg) = error else {
        return false;
    };
    let lower = msg.to_ascii_lowercase();
    [
        "maximum context length",
        "context_length_exceeded",
        "context length exceeded",
        "context window",
        "prompt is too long",
        "input is too long",
        "too many tokens",
    ]
    .iter()
    .any(|marker| lower.contains(marker))
}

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
        .attempt_timeout(COMPACTION_ATTEMPT_TIMEOUT)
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
                    set_queued(session_id, true);
                }
                UtilityEvent::Dequeued => {
                    set_queued(session_id, false);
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
///
/// If the summary model rejects the request for exceeding its context window,
/// falls back to splitting `older` into smaller rolling chunks (or trimming an
/// oversized single message) so compaction completes or fails cleanly without
/// looping.
pub(crate) async fn summarize_older(
    state: &AppState,
    session_id: SessionId,
    selected_model_id: &str,
    prompt: &str,
    previous: Option<&BotCheckpointRecord>,
    older: &[Message],
) -> Result<String, ServerError> {
    summarize_older_with_deadline(
        state,
        session_id,
        selected_model_id,
        prompt,
        previous,
        older,
        BOT_COMPACTION_DEADLINE,
    )
    .await
}

pub(crate) async fn summarize_older_with_deadline(
    state: &AppState,
    session_id: SessionId,
    selected_model_id: &str,
    prompt: &str,
    previous: Option<&BotCheckpointRecord>,
    older: &[Message],
    deadline: Duration,
) -> Result<String, ServerError> {
    let stop = CancelScope::register(session_id);
    let prev_summary = previous.map(|cp| cp.summary.as_str());
    let prev_created_at = previous.map(|cp| cp.created_at);
    let span = tracing::info_span!("bot_compactor_summary", %session_id);
    match within(
        deadline,
        tracing::Instrument::instrument(
            summarize_with_fallback(
                state,
                session_id,
                selected_model_id,
                prompt,
                prev_summary,
                prev_created_at,
                older,
                stop.token(),
            ),
            span,
        ),
    )
    .await
    {
        Some(result) => result,
        None => {
            stop.token().cancel();
            Err(ServerError::UtilityModel(format!(
                "bot compactor timed out after {}s",
                deadline.as_secs()
            )))
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn summarize_with_fallback<'a>(
    state: &'a AppState,
    session_id: SessionId,
    selected_model_id: &'a str,
    prompt: &'a str,
    prev_summary: Option<&'a str>,
    prev_created_at: Option<i64>,
    older: &'a [Message],
    cancel: CancellationToken,
) -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<String, ServerError>> + Send + 'a>> {
    Box::pin(async move {
        if cancel.is_cancelled() {
            return Err(ServerError::UtilityModel("compaction was stopped".into()));
        }
        match summarize_older_once(
            state,
            session_id,
            selected_model_id,
            prompt,
            prev_summary,
            prev_created_at,
            older,
            None,
            cancel.clone(),
        )
        .await
        {
            Ok(summary) => Ok(summary),
            Err(err) if is_context_length_error(&err) && !cancel.is_cancelled() => {
                if older.len() > 1 {
                    let mid = older.len() / 2;
                    tracing::info!(
                        %session_id,
                        older_len = older.len(),
                        mid,
                        "bot compactor prompt exceeded model context; splitting older history into chunks"
                    );
                    let first = summarize_with_fallback(
                        state,
                        session_id,
                        selected_model_id,
                        prompt,
                        prev_summary,
                        prev_created_at,
                        &older[..mid],
                        cancel.clone(),
                    )
                    .await?;
                    summarize_with_fallback(
                        state,
                        session_id,
                        selected_model_id,
                        prompt,
                        Some(&first),
                        prev_created_at,
                        &older[mid..],
                        cancel,
                    )
                    .await
                } else {
                    let trimmed = format_trimmed_single_message(state, session_id, older);
                    tracing::info!(
                        %session_id,
                        trimmed_chars = trimmed.chars().count(),
                        "bot compactor single-message prompt exceeded model context; trimming transcript"
                    );
                    summarize_older_once(
                        state,
                        session_id,
                        selected_model_id,
                        prompt,
                        prev_summary,
                        prev_created_at,
                        older,
                        Some(trimmed),
                        cancel,
                    )
                    .await
                }
            }
            Err(err) => Err(err),
        }
    })
}

fn format_trimmed_single_message(
    state: &AppState,
    session_id: SessionId,
    older: &[Message],
) -> String {
    let mut bounded = older.to_vec();
    mahcode_agent::context::ContextAssembler::bound_tool_history(&mut bounded);
    crate::automated_messages::senders(&state.db, session_id).mark_messages(&mut bounded);
    let full = format_transcript_for_prompt(&bounded);
    let total_chars = full.chars().count();
    let keep_each = (total_chars / 4).clamp(512, 8_000);
    if total_chars <= keep_each * 2 {
        return full;
    }
    let head: String = full.chars().take(keep_each).collect();
    let tail: String = full
        .chars()
        .skip(total_chars.saturating_sub(keep_each))
        .collect();
    format!("{head}\n\n[... middle truncated to fit summary model context ...]\n\n{tail}")
}

#[allow(clippy::too_many_arguments)]
async fn summarize_older_once(
    state: &AppState,
    session_id: SessionId,
    selected_model_id: &str,
    prompt: &str,
    prev_summary: Option<&str>,
    prev_created_at: Option<i64>,
    older: &[Message],
    older_text_override: Option<String>,
    cancel: CancellationToken,
) -> Result<String, ServerError> {
    let mut content_parts = Vec::new();
    if let Some(prev) = prev_summary.map(str::trim).filter(|s| !s.is_empty()) {
        content_parts.push(format!(
            "<previous-checkpoint>\n{prev}\n</previous-checkpoint>"
        ));
    }
    let mut older_bounded = older.to_vec();
    mahcode_agent::context::ContextAssembler::bound_tool_history(&mut older_bounded);
    crate::automated_messages::senders(&state.db, session_id).mark_messages(&mut older_bounded);
    let older_text = older_text_override.unwrap_or_else(|| format_transcript_for_prompt(&older_bounded));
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
        prev_summary,
        &older_bounded,
        system_prompt.chars().count() + user_prompt.chars().count(),
    );

    let prev_cp = prev_summary.map(|summary| BotCheckpointRecord {
        id: String::new(),
        bot_id: None,
        session_id,
        summary: summary.to_string(),
        tail_start_message_id: None,
        divider_message_id: None,
        compactor_model: String::new(),
        context_tokens_before: None,
        pending_external_seed: false,
        created_at: prev_created_at.unwrap_or(0),
    });
    let baseline = baseline(prev_cp.as_ref(), older);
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
            cancel.clone(),
        )
    })
    .await?;
    // A stop during the quality retry must not commit the first attempt.
    if cancel.is_cancelled() {
        return Err(ServerError::UtilityModel("compaction was stopped".into()));
    }
    Ok(match (&baseline, &guarded.loss) {
        (Some(baseline), Some(_)) => {
            with_carry_over(&guarded.text, baseline, CHECKPOINT_BUDGET_CHARS)
        }
        _ => guarded.text,
    })
}
