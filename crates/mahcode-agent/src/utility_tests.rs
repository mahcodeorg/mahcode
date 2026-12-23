//! Paused-time tests of the utility call and its shared retry policy.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use async_trait::async_trait;
use mahcode_core::{Message, SessionId, TokenUsage};
use mahcode_provider::{
    BoxStreamChunk, CompletionRequest, LlmProvider, ProviderError, StreamChunk,
};
use tokio::time::Instant;

use super::{ReplyRequirement, UtilityCall, UtilityError, UtilityEvent, UtilityReply};
use crate::retry::RetryPolicy;
use crate::runner::CancellationToken;

enum Step {
    OpenFails(ProviderError),
    Stream(Vec<Result<StreamChunk, ProviderError>>),
    /// Never opens.
    Hang,
}

#[derive(Default)]
struct Scripted {
    steps: Mutex<Vec<Step>>,
    calls: AtomicUsize,
    caps: Mutex<Vec<Option<u32>>>,
}

#[async_trait]
impl LlmProvider for Scripted {
    fn provider_name(&self) -> &'static str {
        "scripted"
    }

    async fn stream(&self, req: &CompletionRequest) -> Result<BoxStreamChunk, ProviderError> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        self.caps.lock().unwrap().push(req.max_tokens);
        let step = {
            let mut steps = self.steps.lock().unwrap();
            if steps.is_empty() {
                Step::OpenFails(busy())
            } else {
                steps.remove(0)
            }
        };
        match step {
            Step::OpenFails(error) => Err(error),
            Step::Stream(chunks) => Ok(Box::pin(futures_util::stream::iter(chunks))),
            Step::Hang => std::future::pending().await,
        }
    }
}

fn busy() -> ProviderError {
    ProviderError::ApiError {
        status: 503,
        message: "overloaded".into(),
    }
}

fn scripted(steps: Vec<Step>) -> Arc<Scripted> {
    Arc::new(Scripted {
        steps: Mutex::new(steps),
        ..Default::default()
    })
}

fn text(content: &str) -> Step {
    Step::Stream(vec![
        Ok(StreamChunk::Content(content.into())),
        Ok(StreamChunk::Usage(TokenUsage {
            output_tokens: 7,
            ..Default::default()
        })),
        Ok(StreamChunk::Done(None)),
    ])
}

fn broken_after(content: &str) -> Step {
    Step::Stream(vec![
        Ok(StreamChunk::Content(content.into())),
        Err(ProviderError::Stream("connection reset".into())),
    ])
}

fn call(provider: &Arc<Scripted>) -> UtilityCall {
    UtilityCall::new(
        Arc::clone(provider) as Arc<dyn LlmProvider>,
        "model",
        vec![Message::user(SessionId::new(), "hi")],
    )
}

/// Run `call`, returning the result, the preview a UI would show and the
/// announced retry delays.
async fn run(call: UtilityCall) -> (Result<UtilityReply, UtilityError>, String, Vec<u64>) {
    let mut preview = String::new();
    let mut delays = Vec::new();
    let result = call
        .run(|event| match event {
            UtilityEvent::Content(delta) | UtilityEvent::Thinking(delta) => preview.push_str(delta),
            UtilityEvent::Retrying(notice) => {
                delays.push(notice.retry_in_seconds);
                if notice.discard {
                    preview.clear();
                }
            }
            UtilityEvent::Queued | UtilityEvent::Dequeued => {}
        })
        .await;
    (result, preview, delays)
}

#[tokio::test(start_paused = true)]
async fn recovers_from_open_and_midway_failures_and_discards_partial_text() {
    let provider = scripted(vec![
        Step::OpenFails(busy()),
        broken_after("half a docu"),
        Step::OpenFails(ProviderError::RateLimit("slow down".into())),
        broken_after("another half"),
        text("the document"),
    ]);
    let (result, preview, delays) = run(call(&provider)).await;
    let reply = result.unwrap();
    assert_eq!(reply.text(), "the document");
    assert_eq!(preview, "the document");
    assert_eq!(reply.usage().unwrap().output_tokens, 7);
    assert!(!reply.truncated);
    assert_eq!(delays, [3, 4, 5, 6]);
}

