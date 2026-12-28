//! The one way to make a utility model call: everything that is not a
//! session's own turn (compaction, handoff, watchdog, titles, commit messages,
//! reflection, combine, ...).
//!
//! A [`UtilityCall`] streams the reply to the caller and repeats failed
//! requests with the session runner's [`RetryPolicy`]. New utility code must
//! use it instead of calling [`LlmProvider::stream`]; a test enforces this.

use std::sync::Arc;
use std::time::Duration;

use futures_util::StreamExt;
use mahcode_core::{Message, SessionId, TokenUsage, ToolDefinition};
use mahcode_provider::{
    CompletionRequest, LlmProvider, ProviderError, StreamAccumulator, StreamChunk, ThinkingConfig,
};

use crate::retry::{PROVIDER_STREAM_IDLE_TIMEOUT, RetryPolicy};
use crate::runner::CancellationToken;
use crate::summary_request::{lower_output_cap, open_summary_stream, set_summary_output_limit_for};
use crate::utility_queue::{Permit, Urgency, UtilityQueue};

/// A wait for a slot shorter than this is not reported.
const QUEUE_NOTICE_AFTER: Duration = Duration::from_secs(1);
/// A long wait is reported again, for views opened in the meantime.
const QUEUE_NOTICE_EVERY: Duration = Duration::from_secs(3);

/// What a reply must contain. A reply without it is retried.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ReplyRequirement {
    /// Some answer text.
    #[default]
    Text,
    /// Text, reasoning or a tool call.
    AnyOutput,
    /// Saying nothing is a valid answer.
    Nothing,
}

/// A failed attempt that is about to be repeated.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RetryNotice {
    /// One-based retry number.
    pub attempt: usize,
    pub max_retries: usize,
    pub retry_in_seconds: u64,
    pub error: String,
    /// Content or thinking of the failed attempt was delivered: discard it.
    pub discard: bool,
}

