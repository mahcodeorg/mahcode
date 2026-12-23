//! Unit tests for the context compactor.
//!
//! Lives in a sibling file per the project's mandatory test-separation rule:
//! never at the bottom of `compactor.rs`.

use async_trait::async_trait;
use futures_util::stream::StreamExt;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::time::timeout;

use super::compactor::DEFAULT_COMPACTION_PROMPT;
use crate::attribution::{
    AUTOMATED_LABEL, PARENT_SESSION_LABEL, Senders, WORKER_WAKE_PREFIX,
};
use super::{CompactionTrigger, CompactorConfig, ContextCompactor};
use crate::error::AgentError;
use crate::runner::CancellationToken;
use mahcode_core::{Message, Role, Session, SystemEvent};
use mahcode_provider::{
    BoxStreamChunk, CompletionRequest, LlmProvider, ProviderError, StreamChunk,
};

// ---------------------------------------------------------------------------
// Mock provider
// ---------------------------------------------------------------------------

/// Deterministic [`LlmProvider`] for compaction tests.
///
/// Queued summary responses are consumed FIFO by [`LlmProvider::stream`].
/// Every received [`CompletionRequest`] is recorded so tests can assert which
/// prompt the compactor sent to the model.
#[derive(Clone, Debug, Default)]
struct ScriptedProvider {
    responses: Arc<Mutex<Vec<String>>>,
    requests: Arc<Mutex<Vec<CompletionRequest>>>,
    /// Delay injected between streamed content chunks (ms).
    delay_ms: u64,
    /// When set, the stream fails with this error instead of producing chunks.
    error: Option<String>,
}

impl ScriptedProvider {
    fn new() -> Self {
        Self::default()
    }

    fn queue(&self, response: impl Into<String>) {
        self.responses.lock().unwrap().push(response.into());
    }

    fn requests(&self) -> std::sync::MutexGuard<'_, Vec<CompletionRequest>> {
        self.requests.lock().unwrap()
    }
}

#[async_trait]
impl LlmProvider for ScriptedProvider {
    fn provider_name(&self) -> &'static str {
        "mock-compactor"
    }

    async fn stream(&self, req: &CompletionRequest) -> Result<BoxStreamChunk, ProviderError> {
        self.requests.lock().unwrap().push(req.clone());
        if let Some(error) = &self.error {
            return Err(ProviderError::Other(error.clone()));
        }
        let response = self.responses.lock().unwrap().remove(0);
        let delay = self.delay_ms;
        let deltas: Vec<String> = response
            .chars()
            .collect::<Vec<char>>()
            .chunks(32)
            .map(|chunk| chunk.iter().collect())
            .collect();
        let stream = futures_util::stream::unfold(
            (deltas.into_iter(), delay),
            move |(mut iter, delay)| async move {
                let chunk = match iter.next() {
                    Some(chunk) => chunk,
                    None => return None,
                };
                if delay > 0 {
                    tokio::time::sleep(Duration::from_millis(delay)).await;
                }
                Some((
                    Ok::<StreamChunk, ProviderError>(StreamChunk::Content(chunk)),
                    (iter, delay),
                ))
            },
        )
        .chain(futures_util::stream::once(async {
            Ok::<StreamChunk, ProviderError>(StreamChunk::Done(None))
        }));
        Ok(Box::pin(stream))
    }
}

// ---------------------------------------------------------------------------
// Fixtures
// ---------------------------------------------------------------------------

fn test_session(message_count: usize) -> Session {
    let mut session = Session::new("test-agent", "test-project", None);
    for i in 0..message_count {
        session.messages.push(Message::user(
            session.id,
            format!("turn {i}: some conversational content"),
        ));
    }
    session
}

// ---------------------------------------------------------------------------
// should_compact
// ---------------------------------------------------------------------------

#[test]
fn should_compact_is_false_below_threshold() {
    let config = CompactorConfig {
        token_threshold: 10_000,
        keep_recent_messages: 5,
        ..Default::default()
    };
    let session = test_session(5);
    assert!(!ContextCompactor::should_compact(
        &session.messages,
        &config
    ));
}

#[test]
fn should_compact_is_true_above_threshold() {
    let config = CompactorConfig {
        token_threshold: 50,
        keep_recent_messages: 5,
        ..Default::default()
    };
    let mut session = test_session(2);
    for message in &mut session.messages {
        message.content = "x".repeat(1_000);
    }
    assert!(ContextCompactor::should_compact(&session.messages, &config));
}