#[tokio::test(start_paused = true)]
async fn attempt_limit_and_delays_match_the_session() {
    let provider = scripted(Vec::new());
    let started = Instant::now();
    let (result, _, delays) = run(call(&provider)).await;
    assert!(matches!(result, Err(UtilityError::Provider(ProviderError::ApiError { status: 503, .. }))));
    assert_eq!(provider.calls.load(Ordering::SeqCst), 11);
    assert_eq!(delays, (3..=12).collect::<Vec<u64>>());
    assert_eq!(started.elapsed().as_secs(), 75);

    let provider = scripted(Vec::new());
    let (_, _, delays) = run(call(&provider).retry(RetryPolicy::new(2))).await;
    assert_eq!(delays, [3, 4]);
    assert_eq!(provider.calls.load(Ordering::SeqCst), 3);
}

#[tokio::test(start_paused = true)]
async fn long_quota_window_and_permanent_errors_fail_at_once() {
    for error in [
        ProviderError::RateLimit("5-hour usage limit reached, resets in 1h 14m".into()),
        ProviderError::Authentication("bad key".into()),
        ProviderError::InvalidRequest("unknown model".into()),
    ] {
        let provider = scripted(vec![Step::OpenFails(error)]);
        let (result, _, delays) = run(call(&provider)).await;
        assert!(matches!(result, Err(UtilityError::Provider(_))));
        assert!(delays.is_empty());
        assert_eq!(provider.calls.load(Ordering::SeqCst), 1);
    }
}

#[tokio::test(start_paused = true)]
async fn empty_reply_is_retried() {
    let provider = scripted(vec![text("  "), text("answer")]);
    let (result, _, delays) = run(call(&provider)).await;
    assert_eq!(result.unwrap().text(), "answer");
    assert_eq!(delays, [3]);

    let provider = scripted(vec![Step::Stream(Vec::new()), Step::Stream(Vec::new())]);
    let (result, _, _) = run(call(&provider).retry(RetryPolicy::new(1))).await;
    assert!(matches!(result, Err(UtilityError::Empty)));

    let provider = scripted(vec![Step::Stream(Vec::new())]);
    let (result, _, delays) = run(call(&provider).require(ReplyRequirement::Nothing)).await;
    assert!(result.is_ok() && delays.is_empty());
}

#[tokio::test(start_paused = true)]
async fn truncation_is_reported_and_not_retried() {
    let provider = scripted(vec![Step::Stream(vec![
        Ok(StreamChunk::Content("cut".into())),
        Ok(StreamChunk::Done(Some("length".into()))),
        Ok(StreamChunk::Usage(TokenUsage {
            output_tokens: 9,
            ..Default::default()
        })),
    ])]);
    let (result, _, delays) = run(call(&provider)).await;
    let reply = result.unwrap();
    assert!(reply.truncated && delays.is_empty());
    assert_eq!(reply.usage().unwrap().output_tokens, 9);
}

#[tokio::test(start_paused = true)]
async fn silent_stream_and_slow_attempt_time_out_per_attempt() {
    let provider = scripted(vec![Step::Hang, text("late")]);
    let started = Instant::now();
    let (result, _, _) = run(call(&provider).idle_timeout(Duration::from_secs(90))).await;
    assert_eq!(result.unwrap().text(), "late");
    assert_eq!(started.elapsed().as_secs(), 93);

    let provider = scripted(vec![Step::Hang, Step::Hang, text("third")]);
    let limit = Duration::from_secs(30);
    let (result, _, delays) = run(call(&provider).attempt_timeout(limit)).await;
    assert_eq!(result.unwrap().text(), "third");
    assert_eq!(delays, [3, 4]);
}

/// Streams `chunks` with a pause before each.
struct Slow {
    pause: Duration,
    chunks: usize,
}

