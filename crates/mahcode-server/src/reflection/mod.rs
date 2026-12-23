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

use mahcode_agent::summary_request::TRUNCATED_SUMMARY;
use mahcode_agent::utility::UtilityCall;
use mahcode_agent::utility_queue::Urgency;
use mahcode_core::{Message, SessionId};

use crate::AppState;
use crate::error::ServerError;
use crate::utility_model::{CombineCall, base_model_id, failure, utility_call};

pub(crate) use run::hurry_reflection;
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
/// Upper bound on one combine attempt, however steadily it streams.
const COMBINE_ATTEMPT_TIMEOUT: Duration = Duration::from_secs(1800);

fn llm_call(
    state: &AppState,
    model: &str,
    session_id: SessionId,
    system_prompt: &str,
    user_prompt: &str,
) -> Result<UtilityCall, ServerError> {
    let messages = vec![
        Message::system(session_id, system_prompt),
        Message::user(session_id, user_prompt),
    ];
    utility_call(state, model, messages)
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
    // Combine saves memory through this path too.
    let mut banner = CombineCall::enter(state, session_id);
    let reply = llm_call(state, model, session_id, system_prompt, user_prompt)?
        .idle_timeout(REFLECTION_LLM_TIMEOUT)
        .attempt_timeout(REFLECTION_LLM_TIMEOUT)
        // Extraction and merging may legitimately find nothing to say.
        .run(|event| banner.observe(&event))
        .await
        .map_err(|error| failure("reflection LLM", error))?;
    let usage = reply.usage().cloned();
    Ok(LlmResponse {
        text: reply.message.content,
        input_tokens: usage.as_ref().map(|u| u.input_tokens as i64),
        output_tokens: usage.as_ref().map(|u| u.output_tokens as i64),
    })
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
    let mut banner = CombineCall::enter(state, session_id);
    let reply = llm_call(state, model, session_id, system_prompt, user_prompt)?
        // The source chats stay locked until the job is done.
        .urgency(Urgency::waiting().outliving_stop())
        .output_limit(base_model_id(state, model))
        .idle_timeout(COMBINE_IDLE_TIMEOUT)
        .attempt_timeout(COMBINE_ATTEMPT_TIMEOUT)
        .run(|event| banner.observe(&event))
        .await
        .map_err(|error| failure("combine LLM", error))?;
    if reply.truncated {
        return Err(ServerError::BadRequest(TRUNCATED_SUMMARY.into()));
    }
    Ok(reply.message.content)
}
