use super::*;
use mahcode_core::{Message, SessionId};

#[test]
fn lifecycle_streams_and_finishes_with_final_summary() {
    let session_id = SessionId::new();
    start(session_id);
    set_input_meta(
        session_id,
        InputMeta {
            total_messages: 10,
            kept_tail_count: 4,
            kept_turns: 2,
            tokens_before: 12_000,
            context_tokens_before: Some(15_000),
        },
    );
    let older = vec![
        Message::user(session_id, "first question"),
        Message::assistant(session_id, "first answer"),
    ];
    set_input(
        session_id,
        "anthropic/claude".into(),
        Some("old checkpoint"),
        &older,
        420,
    );

    let reading = snapshot(&session_id).expect("snapshot while reading");
    assert!(reading.active);
    assert_eq!(reading.status, CompactionLiveStatus::Running);
    assert_eq!(reading.stage, CompactionLiveStage::Reading);
    assert_eq!(reading.attempt, 1);
    assert_eq!(reading.model.as_deref(), Some("anthropic/claude"));
    let input = reading.input.expect("input populated");
    assert_eq!(input.total_messages, 10);
    assert_eq!(input.older_message_count, 2);
    assert_eq!(input.kept_tail_count, 4);
    assert_eq!(input.kept_turns, 2);
    assert_eq!(input.tokens_before, 12_000);
    assert_eq!(input.context_tokens_before, Some(15_000));
    assert!(input.has_previous_checkpoint);
    assert_eq!(input.previous_checkpoint_preview.as_deref(), Some("old checkpoint"));
    assert_eq!(input.input_chars, 420);
    assert_eq!(input.older_messages.len(), 2);
    assert_eq!(input.omitted_messages, 0);

    set_queued(session_id, true);
    assert_eq!(snapshot(&session_id).unwrap().stage, CompactionLiveStage::Waiting);
    set_queued(session_id, false);
    assert_eq!(snapshot(&session_id).unwrap().stage, CompactionLiveStage::Reading);

    push_thinking(session_id, "weighing facts");
    let thinking = snapshot(&session_id).unwrap();
    assert_eq!(thinking.stage, CompactionLiveStage::Thinking);
    assert_eq!(thinking.thinking_text, "weighing facts");
    assert_eq!(thinking.thinking_chars, "weighing facts".chars().count());

    push_output(session_id, "Hello ");
    push_output(session_id, "world");
    let writing = snapshot(&session_id).unwrap();
    assert_eq!(writing.stage, CompactionLiveStage::Writing);
    assert_eq!(writing.output_text, "Hello world");
    assert_eq!(writing.words, 2);

    finish(session_id, 3_400, 5, "Final checkpoint summary.");
    let done = snapshot(&session_id).unwrap();
    assert!(!done.active);
    assert_eq!(done.status, CompactionLiveStatus::Completed);
    assert_eq!(done.tokens_after, Some(3_400));
    assert_eq!(done.compacted_message_count, Some(5));
    assert_eq!(done.output_text, "Final checkpoint summary.");
    assert_eq!(done.words, 3);
}

#[test]
fn retry_discard_and_quality_retry_clear_buffers() {
    let session_id = SessionId::new();
    start(session_id);
    push_thinking(session_id, "draft thought");
    push_output(session_id, "draft output");

    set_retry(
        session_id,
        &RetryNotice {
            attempt: 1,
            max_retries: 3,
            retry_in_seconds: 2,
            error: "rate limited".into(),
            discard: true,
        },
    );
    let retried = snapshot(&session_id).unwrap();
    assert_eq!(retried.stage, CompactionLiveStage::Reading);
    assert!(retried.thinking_text.is_empty());
    assert!(retried.output_text.is_empty());
    assert_eq!(retried.words, 0);
    assert_eq!(retried.retry.as_ref().unwrap().attempt, 1);

    push_thinking(session_id, "pass 1 thought");
    push_output(session_id, "too short");
    start_quality_retry(session_id, "Missing prior checkpoint facts.");
    let q = snapshot(&session_id).unwrap();
    assert_eq!(q.attempt, 2);
    assert_eq!(q.stage, CompactionLiveStage::Reading);
    assert!(q.retry.is_none());
    assert!(q.thinking_text.is_empty());
    assert!(q.output_text.is_empty());
    assert_eq!(q.words, 0);
    assert_eq!(
        q.quality_retry_reason.as_deref(),
        Some("Missing prior checkpoint facts.")
    );
}