#[async_trait]
impl LlmProvider for Slow {
    fn provider_name(&self) -> &'static str {
        "slow"
    }

    async fn stream(&self, _: &CompletionRequest) -> Result<BoxStreamChunk, ProviderError> {
        let pause = self.pause;
        Ok(Box::pin(futures_util::stream::unfold(
            self.chunks,
            move |left| async move {
                if left == 0 {
                    return None;
                }
                tokio::time::sleep(pause).await;
                Some((Ok(StreamChunk::Content("x".into())), left - 1))
            },
        )))
    }
}

#[tokio::test(start_paused = true)]
async fn a_steady_stream_may_outlast_the_idle_limit() {
    let provider = Arc::new(Slow {
        pause: Duration::from_secs(50),
        chunks: 10,
    });
    let reply = UtilityCall::new(provider, "model", Vec::new())
        .run(|_| {})
        .await
        .unwrap();
    assert_eq!(reply.text().len(), 10);
}

#[tokio::test(start_paused = true)]
async fn compaction_and_watchdog_survive_temporary_failures() {
    use crate::compactor::{CompactorConfig, ContextCompactor};
    use crate::watchdog::{WatchdogEvaluationRequest, WatchdogEvaluator};
    use crate::watchdog_config::{WatchdogMode, WatchdogSettings};

    let provider = scripted(vec![Step::OpenFails(busy()), broken_after("half"), text("kept facts")]);
    let mut session = mahcode_core::Session::new("coder", "project", None);
    session.messages = (0..6)
        .map(|index| Message::user(session.id, format!("message {index}")))
        .collect();
    let config = CompactorConfig {
        keep_recent_messages: 1,
        ..Default::default()
    };
    let result = ContextCompactor::new()
        .compact(&mut session, provider.clone(), &config, CancellationToken::new())
        .await
        .unwrap();
    assert!(result.checkpoint.contains("kept facts"));

    let provider = scripted(vec![Step::OpenFails(busy()), broken_after("half"), text("all fine")]);
    let dir = tempfile::tempdir().unwrap();
    let settings = WatchdogSettings::parse("---\nenabled: true\n---\nWatch.").unwrap();
    WatchdogEvaluator::new(provider.clone(), Default::default(), dir.path())
        .evaluate(WatchdogEvaluationRequest {
            session_id: session.id,
            model: "model",
            settings: &settings,
            mode: WatchdogMode::ReactingToStop,
            activity: "idle",
            transcript_snapshot: Message::user(session.id, "transcript"),
            cancel_token: CancellationToken::new(),
            on_thinking: None,
        })
        .await
        .unwrap();
    assert_eq!(provider.calls.load(Ordering::SeqCst), 3);
}

#[tokio::test(start_paused = true)]
async fn cancel_ends_a_retry_wait_at_once() {
    let provider = scripted(Vec::new());
    let token = CancellationToken::new();
    let stopper = token.clone();
    let started = Instant::now();
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(1_000)).await;
        stopper.cancel();
    });
    let (result, _, _) = run(call(&provider).cancel(token)).await;
    assert!(matches!(result, Err(UtilityError::Cancelled)));
    assert!(started.elapsed() < Duration::from_millis(1_100));
    assert_eq!(provider.calls.load(Ordering::SeqCst), 1);
}

#[tokio::test(start_paused = true)]
async fn output_cap_fallback_does_not_spend_retries() {
    let rejected = || ProviderError::InvalidRequest("max_tokens is too large".into());
    let provider = scripted(vec![
        Step::OpenFails(rejected()),
        Step::OpenFails(busy()),
        // Rejected inside the stream, before any output.
        Step::Stream(vec![Err(rejected())]),
        text("fits"),
    ]);
    let (result, _, delays) = run(call(&provider).output_limit("model")).await;
    assert_eq!(result.unwrap().text(), "fits");
    assert_eq!(delays, [3], "only the 503 counts");
    let caps = provider.caps.lock().unwrap().clone();
    assert_eq!(caps, [Some(32_000), Some(8_192), Some(8_192), None]);
}
