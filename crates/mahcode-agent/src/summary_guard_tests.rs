//! Tests for the summarizer safety net and its use in native compaction.

use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use mahcode_core::{Message, Session};
use mahcode_provider::{
    BoxStreamChunk, CompletionRequest, LlmProvider, ProviderError, StreamChunk,
};

use crate::compactor::{CompactorConfig, ContextCompactor};
use crate::runner::CancellationToken;
use crate::summary_guard::*;
use crate::system_prompts::{CHECKPOINT_BUDGET_RULE, SHARED_SUMMARY_RULES};

/// Replies are consumed in order; every request is recorded.
#[derive(Default)]
struct Scripted {
    replies: Mutex<Vec<String>>,
    requests: Mutex<Vec<CompletionRequest>>,
}

#[async_trait]
impl LlmProvider for Scripted {
    fn provider_name(&self) -> &'static str {
        "scripted-guard"
    }

    async fn stream(&self, request: &CompletionRequest) -> Result<BoxStreamChunk, ProviderError> {
        self.requests.lock().unwrap().push(request.clone());
        let reply = self.replies.lock().unwrap().remove(0);
        Ok(Box::pin(futures_util::stream::iter(vec![Ok(
            StreamChunk::Content(reply),
        )])))
    }
}

fn facts(count: usize) -> String {
    (0..count)
        .map(|i| format!("- changed crates/demo/src/module_{i}.rs in commit abc{i:04}f"))
        .collect::<Vec<_>>()
        .join("\n")
}

#[test]
fn identifiers_cover_paths_shas_and_uuids_but_not_prose() {
    let found = extract_identifiers(
        "See `crates/a/src/lib.rs:42`, commit 9fceb02, session 2ad2ece2-6d98-4a5b-87c8-f3dad1aac96e \
         and/or done/running, /compact, 1234567, </previous-checkpoint>.",
    );
    assert_eq!(
        found.into_iter().collect::<Vec<_>>(),
        vec![
            "2ad2ece2-6d98-4a5b-87c8-f3dad1aac96e",
            "9fceb02",
            "crates/a/src/lib.rs",
        ]
    );
}

#[test]
fn retention_flags_drastic_loss_but_tolerates_dropping_old_items() {
    let baseline = facts(60);
    assert_eq!(assess_retention(&[], "x", 40_000), None);
    // A quarter of old resolved items removed is legitimate.
    assert_eq!(assess_retention(&[&baseline], &facts(45), 40_000), None);
    let loss = assess_retention(&[&baseline], "All good.", 40_000).expect("loss");
    assert!(loss.missing_identifiers.len() > 100);
    assert!(retry_feedback(&loss).contains("crates/demo/src/module_0.rs"));
    // Same length but identifiers gone.
    let vague = "did various work\n".repeat(baseline.len() / 17);
    assert!(assess_retention(&[&baseline], &vague, 40_000).is_some());
}

#[test]
fn over_budget_baselines_may_be_condensed_and_carry_over_is_bounded() {
    let huge = facts(2_000);
    assert!(huge.len() > CHECKPOINT_BUDGET_CHARS * 2);
    let condensed = condense(&huge, CHECKPOINT_BUDGET_CHARS);
    assert!(condensed.chars().count() <= CHECKPOINT_BUDGET_CHARS);
    assert!(condensed.contains("module_1999.rs"), "newest are kept");
    assert_eq!(
        assess_retention(&[&huge], &condensed, CHECKPOINT_BUDGET_CHARS),
        None,
        "condensing to the budget is not a loss"
    );

    let carried = with_carry_over("short", &huge, CHECKPOINT_BUDGET_CHARS);
    assert!(carried.chars().count() <= CHECKPOINT_BUDGET_CHARS + 100);
    let full = "y".repeat(CHECKPOINT_BUDGET_CHARS);
    let carried = with_carry_over(&full, &huge, CHECKPOINT_BUDGET_CHARS);
    assert!(carried.chars().count() <= full.len() + MIN_CARRY_OVER_CHARS + 100);
}

#[test]
fn condense_keeps_identifiers_and_decisions_over_chatter() {
    let text = format!(
        "### Decisions\n- always rebase\n### Timeline\n{}\n- edited src/keep.rs",
        "- looked around\n".repeat(50)
    );
    let out = condense(&text, 120);
    assert!(out.contains("src/keep.rs") && out.contains("always rebase"), "{out}");
}