/// Live output of a call.
#[derive(Debug)]
pub enum UtilityEvent<'a> {
    Content(&'a str),
    Thinking(&'a str),
    Retrying(&'a RetryNotice),
    /// Still waiting for a free slot; repeated while the wait lasts.
    Queued,
    /// The wait that was reported is over.
    Dequeued,
}

/// The finished reply.
#[derive(Clone, Debug)]
pub struct UtilityReply {
    /// The assembled assistant message (text, reasoning, tool calls, usage).
    pub message: Message,
    /// The output stopped at the length limit. Never retried.
    pub truncated: bool,
}

impl UtilityReply {
    pub fn text(&self) -> &str {
        &self.message.content
    }

    pub fn usage(&self) -> Option<&TokenUsage> {
        self.message.token_usage.as_ref()
    }
}

/// Why a call produced no reply. Retries are already used up.
#[derive(Debug, thiserror::Error)]
pub enum UtilityError {
    #[error("the request was stopped")]
    Cancelled,
    #[error("the model returned an empty reply")]
    Empty,
    #[error("{0}")]
    Provider(ProviderError),
}

/// One utility model request.
pub struct UtilityCall {
    provider: Arc<dyn LlmProvider>,
    request: CompletionRequest,
    limit_model: Option<String>,
    retry: RetryPolicy,
    idle_timeout: Duration,
    attempt_timeout: Option<Duration>,
    require: ReplyRequirement,
    cancel: CancellationToken,
    urgency: Option<Urgency>,
    queue: Arc<UtilityQueue>,
}

/// The queue of a call that names none. Unit tests of this crate each get their
/// own, so one test never waits for another.
fn default_queue() -> Arc<UtilityQueue> {
    #[cfg(test)]
    return UtilityQueue::new(crate::utility_queue::DEFAULT_UTILITY_CONCURRENCY);
    #[cfg(not(test))]
    UtilityQueue::global()
}

impl UtilityCall {
    pub fn new(
        provider: Arc<dyn LlmProvider>,
        model: impl Into<String>,
        messages: Vec<Message>,
    ) -> Self {
        Self::from_request(provider, CompletionRequest::new(model, messages))
    }

    pub fn from_request(provider: Arc<dyn LlmProvider>, request: CompletionRequest) -> Self {
        Self {
            provider,
            request,
            limit_model: None,
            retry: RetryPolicy::default(),
            idle_timeout: PROVIDER_STREAM_IDLE_TIMEOUT,
            attempt_timeout: None,
            require: ReplyRequirement::Text,
            cancel: CancellationToken::new(),
            urgency: None,
            queue: default_queue(),
        }
    }

    /// The request as configured so far.
    pub fn request(&self) -> &CompletionRequest {
        &self.request
    }

    pub fn effort(mut self, effort: Option<String>) -> Self {
        self.request.thinking = effort.map(ThinkingConfig::for_effort);
        self
    }

    /// Ask for a summary's output room, within the limit of `model_id`. A
    /// rejected cap is lowered without spending a retry.
    pub fn output_limit(mut self, model_id: impl Into<String>) -> Self {
        self.limit_model = Some(model_id.into());
        self
    }

    pub fn images(mut self, supported: bool) -> Self {
        self.request.supports_images = supported;
        self
    }

    pub fn tools(mut self, tools: Vec<ToolDefinition>) -> Self {
        self.request = self.request.with_tools(tools);
        self
    }

    pub fn retry(mut self, policy: RetryPolicy) -> Self {
        self.retry = policy;
        self
    }

    /// Longest silence tolerated, when opening and between chunks.
    pub fn idle_timeout(mut self, timeout: Duration) -> Self {
        self.idle_timeout = timeout;
        self
    }

    /// Upper bound on one attempt, however steadily it streams.
    pub fn attempt_timeout(mut self, timeout: Duration) -> Self {
        self.attempt_timeout = Some(timeout);
        self
    }

    pub fn require(mut self, requirement: ReplyRequirement) -> Self {
        self.require = requirement;
        self
    }

    pub fn cancel(mut self, token: CancellationToken) -> Self {
        self.cancel = token;
        self
    }

    /// Say whether someone waits for this call. Without this it takes the
    /// surrounding [`Urgency::scope`], and else counts as background.
    pub fn urgency(mut self, urgency: Urgency) -> Self {
        self.urgency = Some(urgency);
        self
    }

    /// Wait in another queue than the process's. For tests.
    pub fn in_queue(mut self, queue: Arc<UtilityQueue>) -> Self {
        self.queue = queue;
        self
    }

    /// Wait for a slot, reporting a wait long enough to notice.
    async fn slot<F>(&self, urgency: &Urgency, on_event: &mut F) -> Result<Permit, UtilityError>
    where
        F: FnMut(UtilityEvent<'_>) + Send,
    {
        let session_id = session_of(&self.request);
        let acquire = self.queue.acquire(session_id, urgency.clone());
        tokio::pin!(acquire);
        let mut notice = Box::pin(tokio::time::sleep(QUEUE_NOTICE_AFTER));
        let mut reported = false;
        loop {
            tokio::select! {
                biased;
                () = self.cancel.cancelled() => return Err(UtilityError::Cancelled),
                permit = &mut acquire => {
                    let permit = permit.map_err(|_| UtilityError::Cancelled)?;
                    if reported {
                        on_event(UtilityEvent::Dequeued);
                    }
                    return Ok(permit);
                }
                () = &mut notice => {
                    reported = true;
                    on_event(UtilityEvent::Queued);
                    notice
                        .as_mut()
                        .reset(tokio::time::Instant::now() + QUEUE_NOTICE_EVERY);
                }
            }
        }
    }

    /// Run the request until it succeeds, fails for good or is cancelled.
    /// Dropping the future stops it too.
    pub async fn run<F>(mut self, mut on_event: F) -> Result<UtilityReply, UtilityError>
    where
        F: FnMut(UtilityEvent<'_>) + Send,
    {
        if let Some(model) = self.limit_model.take() {
            set_summary_output_limit_for(&mut self.request, &model);
        }
        let cancel = self.cancel.clone();
        let urgency = self
            .urgency
            .take()
            .or_else(Urgency::current)
            .unwrap_or_else(Urgency::background);
        let mut retries = 0;
        loop {
            if cancel.is_cancelled() {
                return Err(UtilityError::Cancelled);
            }
            let permit = self.slot(&urgency, &mut on_event).await?;
            let mut streamed = false;
            let outcome = {
                let attempt = attempt(
                    self.provider.as_ref(),
                    &mut self.request,
                    self.idle_timeout,
                    &mut on_event,
                    &mut streamed,
                );
                let bounded = async {
                    match self.attempt_timeout {
                        Some(limit) => tokio::time::timeout(limit, attempt)
                            .await
                            .unwrap_or_else(|_| {
                                Err(ProviderError::Stream(format!(
                                    "provider did not finish within {} seconds",
                                    limit.as_secs()
                                )))
                            }),
                        None => attempt.await,
                    }
                };
                tokio::select! {
                    outcome = bounded => outcome,
                    () = cancel.cancelled() => return Err(UtilityError::Cancelled),
                }
            };
            drop(permit);
            let (error, empty) = match outcome {
                Ok(reply) if satisfies(&reply, self.require) => return Ok(reply),
                Ok(_) => (
                    ProviderError::Stream("provider returned an empty reply".into()),
                    true,
                ),
                Err(error) => (error, false),
            };
            let retry = match self.retry.next(retries, error) {
                Ok(retry) => retry,
                Err(_) if empty => return Err(UtilityError::Empty),
                Err(error) => return Err(UtilityError::Provider(error)),
            };
            retries = retry.attempt;
            let notice = RetryNotice {
                attempt: retry.attempt,
                max_retries: self.retry.max_retries,
                retry_in_seconds: retry.delay.as_secs(),
                error: retry.error.to_string(),
                discard: streamed,
            };
            let session_id = session_of(&self.request);
            tracing::warn!(
                %session_id,
                attempt = notice.attempt,
                max_retries = notice.max_retries,
                retry_in_seconds = notice.retry_in_seconds,
                error = %notice.error,
                "utility model call failed; retrying"
            );
            on_event(UtilityEvent::Retrying(&notice));
            tokio::select! {
                () = tokio::time::sleep(retry.delay) => {}
                () = cancel.cancelled() => return Err(UtilityError::Cancelled),
            }
        }
    }
}

fn satisfies(reply: &UtilityReply, requirement: ReplyRequirement) -> bool {
    let text = !reply.message.content.trim().is_empty();
    reply.truncated
        || match requirement {
            ReplyRequirement::Text => text,
            ReplyRequirement::AnyOutput => {
                text || !reply.message.tool_calls.is_empty()
                    || reply.message.thinking.as_deref().is_some_and(|t| !t.is_empty())
            }
            ReplyRequirement::Nothing => true,
        }
}

fn silent(what: &str, idle: Duration) -> ProviderError {
    ProviderError::Stream(format!(
        "provider {what} for {} seconds",
        idle.as_secs()
    ))
}

fn session_of(request: &CompletionRequest) -> SessionId {
    request
        .messages
        .first()
        .map_or_else(SessionId::new, |message| message.session_id)
}

/// One request, including the output-cap fallback.
async fn attempt<F>(
    provider: &dyn LlmProvider,
    request: &mut CompletionRequest,
    idle: Duration,
    on_event: &mut F,
    streamed: &mut bool,
) -> Result<UtilityReply, ProviderError>
where
    F: FnMut(UtilityEvent<'_>) + Send,
{
    let session_id = session_of(request);
    'request: loop {
        let mut stream = tokio::time::timeout(idle, open_summary_stream(provider, request))
            .await
            .map_err(|_| silent("did not open a response stream", idle))??;
        let mut reply = StreamAccumulator::new(session_id);
        let mut truncated = false;
        while let Some(chunk) = tokio::time::timeout(idle, stream.next())
            .await
            .map_err(|_| silent("stream sent no event", idle))?
        {
            let chunk = match chunk {
                Ok(chunk) => chunk,
                Err(error) if !*streamed && lower_output_cap(request, &error) => continue 'request,
                Err(_) if truncated => break,
                Err(error) => return Err(error),
            };
            if chunk.is_truncation() {
                // Usage may still follow a length stop, so keep reading.
                truncated = true;
                continue;
            }
            match &chunk {
                StreamChunk::Content(delta) if !delta.is_empty() => {
                    *streamed = true;
                    on_event(UtilityEvent::Content(delta));
                }
                StreamChunk::Thinking(delta) if !delta.is_empty() => {
                    *streamed = true;
                    on_event(UtilityEvent::Thinking(delta));
                }
                StreamChunk::Done(_) => break,
                _ => {}
            }
            reply.process_chunk(chunk)?;
        }
        return Ok(UtilityReply {
            message: reply.into_message(),
            truncated,
        });
    }
}

#[cfg(test)]
#[path = "utility_tests.rs"]
mod tests;