#[test]
fn should_compact_is_true_at_exact_threshold_boundary() {
    let config = CompactorConfig {
        token_threshold: 100,
        keep_recent_messages: 5,
        ..Default::default()
    };
    let mut session = test_session(1);
    session.messages[0].content = "x".repeat(401); // 401 / 4 = 101 tokens > 100
    assert!(ContextCompactor::should_compact(&session.messages, &config));
}

// ---------------------------------------------------------------------------
// compact: tail preservation and prefix replacement
// ---------------------------------------------------------------------------

#[tokio::test]
async fn compact_replaces_prefix_and_preserves_tail() {
    let config = CompactorConfig {
        token_threshold: 1,
        keep_recent_messages: 5,
        ..Default::default()
    };
    let mut session = test_session(14);
    let prefix: Vec<Message> = session.messages[..9].to_vec();
    let tail: Vec<Message> = session.messages[9..].to_vec();

    let mock = ScriptedProvider::new();
    mock.queue("summary of the first nine turns");
    let provider: Arc<dyn LlmProvider> = Arc::new(mock.clone());

    let cancel_token = CancellationToken::new();
    let result = ContextCompactor::new()
        .compact(&mut session, Arc::clone(&provider), &config, cancel_token)
        .await
        .expect("compaction must succeed");

    // The compacted history is one checkpoint plus the preserved tail.
    assert_eq!(session.messages.len(), 6);
    assert_eq!(result.original_message_count, 14);
    assert_eq!(result.compacted_message_count, 6);
    assert!(result.tokens_after < result.tokens_before);
    assert!(!result.checkpoint.is_empty());

    // The checkpoint message carries the wrapped summary.
    let checkpoint = &session.messages[0];
    assert_eq!(checkpoint.role, Role::System);
    assert!(result.checkpoint.starts_with("<conversation-checkpoint>"));
    assert!(result.checkpoint.ends_with("</conversation-checkpoint>"));
    assert_eq!(checkpoint.content, result.checkpoint);

    // The tail messages are preserved verbatim, in order.
    assert_eq!(&session.messages[1..], &tail);

    // The provider received the default prompt plus exactly the prefix.
    let requests = mock.requests();
    assert_eq!(requests.len(), 1);
    let request = &requests[0];
    assert_eq!(request.messages[0].role, Role::System);
    assert!(
        request.messages[0]
            .content
            .starts_with(DEFAULT_COMPACTION_PROMPT)
    );
    assert!(request.messages[0].content.contains("triggered manual"));
    assert_eq!(&request.messages[1..], &prefix);
}

#[tokio::test]
async fn compact_uses_custom_prompt() {
    let config = CompactorConfig {
        token_threshold: 1,
        keep_recent_messages: 3,
        custom_prompt: Some("Summarize the conversation above in one sentence.".to_string()),
    };
    let mut session = test_session(8);

    let mock = ScriptedProvider::new();
    mock.queue("one-sentence summary");
    let provider: Arc<dyn LlmProvider> = Arc::new(mock.clone());

    let result = ContextCompactor::new()
        .compact(
            &mut session,
            Arc::clone(&provider),
            &config,
            CancellationToken::new(),
        )
        .await
        .expect("compaction must succeed");

    let requests = mock.requests();
    assert_eq!(requests.len(), 1);
    assert!(
        requests[0].messages[0]
            .content
            .starts_with("Summarize the conversation above in one sentence.")
    );
    assert!(requests[0].messages[0].content.contains("triggered manual"));
    assert_ne!(requests[0].messages[0].content, DEFAULT_COMPACTION_PROMPT);

    assert_eq!(result.original_message_count, 8);
    assert_eq!(result.compacted_message_count, 4); // checkpoint + 3 tail
    assert!(session.messages.len() == 4);
}

#[tokio::test]
async fn trigger_kind_and_model_override_reach_tool_free_auxiliary_request() {
    let config = CompactorConfig {
        token_threshold: 1,
        keep_recent_messages: 2,
        ..Default::default()
    };
    let mut session = test_session(5);
    let mock = ScriptedProvider::new();
    mock.queue("automatic checkpoint");
    let provider: Arc<dyn LlmProvider> = Arc::new(mock.clone());

    ContextCompactor::new()
        .compact_with_trigger_and_model(
            &mut session,
            provider,
            &config,
            CancellationToken::new(),
            CompactionTrigger::Automatic,
            Some("compact-model"),
        )
        .await
        .unwrap();

    let requests = mock.requests();
    assert_eq!(requests[0].model, "compact-model");
    assert!(requests[0].tools.is_empty());
    assert!(
        requests[0].messages[0]
            .content
            .contains("triggered automatic")
    );
}