fn compacted_session(checkpoint: &str) -> Session {
    let mut session = Session::new("coder", "proj", None);
    let id = session.id;
    session.messages = vec![
        Message::system(
            id,
            format!("<conversation-checkpoint>\n{checkpoint}\n</conversation-checkpoint>"),
        ),
        Message::user(id, "continue"),
        Message::assistant(id, "working ".repeat(20_000)),
    ];
    session
}

async fn compact(
    session: &mut Session,
    provider: &Arc<Scripted>,
    threshold: usize,
    prompt: Option<&str>,
) -> crate::compactor::CompactionResult {
    let config = CompactorConfig {
        token_threshold: threshold,
        keep_recent_messages: 0,
        custom_prompt: prompt.map(str::to_string),
    };
    ContextCompactor::new()
        .compact(
            session,
            Arc::clone(provider) as Arc<dyn LlmProvider>,
            &config,
            CancellationToken::new(),
        )
        .await
        .expect("compaction")
}

#[tokio::test]
async fn native_compaction_sends_the_rules_with_default_and_custom_prompts() {
    for prompt in [None, Some("Custom: one line.")] {
        let provider = Arc::new(Scripted::default());
        provider.replies.lock().unwrap().push("done".into());
        compact(&mut compacted_session("tiny"), &provider, 100_000, prompt).await;
        let system = provider.requests.lock().unwrap()[0].messages[0].content.clone();
        assert!(system.contains(SHARED_SUMMARY_RULES));
        assert!(system.contains(CHECKPOINT_BUDGET_RULE));
    }
}

#[tokio::test]
async fn native_compaction_retries_then_carries_the_checkpoint_over() {
    let baseline = facts(60);
    let provider = Arc::new(Scripted::default());
    provider.replies.lock().unwrap().extend(["short".into(), "still short".into()]);
    let result = compact(&mut compacted_session(&baseline), &provider, 100_000, None).await;

    let requests = provider.requests.lock().unwrap();
    assert_eq!(requests.len(), 2);
    let feedback = &requests[1].messages.last().unwrap().content;
    assert!(feedback.contains("module_7.rs"), "{feedback}");
    assert!(result.checkpoint.contains("still short"));
    assert!(result.checkpoint.contains("module_59.rs"));
    assert!(result.tokens_after < 100_000);
}

#[tokio::test]
async fn native_compaction_accepts_a_good_retry() {
    let baseline = facts(60);
    let provider = Arc::new(Scripted::default());
    provider
        .replies
        .lock()
        .unwrap()
        .extend(["short".into(), format!("{baseline}\n- new")]);
    let result = compact(&mut compacted_session(&baseline), &provider, 100_000, None).await;
    assert!(!result.checkpoint.contains("Carried over"));
    assert!(result.checkpoint.contains("- new"));
}

#[tokio::test]
async fn native_compaction_stays_below_its_threshold_with_an_oversized_checkpoint() {
    let threshold = 20_000;
    let provider = Arc::new(Scripted::default());
    provider.replies.lock().unwrap().extend(["short".into(), "short".into()]);
    let mut session = compacted_session(&facts(3_000));
    let result = compact(&mut session, &provider, threshold, None).await;
    assert!(result.tokens_before > threshold);
    assert!(result.tokens_after < threshold, "{}", result.tokens_after);
}

#[test]
fn baseline_is_the_latest_checkpoint_or_the_seed_briefing() {
    let id = Session::new("coder", "p", None).id;
    let seeded = vec![
        Message::user(id, format!("{COMBINE_SEED_PREFIX}3 sessions:")),
        Message::assistant(id, "the briefing"),
    ];
    assert_eq!(baseline_from_messages(&seeded).as_deref(), Some("the briefing"));
    let mut compacted = seeded.clone();
    compacted.insert(0, Message::system(id, "<compacted-history>\nnewer\n</compacted-history>"));
    assert_eq!(baseline_from_messages(&compacted).as_deref(), Some("newer"));
    assert_eq!(baseline_from_messages(&[Message::user(id, "hi")]), None);
}
