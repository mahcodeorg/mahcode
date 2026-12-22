//! Long-term memory reflection pipeline (digest, extraction, merging, run orchestration).

pub mod digest;
pub mod extract;
pub mod merge;
pub mod prompts;
pub mod run;

#[cfg(test)]
mod digest_tests;
#[cfg(test)]
mod extract_tests;
#[cfg(test)]
mod merge_tests;
#[cfg(test)]
mod run_tests;

use std::future::Future;
use std::sync::Arc;
use std::time::Duration;

use futures_util::StreamExt;
use mahcode_agent::summary_request::{
    TRUNCATED_SUMMARY, open_summary_stream, set_summary_output_limit_for,
};
use mahcode_core::{Message, SessionId};
use mahcode_provider::{CompletionRequest, LlmProvider, StreamChunk};

use crate::AppState;
use crate::error::ServerError;
use crate::session_titler::resolve_title_provider_and_model;

pub use run::{is_reflection_running, run_reflection};

const REFLECTION_LLM_TIMEOUT: Duration = Duration::from_secs(180);

/// Text and optional token usage returned by a single reflection LLM call.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct LlmResponse {
    pub text: String,
    pub input_tokens: Option<i64>,
    pub output_tokens: Option<i64>,
}

/// Longest silence tolerated from the model during a combine call.
const COMBINE_IDLE_TIMEOUT: Duration = Duration::from_secs(180);
/// Upper bound on one combine call, however steadily it streams.
const COMBINE_TOTAL_TIMEOUT: Duration = Duration::from_secs(1800);

fn llm_request(
    state: &AppState,
    model: &str,
    session_id: SessionId,
    system_prompt: &str,
    user_prompt: &str,
) -> (Arc<dyn LlmProvider>, CompletionRequest) {
    let (provider, api_model) = resolve_title_provider_and_model(state, Some(model));
    let request = CompletionRequest::new(
        &api_model,
        vec![
            Message::system(session_id, system_prompt),
            Message::user(session_id, user_prompt),
        ],
    );
    (provider, request)
}

/// Invoke the configured reflection model with a system + user message and collect
/// the streamed text and token usage.
pub(crate) async fn call_reflection_llm(
    state: &AppState,
    model: &str,
    session_id: SessionId,
    system_prompt: &str,
    user_prompt: &str,
) -> Result<LlmResponse, ServerError> {
    let (provider, request) = llm_request(state, model, session_id, system_prompt, user_prompt);
    let call = collect_llm(provider.as_ref(), request, None);
    match tokio::time::timeout(REFLECTION_LLM_TIMEOUT, call).await {
        Ok(result) => result.map(|(response, _)| response),
        Err(_) => Err(ServerError::BadRequest(
            "reflection LLM request timed out".into(),
        )),
    }
}

/// A summarizer call for session combine: long output is expected, so it times
/// out on silence, asks for enough output room and rejects truncated text.
pub(crate) async fn call_combine_llm(
    state: &AppState,
    model: &str,
    session_id: SessionId,
    system_prompt: &str,
    user_prompt: &str,
) -> Result<String, ServerError> {
    let (provider, mut request) =
        llm_request(state, model, session_id, system_prompt, user_prompt);
    set_summary_output_limit_for(&mut request, model);
    let call = collect_llm(provider.as_ref(), request, Some(COMBINE_IDLE_TIMEOUT));
    let (response, truncated) = tokio::time::timeout(COMBINE_TOTAL_TIMEOUT, call)
        .await
        .map_err(|_| ServerError::BadRequest("combine LLM request timed out".into()))??;
    if truncated {
        return Err(ServerError::BadRequest(TRUNCATED_SUMMARY.into()));
    }
    Ok(response.text)
}

async fn within<T>(
    idle: Option<Duration>,
    future: impl Future<Output = T>,
) -> Result<T, ServerError> {
    match idle {
        Some(idle) => tokio::time::timeout(idle, future).await.map_err(|_| {
            ServerError::BadRequest(format!(
                "LLM stream sent nothing for {} seconds",
                idle.as_secs()
            ))
        }),
        None => Ok(future.await),
    }
}

/// Stream `request` to completion. The flag is set when the provider reports
/// that the output stopped at the length limit.
pub(crate) async fn collect_llm(
    provider: &dyn LlmProvider,
    mut request: CompletionRequest,
    idle: Option<Duration>,
) -> Result<(LlmResponse, bool), ServerError> {
    let mut stream = within(idle, open_summary_stream(provider, &mut request))
        .await?
        .map_err(|e| ServerError::BadRequest(format!("reflection LLM stream failed: {e}")))?;
    let mut text = String::new();
    let mut input_tokens: Option<i64> = None;
    let mut output_tokens: Option<i64> = None;
    let mut truncated = false;

    while let Some(chunk) = within(idle, stream.next()).await? {
        match chunk {
            // Usage may still follow a length stop, so keep reading.
            Ok(chunk) if chunk.is_truncation() => truncated = true,
            Ok(StreamChunk::Content(delta)) => text.push_str(&delta),
            Ok(StreamChunk::Usage(usage)) => {
                input_tokens = Some(usage.input_tokens as i64);
                output_tokens = Some(usage.output_tokens as i64);
            }
            Ok(StreamChunk::Done(_)) => break,
            Ok(_) => {}
            Err(err) => {
                return Err(ServerError::BadRequest(format!(
                    "reflection LLM chunk error: {err}"
                )));
            }
        }
    }
    let response = LlmResponse {
        text,
        input_tokens,
        output_tokens,
    };
    Ok((response, truncated))
}