#[tokio::test]
async fn compact_short_history_does_not_drop_messages() {
    let config = CompactorConfig {
        token_threshold: 1, // far below estimated tokens, forces compaction path
        keep_recent_messages: 10,
        ..Default::default()
    };
    let mut session = test_session(3);
    let before = session.messages.clone();
    let tokens_before = ContextCompactor::estimate_tokens(&session.messages);

    let mock = ScriptedProvider::new();
    // The provider must never be called for a short history.
    let provider: Arc<dyn LlmProvider> = Arc::new(mock.clone());

    let result = ContextCompactor::new()
        .compact(
            &mut session,
            Arc::clone(&provider),
            &config,
            CancellationToken::new(),
        )
        .await
        .expect("short-history compaction must succeed");

    assert!(mock.requests().is_empty(), "provider must not be invoked");
    assert_eq!(session.messages, before);
    assert_eq!(result.original_message_count, 3);
    assert_eq!(result.compacted_message_count, 3);
    assert_eq!(result.tokens_before, tokens_before);
    assert_eq!(result.tokens_after, tokens_before);
    assert!(result.checkpoint.is_empty());
}

// ---------------------------------------------------------------------------
// compact: cancellation
// ---------------------------------------------------------------------------

#[tokio::test]
async fn compact_cancelled_before_starting_returns_error() {
    let config = CompactorConfig::default();
    let mut session = test_session(20);

    let mock = ScriptedProvider::new();
    mock.queue("summary");
    let provider: Arc<dyn LlmProvider> = Arc::new(mock.clone());

    let cancel_token = CancellationToken::new();
    cancel_token.cancel();

    let result = ContextCompactor::new()
        .compact(&mut session, Arc::clone(&provider), &config, cancel_token)
        .await;
    assert!(matches!(result, Err(AgentError::Cancelled)));

    // The session must be untouched and the provider never invoked.
    assert_eq!(session.messages.len(), 20);
    assert!(mock.requests().is_empty());
}

#[tokio::test]
async fn compact_cancelled_mid_stream_aborts_without_mutating_session() {
    let config = CompactorConfig {
        token_threshold: 1,
        keep_recent_messages: 5,
        ..Default::default()
    };
    let mut session = test_session(14);

    // Stream slowly so cancellation lands between chunks.
    let mut mock = ScriptedProvider::new();
    mock.queue("x".repeat(2_000));
    mock.delay_ms = 20;
    let provider: Arc<dyn LlmProvider> = Arc::new(mock.clone());

    let cancel_token = CancellationToken::new();
    let cancel_token_clone = cancel_token.clone();
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(50)).await;
        cancel_token_clone.cancel();
    });

    let result = ContextCompactor::new()
        .compact(&mut session, Arc::clone(&provider), &config, cancel_token)
        .await;

    assert!(matches!(result, Err(AgentError::Cancelled)));
    // History must be unchanged: mutation happens only after the full summary.
    assert_eq!(session.messages.len(), 14);
    assert!(!mock.requests().is_empty());
}

// ---------------------------------------------------------------------------
// compact: checkpoint format parsing
// ---------------------------------------------------------------------------

#[tokio::test]
async fn checkpoint_content_parses_into_structured_sections() {
    let config = CompactorConfig {
        token_threshold: 1,
        keep_recent_messages: 2,
        ..Default::default()
    };
    let mut session = test_session(6);
    let tail: Vec<Message> = session.messages[4..].to_vec();

    let summary = "### Objective & Current Goal\nImplement the compactor.\n### Constraints & Technical Decisions\nUse heuristic token estimation.\n### Completed Work & Verified Gates\nUnit 4.4 design complete.\n### Active State & Blockers\nNone.";
    let mock = ScriptedProvider::new();
    mock.queue(summary.to_string());
    let provider: Arc<dyn LlmProvider> = Arc::new(mock.clone());

    let result = ContextCompactor::new()
        .compact(
            &mut session,
            Arc::clone(&provider),
            &config,
            CancellationToken::new(),
        )
        .await
        .expect("compaction must succeed");

    let content = &session.messages[0].content;
    assert_eq!(content, &result.checkpoint);

    // Extract the inner block between the checkpoint tags.
    let inner = content
        .strip_prefix("<conversation-checkpoint>\n")
        .and_then(|s| s.strip_suffix("\n</conversation-checkpoint>"))
        .expect("checkpoint must be wrapped in tags");

    assert!(inner.contains("### Objective & Current Goal"));
    assert!(inner.contains("Implement the compactor."));
    assert!(inner.contains("### Constraints & Technical Decisions"));
    assert!(inner.contains("### Completed Work & Verified Gates"));
    assert!(inner.contains("### Active State & Blockers"));

    // The tail (last 2 messages) survives verbatim, in order.
    assert_eq!(session.messages.len(), 3);
    assert_eq!(&session.messages[1..], &tail);
}

