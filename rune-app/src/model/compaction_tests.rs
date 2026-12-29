use super::compaction::{
    CompactionLiveSnapshot, CompactionLiveStage, CompactionLiveStatus, MAX_OUTPUT_BYTES,
    MAX_THINKING_BYTES, SummaryProgress, SummaryProgressStage, append_capped_utf8,
    apply_compaction_event, approx_k_chars, merge_live_snapshot,
};
use super::wire::Event;

fn base_live() -> CompactionLiveSnapshot {
    CompactionLiveSnapshot {
        seq: Some(1),
        active: true,
        status: CompactionLiveStatus::Running,
        model: Some("test-model".into()),
        started_at_ms: 1_000,
        elapsed_ms: 2_000,
        stage: CompactionLiveStage::Reading,
        attempt: 1,
        ..CompactionLiveSnapshot::default()
    }
}

#[test]
fn append_capped_utf8_respects_boundaries_and_cap() {
    let (s, trunc) = append_capped_utf8("ab", "éé", false, 5);
    assert_eq!(s, "abé");
    assert!(trunc);

    let (s2, trunc2) = append_capped_utf8(&s, "more", trunc, 5);
    assert_eq!(s2, "abé");
    assert!(trunc2);
}

#[test]
fn summary_progress_tracks_stages_and_joined_words() {
    let mut p = SummaryProgress::default();
    assert_eq!(p.stage(), SummaryProgressStage::Reading);

    p.queued = true;
    assert_eq!(p.stage(), SummaryProgressStage::Waiting);

    p.add_output("let me think", true, None);
    assert_eq!(p.stage(), SummaryProgressStage::Thinking);
    assert_eq!(p.words, 0);
    assert!(!p.queued);

    p.add_output("hel", false, None);
    assert_eq!(p.stage(), SummaryProgressStage::Writing);
    assert_eq!(p.words, 1);

    p.add_output("lo world", false, None);
    assert_eq!(p.words, 2);

    p.add_output("!", false, Some(42));
    assert_eq!(p.words, 42);
}

#[test]
fn summary_progress_matches_web_spec_cases() {
    // Counts words across chunk boundaries: ['one tw', 'o three ', 'four'] => 4
    let mut p = SummaryProgress::default();
    for delta in ["one tw", "o three ", "four"] {
        p.add_output(delta, false, None);
    }
    assert_eq!(p.words, 4);

    // Prefers daemon total and drops retry & queued notices
    let mut p2 = SummaryProgress {
        retry: Some(super::compaction::ModelRetry {
            attempt: 1,
            max_retries: 3,
            retry_in_seconds: 2,
            error: "x".into(),
        }),
        queued: true,
        ..SummaryProgress::default()
    };
    p2.add_output("a", false, Some(12));
    assert_eq!(p2.words, 12);
    assert!(p2.writing);
    assert!(!p2.thinking);
    assert!(p2.retry.is_none());
    assert!(!p2.queued);

    // from_snapshot keeps stage and count
    let snap = super::compaction::SummaryProgressSnapshot {
        words: 40,
        writing: true,
        thinking: false,
        queued: false,
        ..super::compaction::SummaryProgressSnapshot::default()
    };
    let p3 = SummaryProgress::from_snapshot(&snap);
    assert_eq!(p3.stage(), SummaryProgressStage::Writing);
    assert_eq!(p3.words, 40);
}