#[test]
fn failed_and_stopped_statuses_record_cleanly() {
    let s1 = SessionId::new();
    start(s1);
    fail(s1, "boom".into());
    let f = snapshot(&s1).unwrap();
    assert!(!f.active);
    assert_eq!(f.status, CompactionLiveStatus::Failed);
    assert_eq!(f.error.as_deref(), Some("boom"));

    let s2 = SessionId::new();
    start(s2);
    stopped(s2);
    let st = snapshot(&s2).unwrap();
    assert!(!st.active);
    assert_eq!(st.status, CompactionLiveStatus::Stopped);
    assert!(st.error.is_none());
}

#[test]
fn truncates_utf8_safely_and_caps_older_messages() {
    let multibyte = "é".repeat(50);
    let truncated = truncate_chars(&multibyte, 10);
    assert_eq!(truncated.chars().count(), 11);
    assert!(truncated.ends_with('…'));

    let mut buf = String::new();
    let mut chars = 0;
    let mut was_truncated = false;
    append_capped(&mut buf, &mut chars, &mut was_truncated, "😀😀😀", 7);
    assert!(was_truncated);
    assert_eq!(buf, "😀");
    assert_eq!(chars, 3);

    let session_id = SessionId::new();
    start(session_id);
    let older: Vec<Message> = (0..(MAX_OLDER_MESSAGES + 15))
        .map(|i| Message::user(session_id, format!("msg {i}")))
        .collect();
    set_input(session_id, "mock/model".into(), None, &older, 1_000);
    let input = snapshot(&session_id).unwrap().input.unwrap();
    assert_eq!(input.older_message_count, MAX_OLDER_MESSAGES + 15);
    assert_eq!(input.older_messages.len(), MAX_OLDER_MESSAGES);
    assert_eq!(input.omitted_messages, 15);
}

#[test]
fn prune_drops_expired_and_caps_entries() {
    let now_ms = 1_000_000;
    let mut map = HashMap::new();
    let expired = SessionId::new();
    let mut e = LiveEntry::new(now_ms - RETENTION_MS - 10);
    e.finished_at_ms = Some(now_ms - RETENTION_MS - 1);
    map.insert(expired, e);

    for i in 0..(MAX_ENTRIES + 4) {
        let id = SessionId::new();
        let mut entry = LiveEntry::new(now_ms - 1000 + i as i64);
        entry.finished_at_ms = Some(now_ms - 500 + i as i64);
        map.insert(id, entry);
    }

    prune(&mut map, now_ms);
    assert!(!map.contains_key(&expired));
    assert_eq!(map.len(), MAX_ENTRIES);
}

#[test]
fn mutators_ignore_writes_after_finalization() {
    for finalizer in [
        |id| finish(id, 100, 2, "Final"),
        |id| stopped(id),
        |id| fail(id, "err".into()),
    ] {
        let session_id = SessionId::new();
        start(session_id);
        push_output(session_id, "initial");
        let before = snapshot(&session_id).unwrap();
        finalizer(session_id);
        let done = snapshot(&session_id).unwrap();
        assert!(!done.active);
        assert!(done.seq > before.seq);

        push_thinking(session_id, "late thought");
        push_output(session_id, "late output");
        set_queued(session_id, true);
        set_retry(
            session_id,
            &RetryNotice {
                attempt: 2,
                max_retries: 3,
                retry_in_seconds: 1,
                error: "late retry".into(),
                discard: true,
            },
        );
        start_quality_retry(session_id, "late quality retry");

        let after = snapshot(&session_id).unwrap();
        assert_eq!(after.seq, done.seq);
        assert_eq!(after.status, done.status);
        assert_eq!(after.attempt, 1);
        assert!(after.thinking_text.is_empty());
        assert_eq!(after.output_text, done.output_text);
        assert!(after.retry.is_none());
        assert!(!after.queued);
        assert!(after.quality_retry_reason.is_none());
    }
}