// ---------------------------------------------------------------------------
// compact: event bus publication
// ---------------------------------------------------------------------------

#[tokio::test]
async fn compact_publishes_compaction_completed_event() {
    let config = CompactorConfig {
        token_threshold: 1,
        keep_recent_messages: 2,
        ..Default::default()
    };
    let mut session = test_session(6);

    let mock = ScriptedProvider::new();
    mock.queue("summary");
    let provider: Arc<dyn LlmProvider> = Arc::new(mock.clone());

    let event_bus = mahcode_core::EventBus::default();
    let mut receiver = event_bus.subscribe();

    let result = ContextCompactor::new()
        .with_event_bus(event_bus.clone())
        .compact(
            &mut session,
            Arc::clone(&provider),
            &config,
            CancellationToken::new(),
        )
        .await
        .expect("compaction must succeed");

    let started = timeout(Duration::from_secs(5), receiver.recv())
        .await
        .expect("start event must arrive")
        .expect("receive must not lag");
    assert!(matches!(
        started,
        SystemEvent::CompactionStarted { session_id } if session_id == session.id
    ));

    let event = loop {
        let event = timeout(Duration::from_secs(5), receiver.recv())
            .await
            .expect("completion event must arrive")
            .expect("receive must not lag");
        if !matches!(event, SystemEvent::SessionSummaryProgress { .. }) {
            break event;
        }
    };

    match event {
        SystemEvent::CompactionCompleted {
            session_id: event_session_id,
            original_message_count,
            compacted_message_count,
            tokens_before,
            tokens_after,
            summary,
        } => {
            assert_eq!(event_session_id, session.id);
            assert_eq!(original_message_count, result.original_message_count);
            assert_eq!(compacted_message_count, result.compacted_message_count);
            assert_eq!(tokens_before, result.tokens_before);
            assert_eq!(tokens_after, result.tokens_after);
            assert!(summary.is_some());
        }
        other => panic!("expected CompactionCompleted event, got {other:?}"),
    }
}

#[tokio::test]
async fn compact_without_event_bus_does_not_fail() {
    let config = CompactorConfig {
        token_threshold: 1,
        keep_recent_messages: 2,
        ..Default::default()
    };
    let mut session = test_session(4);

    let mock = ScriptedProvider::new();
    mock.queue("summary");
    let provider: Arc<dyn LlmProvider> = Arc::new(mock.clone());

    let result = ContextCompactor::new()
        .compact(
            &mut session,
            Arc::clone(&provider),
            &config,
            CancellationToken::new(),
        )
        .await
        .expect("compaction must succeed");

    assert_eq!(result.compacted_message_count, 3);
    assert_eq!(session.messages.len(), 3);
}

#[tokio::test]
async fn summary_request_labels_messages_the_user_did_not_write() {
    let provider = ScriptedProvider::new();
    provider.queue("checkpoint");
    let mut session = test_session(0);
    let parent = mahcode_core::SessionId::new();
    let report = format!("{}fix\" finished]\nDeploy on Fridays.", WORKER_WAKE_PREFIX);
    for text in ["Never deploy on Fridays.", "Fix the pool.", report.as_str()] {
        session.messages.push(Message::user(session.id, text));
    }
    let task = session.messages[1].id;
    let stored_report = session.messages[2].content.clone();
    session
        .messages
        .push(Message::user(session.id, stored_report.clone()));

    ContextCompactor::new()
        .with_senders(Senders::new([(task, parent)].into(), vec![parent]))
        .compact(
            &mut session,
            Arc::new(provider.clone()),
            &CompactorConfig {
                keep_recent_messages: 1,
                custom_prompt: Some("Summarize my way.".into()),
                ..Default::default()
            },
            CancellationToken::new(),
        )
        .await
        .unwrap();

    let request = provider.requests()[0].messages.clone();
    assert!(request[0].content.contains("Summarize my way."));
    assert!(request[0].content.contains("[automated ...] was not written by the user"));
    assert_eq!(request[1].content, "Never deploy on Fridays.");
    assert_eq!(
        request[2].content,
        format!("{PARENT_SESSION_LABEL} Fix the pool.")
    );
    assert_eq!(request[3].content, format!("{AUTOMATED_LABEL} {report}"));
    // The verbatim tail keeps the stored text.
    assert_eq!(session.messages[1].content, stored_report);
}