#[test]
fn merge_never_regresses_terminal_state_or_newer_deltas() {
    let mut done = base_live();
    done.active = false;
    done.status = CompactionLiveStatus::Completed;
    done.output_text = "done".into();
    done.output_chars = 4;

    let stale_running = base_live();
    let merged = merge_live_snapshot(Some(done.clone()), Some(stale_running)).unwrap();
    assert!(!merged.active);
    assert_eq!(merged.status, CompactionLiveStatus::Completed);

    let mut local = base_live();
    local.thinking_text = "abcdef".into();
    local.thinking_chars = 6;
    local.output_text = "hello world".into();
    local.output_chars = 11;
    local.words = 2;

    let mut older_snap = base_live();
    older_snap.thinking_text = "ab".into();
    older_snap.thinking_chars = 2;
    older_snap.output_text = "hel".into();
    older_snap.output_chars = 3;
    older_snap.words = 1;

    let merged = merge_live_snapshot(Some(local), Some(older_snap)).unwrap();
    assert_eq!(merged.thinking_text, "abcdef");
    assert_eq!(merged.output_text, "hello world");
    assert_eq!(merged.stage, CompactionLiveStage::Writing);

    // Newer attempt replaces previous attempt completely.
    let mut attempt2 = base_live();
    attempt2.attempt = 2;
    let merged2 = merge_live_snapshot(Some(merged), Some(attempt2)).unwrap();
    assert_eq!(merged2.attempt, 2);
    assert_eq!(merged2.output_chars, 0);
}

#[test]
fn apply_events_handle_retry_discard_queue_and_completion() {
    let snap = base_live();
    let snap = apply_compaction_event(
        Some(snap),
        &Event::UtilityQueued {
            session_id: "s1".into(),
            waiting: true,
        },
        "s1",
    )
    .unwrap();
    assert!(snap.queued);
    assert_eq!(snap.stage, CompactionLiveStage::Waiting);

    let snap = apply_compaction_event(
        Some(snap),
        &Event::SessionSummaryProgress {
            session_id: "s1".into(),
            delta: "plan".into(),
            thinking: true,
            words: None,
        },
        "s1",
    )
    .unwrap();
    assert_eq!(snap.stage, CompactionLiveStage::Thinking);
    assert_eq!(snap.thinking_text, "plan");

    let snap = apply_compaction_event(
        Some(snap),
        &Event::SessionSummaryProgress {
            session_id: "s1".into(),
            delta: "Summary text".into(),
            thinking: false,
            words: Some(2),
        },
        "s1",
    )
    .unwrap();
    assert_eq!(snap.stage, CompactionLiveStage::Writing);
    assert_eq!(snap.output_text, "Summary text");

    // Wrong session ignored.
    let snap = apply_compaction_event(
        Some(snap),
        &Event::ErrorOccurred {
            session_id: Some("other".into()),
            message: "boom".into(),
        },
        "s1",
    )
    .unwrap();
    assert!(snap.active);

    // Discard preview clears thinking and output.
    let snap = apply_compaction_event(
        Some(snap),
        &Event::UtilityRetry {
            session_id: "s1".into(),
            discard_preview: true,
            attempt: 2,
            max_retries: 4,
            retry_in_seconds: 5,
            error: "rate limit".into(),
        },
        "s1",
    )
    .unwrap();
    assert_eq!(snap.output_chars, 0);
    assert_eq!(snap.thinking_chars, 0);
    assert_eq!(snap.stage, CompactionLiveStage::Reading);
    assert_eq!(snap.retry.as_ref().unwrap().attempt, 2);

    let snap = apply_compaction_event(
        Some(snap),
        &Event::CompactionCompleted {
            session_id: "s1".into(),
            summary: Some("Final summary.".into()),
            tokens_after: Some(1200),
            compacted_message_count: Some(24),
        },
        "s1",
    )
    .unwrap();
    assert!(!snap.active);
    assert_eq!(snap.status, CompactionLiveStatus::Completed);
    assert_eq!(snap.tokens_after, Some(1200));
    assert_eq!(snap.compacted_message_count, Some(24));
}

#[test]
fn caps_match_web_constants() {
    assert_eq!(MAX_THINKING_BYTES, 64 * 1024);
    assert_eq!(MAX_OUTPUT_BYTES, 128 * 1024);
    assert_eq!(approx_k_chars(450), "450 chars");
    assert_eq!(approx_k_chars(12_400), "~12k chars");
}
