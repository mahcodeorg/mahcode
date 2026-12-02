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

use std::time::Duration;

use futures_util::StreamExt;
use mahcode_core::{Message, SessionId};
use mahcode_provider::{CompletionRequest, StreamChunk};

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

/// Invoke the configured reflection model with a system + user message and collect
/// the streamed text and token usage.
pub(crate) async fn call_reflection_llm(
    state: &AppState,
    model: &str,
    session_id: SessionId,
    system_prompt: &str,
    user_prompt: &str,
) -> Result<LlmResponse, ServerError> {
    let (provider, api_model) = resolve_title_provider_and_model(state, Some(model));
    let request = CompletionRequest::new(
        &api_model,
        vec![
            Message::system(session_id, system_prompt),
            Message::user(session_id, user_prompt),
        ],
    );

    let result = tokio::time::timeout(REFLECTION_LLM_TIMEOUT, async {
        let mut stream = provider
            .stream(&request)
            .await
            .map_err(|e| ServerError::BadRequest(format!("reflection LLM stream failed: {e}")))?;
        let mut text = String::new();
        let mut input_tokens: Option<i64> = None;
        let mut output_tokens: Option<i64> = None;

        while let Some(chunk) = stream.next().await {
            match chunk {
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
        Ok(LlmResponse {
            text,
            input_tokens,
            output_tokens,
        })
    })
    .await;

    match result {
        Ok(inner) => inner,
        Err(_) => Err(ServerError::BadRequest(
            "reflection LLM request timed out".into(),
        )),
    }
}
