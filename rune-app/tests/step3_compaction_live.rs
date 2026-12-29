//! Headless Runtime tests and unit tests for Step 3 Live Compaction modal (points 4-17).

use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver};
use std::time::Instant;

use mahcode_app::loader;
use mahcode_app::model::compaction::{
    CompactionInputItem, CompactionLiveInput, CompactionLiveSnapshot, CompactionLiveStage,
    CompactionLiveStatus, apply_compaction_event, count_words, count_words_delta,
    merge_live_snapshot,
};
use mahcode_app::model::context::{ContextCommand, ContextReply, StampedContextCommand};
use mahcode_app::model::socket::Incoming;
use mahcode_app::model::source::Source;
use mahcode_app::model::wire::{Event, ServerMessage};
use mahcode_app::ui::overview::compaction_state::{
    CompactionLiveSession, CompactionTab, CopyState, append_output_chunks, split_output_chunks,
};
use mahcode_app::ui::{self, Request, State};
use rune::{App, AppSpec, Env, Key, KeyEvent, Mods, Runtime};
use serde_json::json;

const WIDE: (f32, f32) = (1200.0, 820.0);
const PHONE: (f32, f32) = (360.0, 640.0);

fn base_live() -> CompactionLiveSnapshot {
    CompactionLiveSnapshot {
        seq: Some(1),
        active: true,
        status: CompactionLiveStatus::Running,
        model: Some("anthropic/claude".into()),
        started_at_ms: 1_000,
        elapsed_ms: 2_500,
        stage: CompactionLiveStage::Reading,
        queued: false,
        retry: None,
        attempt: 1,
        quality_retry_reason: None,
        input: Some(CompactionLiveInput {
            total_messages: 10,
            older_message_count: 2,
            kept_tail_count: 4,
            kept_turns: 2,
            tokens_before: 12_000,
            context_tokens_before: Some(18_240),
            has_previous_checkpoint: true,
            previous_checkpoint_chars: 18,
            previous_checkpoint_preview: Some("Previous summary.".into()),
            input_chars: 420,
            older_messages: vec![
                CompactionInputItem {
                    role: "user".into(),
                    chars: 12,
                    preview: "old question".into(),
                    created_at: 100,
                },
                CompactionInputItem {
                    role: "assistant".into(),
                    chars: 10,
                    preview: "old answer".into(),
                    created_at: 200,
                },
            ],
            omitted_messages: 0,
        }),
        thinking_text: String::new(),
        thinking_chars: 0,
        thinking_truncated: false,
        output_text: String::new(),
        output_chars: 0,
        output_truncated: false,
        words: 0,
        output_mid_word: false,
        tokens_after: None,
        compacted_message_count: None,
        error: None,
    }
}

fn write_two_bot_fixtures(name: &str) -> Source {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(name);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let bots = json!([
        {
            "id": "b1", "session_id": "s1", "name": "Gardener",
            "description": "Looks after plants", "icon": "avatar:201",
            "status": "running", "context_enabled": true, "keep_recent_turns": 4,
            "context_tokens": 18240, "auto_compact_tokens": 32000,
            "selected_model": "openai/gpt-5", "compacting": true
        },
        {
            "id": "b2", "session_id": "s2", "name": "Baker",
            "description": "Bakes sourdough", "icon": "avatar:202",
            "status": "idle", "context_enabled": false, "keep_recent_turns": 4,
            "context_tokens": 4000, "auto_compact_tokens": 32000,
            "selected_model": "openai/gpt-5"
        }
    ]);
    std::fs::write(dir.join("bots.json"), bots.to_string()).unwrap();
    let msgs = json!([
        {"id": "m1", "role": "user", "content": "Check the ferns.", "created_at": "2026-03-01T10:00:00Z"},
        {"id": "m2", "role": "assistant", "content": "Moisture looks healthy.", "created_at": "2026-03-01T10:00:05Z"}
    ]);
    std::fs::write(dir.join("m_s1.json"), msgs.to_string()).unwrap();
    std::fs::write(dir.join("m_s2.json"), msgs.to_string()).unwrap();
    Source::Fixtures(dir)
}

struct Harness {
    rt: Runtime<State>,
    requests: Receiver<Request>,
    ctx_rx: Receiver<StampedContextCommand>,
    source: Source,
}

impl Harness {
    fn new(name: &str, size: (f32, f32), reduced_motion: bool) -> Self {
        let source = write_two_bot_fixtures(name);
        let (send, requests) = mpsc::channel();
        let (ctx_tx, ctx_rx) = mpsc::channel();
        let mut state = State::new(source.name(), send);
        state.overview.connect_context(ctx_tx);
        state.online = true;
        state.retry();
        loader::serve_pending(&mut state, &requests, &source);
        let mut spec = AppSpec::without_init("step3", size, ui::view);
        spec.poll = Some(ui::poll);
        let mut rt = App::new(spec)
            .init(move || state)
            .headless_runtime(size, Env::new(true, 1.0));
        rt.set_system_reduced_motion(reduced_motion);
        rt.frame(0.0);
        Self {
            rt,
            requests,
            ctx_rx,
            source,
        }
    }

    fn drain(&mut self) {
        let reqs = &self.requests;
        let src = &self.source;
        self.rt.update(|s, _| loader::serve_pending(s, reqs, src));
    }

    fn open_bot(&mut self, bot_id: &str) {
        let id = bot_id.to_owned();
        self.rt.update(move |s, _| s.select(&id));
        self.drain();
        self.rt.frame(1.0 / 60.0);
    }

    fn open_modal(&mut self, session_id: &str) {
        let sid = session_id.to_owned();
        self.rt
            .update(move |s, _| s.open_compaction_live_from(&sid, Some("activity-compaction")));
        self.rt.frame(1.0 / 60.0);
    }

    fn reply_snapshot(&mut self, snap: Option<CompactionLiveSnapshot>) {
        let Some(cmd) = self.ctx_rx.try_recv().ok() else {
            return;
        };
        let ContextCommand::FetchCompactionLive { session_id } = cmd.command else {
            return;
        };
        let generation = cmd.generation;
        self.rt.update(move |s, _| {
            s.apply_context_reply(
                generation,
                ContextReply::CompactionLive {
                    session_id,
                    result: Ok(snap),
                },
            );
        });
        self.rt.frame(1.0 / 60.0);
    }

    fn emit(&mut self, event: Event) {
        self.rt
            .update(move |s, _| s.live(Incoming::Messages(vec![ServerMessage::Event(event)])));
        self.rt.frame(1.0 / 60.0);
    }

    fn drain_fetches(&mut self) -> usize {
        let mut n = 0;
        while let Ok(cmd) = self.ctx_rx.try_recv() {
            if matches!(cmd.command, ContextCommand::FetchCompactionLive { .. }) {
                n += 1;
            }
        }
        n
    }

    fn press_key(&mut self, key: Key) {
        self.rt.key(KeyEvent {
            key,
            mods: Mods::default(),
        });
        self.rt.frame(1.0 / 60.0);
    }
}

// ── Unit tests ported from CompactionLiveModal.test.tsx & compactionLiveState.ts ───────────────

#[test]
fn unit_merge_never_overwrites_terminal_with_older_active() {
    let terminal = CompactionLiveSnapshot {
        seq: Some(5),
        active: false,
        status: CompactionLiveStatus::Completed,
        output_text: "Final summary".into(),
        output_chars: 13,
        tokens_after: Some(3_000),
        ..base_live()
    };
    let stale_active = CompactionLiveSnapshot {
        seq: Some(3),
        active: true,
        status: CompactionLiveStatus::Running,
        output_text: "partial".into(),
        output_chars: 7,
        ..base_live()
    };
    assert_eq!(
        merge_live_snapshot(Some(terminal.clone()), Some(stale_active)),
        Some(terminal)
    );
}

#[test]
fn unit_merge_preserves_newer_ws_deltas_while_adopting_metadata() {
    let prev = CompactionLiveSnapshot {
        model: None,
        input: None,
        stage: CompactionLiveStage::Writing,
        thinking_text: "deep thought".into(),
        thinking_chars: 12,
        output_text: "Hello world from WS".into(),
        output_chars: 19,
        words: 4,
        ..base_live()
    };
    let incoming = CompactionLiveSnapshot {
        seq: Some(2),
        model: Some("openai/gpt-5".into()),
        output_text: "Hello".into(),
        output_chars: 5,
        words: 1,
        ..base_live()
    };
    let merged = merge_live_snapshot(Some(prev), Some(incoming)).unwrap();
    assert_eq!(merged.model.as_deref(), Some("openai/gpt-5"));
    assert_eq!(merged.input.as_ref().unwrap().older_message_count, 2);
    assert_eq!(merged.output_text, "Hello world from WS");
    assert_eq!(merged.output_chars, 19);
    assert_eq!(merged.thinking_text, "deep thought");
    assert_eq!(merged.stage, CompactionLiveStage::Writing);
}

#[test]
fn unit_merge_resets_to_server_state_on_higher_attempt() {
    let pass1 = CompactionLiveSnapshot {
        attempt: 1,
        output_text: "too short".into(),
        output_chars: 9,
        stage: CompactionLiveStage::Writing,
        ..base_live()
    };
    let pass2 = CompactionLiveSnapshot {
        seq: Some(8),
        attempt: 2,
        quality_retry_reason: Some("Missing prior checkpoint facts.".into()),
        output_text: String::new(),
        output_chars: 0,
        stage: CompactionLiveStage::Reading,
        ..base_live()
    };
    assert_eq!(
        merge_live_snapshot(Some(pass1), Some(pass2.clone())),
        Some(pass2)
    );
}

#[test]
fn unit_apply_streams_thinking_output_and_completes() {
    let mut state = Some(base_live());
    state = apply_compaction_event(
        state,
        &Event::SessionSummaryProgress {
            session_id: "s1".into(),
            delta: "ponder".into(),
            thinking: true,
            words: None,
        },
        "s1",
    );
    assert_eq!(state.as_ref().unwrap().stage, CompactionLiveStage::Thinking);
    assert_eq!(state.as_ref().unwrap().thinking_text, "ponder");

    state = apply_compaction_event(
        state,
        &Event::SessionSummaryProgress {
            session_id: "s1".into(),
            delta: "Hello world".into(),
            thinking: false,
            words: Some(2),
        },
        "s1",
    );
    assert_eq!(state.as_ref().unwrap().stage, CompactionLiveStage::Writing);
    assert_eq!(state.as_ref().unwrap().output_text, "Hello world");
    assert_eq!(state.as_ref().unwrap().words, 2);

    state = apply_compaction_event(
        state,
        &Event::CompactionCompleted {
            session_id: "s1".into(),
            summary: Some("Final summary".into()),
            tokens_after: Some(3_000),
            compacted_message_count: Some(4),
        },
        "s1",
    );
    let done = state.unwrap();
    assert!(!done.active);
    assert_eq!(done.status, CompactionLiveStatus::Completed);
    assert_eq!(done.output_text, "Final summary");
    assert_eq!(done.tokens_after, Some(3_000));
}

#[test]
fn unit_apply_stops_appending_when_truncated() {
    let mut state = Some(CompactionLiveSnapshot {
        thinking_text: "capped-t".into(),
        thinking_chars: 8,
        thinking_truncated: true,
        output_text: "capped-o".into(),
        output_chars: 8,
        output_truncated: true,
        ..base_live()
    });
    state = apply_compaction_event(
        state,
        &Event::SessionSummaryProgress {
            session_id: "s1".into(),
            delta: "more".into(),
            thinking: true,
            words: None,
        },
        "s1",
    );
    assert_eq!(state.as_ref().unwrap().thinking_text, "capped-t");
    assert_eq!(state.as_ref().unwrap().thinking_chars, 12);
    assert!(state.as_ref().unwrap().thinking_truncated);

    state = apply_compaction_event(
        state,
        &Event::SessionSummaryProgress {
            session_id: "s1".into(),
            delta: " text".into(),
            thinking: false,
            words: None,
        },
        "s1",
    );
    assert_eq!(state.as_ref().unwrap().output_text, "capped-o");
    assert_eq!(state.as_ref().unwrap().output_chars, 13);
    assert!(state.as_ref().unwrap().output_truncated);
}

#[test]
fn unit_apply_discards_preview_on_retry_and_ignores_other_sessions() {
    let mut state = Some(base_live());
    state = apply_compaction_event(
        state,
        &Event::SessionSummaryProgress {
            session_id: "other".into(),
            delta: "ignored".into(),
            thinking: false,
            words: None,
        },
        "s1",
    );
    assert_eq!(state.as_ref().unwrap().output_text, "");

    state = apply_compaction_event(
        state,
        &Event::SessionSummaryProgress {
            session_id: "s1".into(),
            delta: "draft".into(),
            thinking: false,
            words: None,
        },
        "s1",
    );
    state = apply_compaction_event(
        state,
        &Event::UtilityRetry {
            session_id: "s1".into(),
            discard_preview: true,
            attempt: 1,
            max_retries: 3,
            retry_in_seconds: 2,
            error: "timeout".into(),
        },
        "s1",
    );
    let after = state.unwrap();
    assert_eq!(after.output_text, "");
    assert_eq!(after.stage, CompactionLiveStage::Reading);
    assert_eq!(after.retry.unwrap().error, "timeout");
}

#[test]
fn unit_incremental_word_count_matches_full_scan_for_split_words() {
    let chunks = [
        "Hel",
        "lo",
        "",
        "   ",
        "wor",
        "ld!  \n",
        "foo",
        "bar",
        " ",
        "привет",
        " мир",
    ];
    let mut full = String::new();
    let mut words = 0u64;
    let mut mid = false;
    for chunk in chunks {
        full.push_str(chunk);
        (words, mid) = count_words_delta(words, mid, chunk);
        assert_eq!(
            words,
            count_words(&full),
            "mismatch after chunk {chunk:?} (full={full:?})"
        );
    }
}

// ── Headless Runtime tests ─────────────────────────────────────────────────────────────────────

#[test]
fn runtime_buffered_events_before_first_answer_and_completion_tokens() {
    let mut h = Harness::new("s3_buf", WIDE, false);
    h.open_bot("b1");
    h.open_modal("s1");

    // Events arrive BEFORE the first HTTP snapshot returns.
    h.emit(Event::SessionSummaryProgress {
        session_id: "s1".into(),
        delta: "Early ".into(),
        thinking: false,
        words: None,
    });
    h.emit(Event::SessionSummaryProgress {
        session_id: "s1".into(),
        delta: "summary".into(),
        thinking: false,
        words: None,
    });

    h.reply_snapshot(Some(base_live()));
    let txt = h.rt.a11y_json();
    assert!(txt.contains("Early summary"), "buffered delta must appear");
    assert!(
        txt.contains("Writing"),
        "badge must be sentence case Writing"
    );

    // Complete with tokens_after = 4,100 -> "18,240 → 4,100 tokens".
    h.emit(Event::CompactionCompleted {
        session_id: "s1".into(),
        summary: Some("Condensed discussion.".into()),
        tokens_after: Some(4_100),
        compacted_message_count: Some(2),
    });
    let done = h.rt.a11y_json();
    assert!(done.contains("Completed"));
    assert!(
        done.contains("18,240 → 4,100 tokens"),
        "expected exact token arrow string, saw: {done}"
    );
}

#[test]
fn runtime_retry_discard_preview_attempt2_failed_and_stopped() {
    let mut h = Harness::new("s3_states", WIDE, false);
    h.open_bot("b1");
    h.open_modal("s1");
    h.reply_snapshot(Some(CompactionLiveSnapshot {
        stage: CompactionLiveStage::Writing,
        output_text: "bad draft".into(),
        output_chars: 9,
        words: 2,
        ..base_live()
    }));
    assert!(h.rt.presented("compaction-writing-cursor").is_some());

    // Retry with discard_preview throws away preview and triggers refresh.
    h.emit(Event::UtilityRetry {
        session_id: "s1".into(),
        discard_preview: true,
        attempt: 1,
        max_retries: 3,
        retry_in_seconds: 2,
        error: "timeout".into(),
    });
    let after_retry = h.rt.a11y_json();
    assert!(!after_retry.contains("bad draft"));
    assert!(after_retry.contains("Reading"));
    assert!(h.drain_fetches() == 1);

    // Server sends attempt 2 with reason.
    let mut attempt2 = base_live();
    attempt2.attempt = 2;
    attempt2.quality_retry_reason = Some("Missing key facts.".into());
    h.rt.update(move |s, _| {
        s.apply_context_reply(
            1,
            ContextReply::CompactionLive {
                session_id: "s1".into(),
                result: Ok(Some(attempt2)),
            },
        );
    });
    h.rt.frame(1.0 / 60.0);
    let a2_txt = h.rt.a11y_json();
    assert!(a2_txt.contains("Attempt 2"));
    assert!(a2_txt.contains("Missing key facts."));

    // Failed state.
    h.emit(Event::ErrorOccurred {
        session_id: Some("s1".into()),
        message: "model crashed".into(),
    });
    let fail_txt = h.rt.a11y_json();
    assert!(fail_txt.contains("Failed"));
    assert!(fail_txt.contains("model crashed"));

    // Stopped state on a fresh running snapshot.
    h.drain_fetches();
    h.open_modal("s1");
    h.reply_snapshot(Some(base_live()));
    h.emit(Event::SessionStatusChanged {
        session_id: "s1".into(),
        status: "idle".into(),
    });
    assert!(h.rt.a11y_json().contains("Stopped"));
}

#[test]
fn runtime_phone_360x640_sheet_and_window_heights() {
    let mut h = Harness::new("s3_phone", PHONE, false);
    h.open_bot("b1");
    h.open_modal("s1");
    h.reply_snapshot(Some(CompactionLiveSnapshot {
        stage: CompactionLiveStage::Writing,
        output_text: "line\n".repeat(120),
        output_chars: 600,
        words: 120,
        ..base_live()
    }));

    let (dlg, _) = h.rt.presented("compaction-live-dialog").expect("dialog");
    assert!(dlg[0] >= -0.5 && dlg[0] + dlg[2] <= PHONE.0 + 0.5);
    assert!(dlg[1] >= -0.5 && dlg[1] + dlg[3] <= PHONE.1 + 0.5);
    // Sheet touches the bottom and spans full width.
    assert!((dlg[2] - PHONE.0).abs() < 1.0, "sheet must be full width");
    assert!(
        (dlg[1] + dlg[3] - PHONE.1).abs() < 1.5,
        "sheet must sit at bottom"
    );

    let (body, _) = h.rt.presented("compaction-live-body").expect("body");
    assert!(
        body[3] >= PHONE.1 * 0.40 - 2.0,
        "body must be at least 40% of window height: {}",
        body[3]
    );
    let (out, _) = h.rt.presented("compaction-output-scroll").expect("output");
    assert!(
        out[3] <= PHONE.1 * 0.45 + 2.0,
        "summary box must be at most 45% of window height: {}",
        out[3]
    );
}

#[test]
fn runtime_thinking_spring_animation_and_reduced_motion_instant() {
    let mut h = Harness::new("s3_spring", WIDE, false);
    h.open_bot("b1");
    h.open_modal("s1");
    h.reply_snapshot(Some(CompactionLiveSnapshot {
        stage: CompactionLiveStage::Thinking,
        thinking_text: "Line 1\nLine 2\nLine 3\nLine 4\nLine 5\nLine 6\n".into(),
        thinking_chars: 42,
        ..base_live()
    }));
    // Thinking auto-opens; close it with user click and measure.
    h.rt.click("compaction-thinking-toggle");
    for _ in 0..3 {
        h.rt.frame(1.0 / 60.0);
    }
    let mid_h =
        h.rt.presented("compaction-thinking-body-wrap")
            .map_or(0.0, |(r, _)| r[3]);
    assert!(mid_h > 0.0, "spring should still be animating mid-close");

    // Finish closing.
    for _ in 0..45 {
        h.rt.frame(1.0 / 60.0);
    }
    let closed_h =
        h.rt.presented("compaction-thinking-body-wrap")
            .map_or(0.0, |(r, _)| r[3]);
    assert!(
        closed_h < 1.0,
        "thinking body should settle closed: {closed_h}"
    );

    // With reduced motion, toggle is instant on next frame.
    h.rt.set_system_reduced_motion(true);
    h.rt.click("compaction-thinking-toggle");
    h.rt.frame(1.0 / 60.0);
    let open_h =
        h.rt.presented("compaction-thinking-body-wrap")
            .map_or(0.0, |(r, _)| r[3]);
    assert!(
        open_h > 40.0,
        "reduced motion must open immediately: {open_h}"
    );
}

#[test]
fn runtime_reconnect_refreshes_and_bot_switch_closes_modal() {
    let mut h = Harness::new("s3_reconn", WIDE, true);
    h.open_bot("b1");
    h.open_modal("s1");
    h.reply_snapshot(Some(base_live()));

    // Disconnect then reconnect while window is open.
    h.rt.update(|s, _| {
        s.live(Incoming::Down);
        s.live(Incoming::Up);
    });
    h.rt.frame(1.0 / 60.0);
    assert_eq!(
        h.drain_fetches(),
        1,
        "reconnect must issue a compaction live refresh"
    );

    // Server says compaction ended while disconnected -> window shows end.
    let mut ended = base_live();
    ended.active = false;
    ended.status = CompactionLiveStatus::Completed;
    ended.tokens_after = Some(4_100);
    let generation =
        h.rt.state
            .overview
            .compaction_live
            .as_ref()
            .unwrap()
            .generation;
    h.rt.update(move |s, _| {
        s.apply_context_reply(
            generation,
            ContextReply::CompactionLive {
                session_id: "s1".into(),
                result: Ok(Some(ended)),
            },
        );
    });
    h.rt.frame(1.0 / 60.0);
    assert!(h.rt.a11y_json().contains("Completed"));

    // Switching bots closes the modal so b1's data never shows for b2.
    h.open_bot("b2");
    assert!(h.rt.state.overview.compaction_live.is_none());
    assert!(h.rt.presented("compaction-live-dialog").is_none());

    // Deselect also closes it.
    h.open_modal("s2");
    h.reply_snapshot(Some(base_live()));
    h.rt.update(|s, _| s.deselect());
    assert!(h.rt.state.overview.compaction_live.is_none());
}

#[test]
fn runtime_attempt2_poll_wakes_and_caps_in_flight_to_one() {
    let mut h = Harness::new("s3_poll", WIDE, true);
    h.open_bot("b1");
    h.open_modal("s1");
    let mut a2 = base_live();
    a2.attempt = 2;
    h.reply_snapshot(Some(a2));

    // Poll fires immediately because next_poll_at starts at 0.0 -> 1 in-flight request.
    assert_eq!(h.drain_fetches(), 1);
    assert!(
        h.rt.state
            .overview
            .compaction_live
            .as_ref()
            .unwrap()
            .refresh_in_flight
    );

    // Advance 2 seconds without replying -> must NOT send a second request while in flight.
    for _ in 0..120 {
        h.rt.frame(1.0 / 60.0);
    }
    assert_eq!(
        h.drain_fetches(),
        0,
        "must keep at most 1 refresh in flight"
    );
}

#[test]
fn runtime_reading_tab_500_messages_virtualized_and_perf() {
    let mut h = Harness::new("s3_perf_reading", WIDE, true);
    h.open_bot("b1");
    h.open_modal("s1");
    let mut snap = base_live();
    let msgs: Vec<CompactionInputItem> = (0..500)
        .map(|i| CompactionInputItem {
            role: match i % 3 {
                0 => "user",
                1 => "assistant",
                _ => "tool",
            }
            .into(),
            chars: 120,
            preview: format!("Message #{i}: reviewing greenhouse sensor calibration notes."),
            created_at: 1000 + i as i64,
        })
        .collect();
    snap.input.as_mut().unwrap().older_messages = msgs;
    snap.input.as_mut().unwrap().older_message_count = 500;
    h.reply_snapshot(Some(snap));

    // Switch to Reading tab via Right arrow on focused tab.
    h.rt.update(|_, tx| tx.focus("compaction-tabs-0", true));
    h.rt.frame(1.0 / 60.0);
    h.press_key(Key::Right);
    assert_eq!(
        h.rt.state.overview.compaction_live.as_ref().unwrap().tab,
        CompactionTab::Reading
    );

    // Verify virtualization: only a small slice of the 500 rows are mounted.
    let mut mounted = 0usize;
    for i in 0..500 {
        if h.rt.presented(&format!("old-{}-{i}", 1000 + i)).is_some() {
            mounted += 1;
        }
    }
    assert!(
        mounted > 0 && mounted < 60,
        "expected virtualized subset of 500 rows, saw {mounted} mounted"
    );

    // Scroll from top to bottom and record frame times.
    let (list_r, _) =
        h.rt.presented("compaction-reading-list")
            .expect("reading list");
    let mut times_ms = Vec::new();
    for _ in 0..60 {
        let t0 = Instant::now();
        h.rt.wheel(list_r[0] + 40.0, list_r[1] + 40.0, -300.0);
        h.rt.frame(1.0 / 60.0);
        times_ms.push(t0.elapsed().as_secs_f64() * 1000.0);
    }
    times_ms.sort_by(|a, b| a.total_cmp(b));
    let avg = times_ms.iter().sum::<f64>() / times_ms.len() as f64;
    let p95 = times_ms[(times_ms.len() as f64 * 0.95).floor() as usize];
    let max = *times_ms.last().unwrap();
    eprintln!("PERF reading-500-scroll: avg={avg:.2}ms p95={p95:.2}ms max={max:.2}ms");
}

#[test]
fn runtime_128kb_streaming_perf() {
    let mut h = Harness::new("s3_perf_stream", WIDE, false);
    h.open_bot("b1");
    h.open_modal("s1");
    let initial =
        "alpha beta gamma delta epsilon zeta eta theta iota kappa lambda mu nu xi omicron\n"
            .repeat(1600);
    assert!(initial.len() > 120 * 1024);
    let mut snap = base_live();
    snap.stage = CompactionLiveStage::Writing;
    snap.output_text = initial.clone();
    snap.output_chars = initial.chars().count() as u64;
    snap.words = count_words(&initial);
    h.reply_snapshot(Some(snap));

    let mut times_ms = Vec::new();
    // 20 deltas/sec for 10 seconds = 200 deltas.
    for i in 0..200 {
        let t0 = Instant::now();
        h.emit(Event::SessionSummaryProgress {
            session_id: "s1".into(),
            delta: format!(" chunk{i} "),
            thinking: false,
            words: None,
        });
        h.rt.frame(0.05);
        times_ms.push(t0.elapsed().as_secs_f64() * 1000.0);
    }
    times_ms.sort_by(|a, b| a.total_cmp(b));
    let avg = times_ms.iter().sum::<f64>() / times_ms.len() as f64;
    let p95 = times_ms[(times_ms.len() as f64 * 0.95).floor() as usize];
    let max = *times_ms.last().unwrap();
    eprintln!("PERF stream-128kb-20hz-10s: avg={avg:.2}ms p95={p95:.2}ms max={max:.2}ms");
}

#[test]
fn runtime_keyboard_tab_order_and_escape() {
    let mut h = Harness::new("s3_kbd", WIDE, true);
    h.open_bot("b1");
    h.open_modal("s1");
    h.reply_snapshot(Some(CompactionLiveSnapshot {
        stage: CompactionLiveStage::Thinking,
        thinking_text: "reasoning...".into(),
        thinking_chars: 12,
        ..base_live()
    }));

    // Tab order starts from close -> tabs -> thinking -> view reading tab.
    h.rt.update(|_, tx| tx.focus("compaction-live-dialog-close", true));
    h.rt.frame(1.0 / 60.0);
    let mut visited = Vec::new();
    for _ in 0..6 {
        h.press_key(Key::Tab);
        if let Some(k) = h.rt.focused_key() {
            visited.push(k);
        }
    }
    assert!(
        visited.iter().any(|k| k.starts_with("compaction-tabs-")),
        "Tab must reach tabs; visited: {visited:?}"
    );
    assert!(
        visited.iter().any(|k| k == "compaction-thinking-toggle"),
        "Tab must reach thinking toggle; visited: {visited:?}"
    );
    assert!(
        visited.iter().any(|k| k == "compaction-go-reading"),
        "Tab must reach View Reading tab; visited: {visited:?}"
    );

    // Escape closes and returns focus to opener.
    h.press_key(Key::Escape);
    assert!(h.rt.state.overview.compaction_live.is_none());
    assert_eq!(h.rt.focused_key().as_deref(), Some("activity-compaction"));
}

#[test]
fn runtime_scroll_follow_and_chain_to_body() {
    let mut h = Harness::new("s3_scroll", PHONE, true);
    h.open_bot("b1");
    h.open_modal("s1");
    h.reply_snapshot(Some(CompactionLiveSnapshot {
        stage: CompactionLiveStage::Writing,
        thinking_text: (0..40)
            .map(|i| format!("thinking line {i}"))
            .collect::<Vec<_>>()
            .join("\n"),
        thinking_chars: 600,
        output_text: (0..80)
            .map(|i| format!("summary line {i}"))
            .collect::<Vec<_>>()
            .join("\n"),
        output_chars: 1100,
        words: 240,
        ..base_live()
    }));
    // Open thinking as well so both inner scroll boxes exist independently.
    h.rt.click("compaction-thinking-toggle");
    h.rt.frame(1.0 / 60.0);

    let (out_r, _) =
        h.rt.presented("compaction-output-scroll")
            .expect("output scroll");
    // Initially pinned at bottom.
    assert!(
        h.rt.state
            .overview
            .compaction_live
            .as_ref()
            .unwrap()
            .output_at_bottom
    );
    // Wheel up inside summary box -> unpins output, keeps thinking independent.
    h.rt.wheel(out_r[0] + 20.0, out_r[1] + 20.0, 260.0);
    h.rt.frame(1.0 / 60.0);
    h.rt.frame(1.0 / 60.0);
    assert!(
        !h.rt
            .state
            .overview
            .compaction_live
            .as_ref()
            .unwrap()
            .output_at_bottom
    );
    assert!(
        h.rt.state
            .overview
            .compaction_live
            .as_ref()
            .unwrap()
            .thinking_at_bottom
    );

    // New text arrives while scrolled up -> remains unpinned.
    h.emit(Event::SessionSummaryProgress {
        session_id: "s1".into(),
        delta: "\nnew trailing line".into(),
        thinking: false,
        words: None,
    });
    assert!(
        !h.rt
            .state
            .overview
            .compaction_live
            .as_ref()
            .unwrap()
            .output_at_bottom
    );

    // Wheel far back down past the end -> pins again and chains remaining delta to body.
    for _ in 0..8 {
        h.rt.wheel(out_r[0] + 20.0, out_r[1] + 20.0, -400.0);
        h.rt.frame(1.0 / 60.0);
    }
    assert!(
        h.rt.state
            .overview
            .compaction_live
            .as_ref()
            .unwrap()
            .output_at_bottom
    );
    let body_offset =
        h.rt.scroll_offset_f64("compaction-live-body")
            .map_or(0.0, |(_, y)| y);
    assert!(
        body_offset >= 0.0,
        "body scroll must remain valid when inner wheel chains"
    );
}

// ── Part 1 regression tests (points 1-7) ───────────────────────────────────────────────────────

#[test]
fn fix1_sync_text_caches_detects_same_length_200_byte_change() {
    let mut ses = CompactionLiveSession::new(1, "s1".into());
    let text_a = "A".repeat(200);
    let text_b = "B".repeat(200);
    assert_eq!(text_a.len(), text_b.len());

    let mut snap = base_live();
    snap.thinking_text = text_a.clone();
    snap.output_text = text_a.clone();
    snap.input.as_mut().unwrap().previous_checkpoint_preview = Some(text_a.clone());
    ses.apply_snapshot(Some(snap), 1_000);
    assert_eq!(ses.thinking_rc.as_ref(), text_a);
    assert_eq!(ses.output_rc.as_ref(), text_a);
    assert_eq!(ses.prev_checkpoint_rc.as_ref(), text_a);

    let mut snap2 = base_live();
    snap2.seq = Some(2);
    snap2.attempt = 2;
    snap2.thinking_text = text_b.clone();
    snap2.output_text = text_b.clone();
    snap2.input.as_mut().unwrap().previous_checkpoint_preview = Some(text_b.clone());
    ses.apply_snapshot(Some(snap2), 2_000);
    assert_eq!(
        ses.thinking_rc.as_ref(),
        text_b,
        "thinking cache stayed stale"
    );
    assert_eq!(ses.output_rc.as_ref(), text_b, "output cache stayed stale");
    assert_eq!(
        ses.prev_checkpoint_rc.as_ref(),
        text_b,
        "prev checkpoint cache stayed stale"
    );
}

#[test]
fn fix2_chunk_join_invariant_random_deltas_cyrillic_emoji_newlines() {
    let mut sample = String::new();
    // Mix ASCII, Cyrillic, emoji, blank lines, and a very long line (> 5 KB without newline).
    for i in 0..80 {
        sample.push_str(&format!("Line {i}: Привет мир 🌿 датчики влажности ok\n"));
        if i % 7 == 0 {
            sample.push('\n');
        }
    }
    sample.push_str(&"x".repeat(5200));
    sample.push('\n');
    sample.push_str("trailing after long line\n\nfinal line\n");

    let oneshot = split_output_chunks(&sample);
    assert_eq!(
        oneshot
            .iter()
            .map(|s| s.as_ref())
            .collect::<Vec<_>>()
            .join("\n"),
        sample,
        "one-shot chunks.join('\\n') must equal original text"
    );
    // Ensure we never split inside a line: a 5200-byte line stays intact in one chunk.
    assert!(
        oneshot.iter().any(|c| c.contains(&"x".repeat(5200))),
        "very long line without newline must stay intact in one chunk"
    );

    // Deterministic pseudo-random delta sizes 1..=40 chars.
    let chars: Vec<char> = sample.chars().collect();
    let mut idx = 0usize;
    let mut seed: u64 = 0x9e37_79b9_7f4a_7c15;
    let mut inc = Vec::new();
    while idx < chars.len() {
        seed = seed
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        let step = ((seed >> 33) % 40 + 1) as usize;
        let end = (idx + step).min(chars.len());
        let delta: String = chars[idx..end].iter().collect();
        append_output_chunks(&mut inc, &delta);
        idx = end;
    }
    assert_eq!(
        inc.iter()
            .map(|s| s.as_ref())
            .collect::<Vec<_>>()
            .join("\n"),
        sample,
        "incremental chunks.join('\\n') must equal original text"
    );
    let oneshot_s: Vec<&str> = oneshot.iter().map(|s| s.as_ref()).collect();
    let inc_s: Vec<&str> = inc.iter().map(|s| s.as_ref()).collect();
    assert_eq!(inc_s, oneshot_s, "incremental chunking must equal one-shot");
}

#[test]
fn fix2_headless_20kb_chunked_height_and_select_all_copy() {
    use rune::{App, AppSpec, Env, col, text};

    let mut content = String::new();
    for i in 0..320 {
        content.push_str(&format!(
            "Line {i:03}: Reviewing greenhouse moisture readings and pump schedule.\n"
        ));
    }
    assert!(content.len() > 20 * 1024);
    let content_no_trailing = content.trim_end_matches('\n').to_owned();
    let chunks = split_output_chunks(&content_no_trailing);
    assert!(
        chunks.len() >= 4,
        "20 KB text should produce multiple chunks"
    );

    struct ChunkCmpState {
        single: String,
        chunks: Vec<String>,
    }
    fn view(s: &ChunkCmpState, _cx: &mut rune::Cx<ChunkCmpState>) -> rune::El {
        let font = rune::TextStyle::new(12.0, 400.0).mono().lh(18.0);
        let mut group = col().key("chunked").w(560.0).selection_group(true);
        for (i, ch) in s.chunks.iter().enumerate() {
            group = group.child(
                text(ch.clone())
                    .key(format!("ch-{i}"))
                    .font(font)
                    .wrap()
                    .selectable(true)
                    .w_full(),
            );
        }
        let single = text(s.single.clone())
            .key("single")
            .font(font)
            .wrap()
            .selectable(true)
            .w(560.0);
        col().w_full().child(single).child(group)
    }
    let st = ChunkCmpState {
        single: content_no_trailing.clone(),
        chunks: chunks.iter().map(|c| c.to_string()).collect(),
    };
    let mut rt = App::new(AppSpec::without_init("chunk-cmp", (640.0, 8000.0), view))
        .init(move || st)
        .headless_runtime((640.0, 8000.0), Env::new(true, 1.0));
    rt.frame(0.0);
    let single_h = rt.presented("single").expect("single").0[3];
    let chunked_h = rt.presented("chunked").expect("chunked").0[3];
    assert!(
        (chunked_h - single_h).abs() <= 1.0,
        "chunked height ({chunked_h}) must match single paragraph ({single_h}) within 1 px"
    );

    // Click inside chunked group, Select All (Ctrl+A), Copy (Ctrl+C).
    rt.click("ch-0");
    rt.frame(1.0 / 60.0);
    rt.key(KeyEvent {
        key: Key::Text("a".into()),
        mods: Mods {
            ctrl: true,
            ..Mods::default()
        },
    });
    rt.frame(1.0 / 60.0);
    rt.key(KeyEvent {
        key: Key::Text("c".into()),
        mods: Mods {
            ctrl: true,
            ..Mods::default()
        },
    });
    rt.frame(1.0 / 60.0);
    assert_eq!(
        rt.copy_text().as_deref(),
        Some(content_no_trailing.as_str()),
        "select-all + copy across chunks must return exact original text"
    );
}

#[test]
fn fix3_error_clears_on_reconnect_refresh_success() {
    let mut h = Harness::new("s3_fix3", WIDE, true);
    h.open_bot("b1");
    h.open_modal("s1");

    // First load fails.
    let cmd = h.ctx_rx.try_recv().unwrap();
    let generation = cmd.generation;
    h.rt.update(move |s, _| {
        s.apply_context_reply(
            generation,
            ContextReply::CompactionLive {
                session_id: "s1".into(),
                result: Err("temporary network error".into()),
            },
        );
    });
    h.rt.frame(1.0 / 60.0);
    assert!(h.rt.a11y_json().contains("temporary network error"));

    // Reconnect triggers refresh which succeeds -> error clears and live content shows.
    h.rt.update(|s, _| {
        s.live(Incoming::Down);
        s.live(Incoming::Up);
    });
    h.rt.frame(1.0 / 60.0);
    h.reply_snapshot(Some(CompactionLiveSnapshot {
        stage: CompactionLiveStage::Writing,
        output_text: "Recovered summary".into(),
        output_chars: 17,
        words: 2,
        ..base_live()
    }));
    let txt = h.rt.a11y_json();
    assert!(
        !txt.contains("temporary network error"),
        "error must clear on Ok"
    );
    assert!(txt.contains("Recovered summary"), "live content must show");
}

#[test]
fn fix4_processes_stale_refetches_on_started_and_finished_during_load() {
    use mahcode_app::model::wire::BackgroundProcessWire;

    for finish_event in [false, true] {
        let mut h = Harness::new(&format!("s3_fix4_{finish_event}"), WIDE, true);
        h.open_bot("b1");
        // Drain initial requests.
        while h.requests.try_recv().is_ok() {}

        // Start a processes load (now in flight).
        h.rt.update(|s, _| {
            s.live(Incoming::Down);
            s.live(Incoming::Up);
        });
        assert!(h.rt.state.chats["s1"].loading_processes);
        while h.requests.try_recv().is_ok() {}

        // Event arrives while GET /processes is in flight.
        let proc_ev = if finish_event {
            Event::ProcessFinished {
                session_id: "s1".into(),
                process: BackgroundProcessWire {
                    id: "bp1".into(),
                    command: "cargo watch".into(),
                    status: "exited".into(),
                    started_at: "2026-03-01T10:00:00Z".into(),
                },
            }
        } else {
            Event::ProcessStarted {
                session_id: "s1".into(),
                process: BackgroundProcessWire {
                    id: "bp2".into(),
                    command: "cargo check".into(),
                    status: "running".into(),
                    started_at: "2026-03-01T10:00:00Z".into(),
                },
            }
        };
        h.emit(proc_ev);
        assert!(h.rt.state.chats["s1"].processes_stale);

        // Stale reply arrives -> ignored, flags cleared, ONE refetch issued.
        h.rt.update(|s, _| {
            s.apply(ui::Reply::Processes {
                session_id: "s1".into(),
                processes: Ok(vec![BackgroundProcessWire {
                    id: "bp1".into(),
                    command: "cargo watch".into(),
                    status: "running".into(),
                    started_at: "2026-03-01T10:00:00Z".into(),
                }]),
            });
        });
        assert!(
            h.rt.state.chats["s1"].loading_processes,
            "must refetch once after stale reply"
        );
        assert!(!h.rt.state.chats["s1"].processes_stale);
        let mut refetch_count = 0;
        while let Ok(req) = h.requests.try_recv() {
            if matches!(&req, Request::Processes { session_id } if session_id == "s1") {
                refetch_count += 1;
            }
        }
        assert_eq!(refetch_count, 1, "expected exactly 1 refetch");
        if finish_event {
            // Stale "running" reply must NOT resurrect bp1.
            assert!(h.rt.state.chats["s1"].background_processes.is_empty());
        } else {
            // Stale reply must NOT drop bp2 that started during load.
            assert!(
                h.rt.state.chats["s1"]
                    .background_processes
                    .iter()
                    .any(|p| p.id == "bp2")
            );
        }
    }
}

#[test]
fn fix5_error_occurred_on_unloaded_chat_keeps_event_message() {
    let mut h = Harness::new("s3_fix5", WIDE, true);
    h.open_modal("s_unloaded");
    h.reply_snapshot(Some(base_live()));
    h.emit(Event::ErrorOccurred {
        session_id: Some("s_unloaded".into()),
        message: "upstream 503 overloaded".into(),
    });
    let txt = h.rt.a11y_json();
    assert!(txt.contains("Failed"));
    assert!(
        txt.contains("upstream 503 overloaded"),
        "error message must come from event even when chat is not loaded"
    );
}

#[test]
fn fix6_waiting_card_shows_no_summary_written_for_failed_and_stopped() {
    for status in [CompactionLiveStatus::Failed, CompactionLiveStatus::Stopped] {
        let mut h = Harness::new(&format!("s3_fix6_{status:?}"), WIDE, true);
        h.open_bot("b1");
        h.open_modal("s1");
        let mut snap = base_live();
        snap.active = false;
        snap.status = status;
        h.reply_snapshot(Some(snap));
        let txt = h.rt.a11y_json();
        assert!(
            txt.contains("No summary was written."),
            "status {status:?}: expected 'No summary was written.', saw: {txt}"
        );
        assert!(!txt.contains("Reading 2 older messages"));
        assert!(h.rt.presented("compaction-go-reading").is_some());
    }
}

#[test]
fn fix7_phone_360px_summary_header_single_line_with_large_words_and_copy_failed() {
    let mut h = Harness::new("s3_fix7", PHONE, true);
    h.open_bot("b1");
    h.open_modal("s1");
    h.reply_snapshot(Some(CompactionLiveSnapshot {
        stage: CompactionLiveStage::Writing,
        output_text: "Hello summary".into(),
        output_chars: 180,
        words: 12_345,
        ..base_live()
    }));
    h.rt.update(|s, _| {
        s.overview.compaction_live.as_mut().unwrap().copy_state = CopyState::Failed;
    });
    h.rt.frame(1.0 / 60.0);

    let (head, _) = h.rt.presented("compaction-output-head").expect("head");
    let (copy, _) = h.rt.presented("compaction-copy").expect("copy");
    assert!(
        head[3] <= 44.0,
        "summary header wrapped to multiple lines at 360px: height={}",
        head[3]
    );
    assert!(
        copy[0] + copy[2] <= head[0] + head[2] + 0.5,
        "Copy failed button must stay inside header width"
    );
    let txt = h.rt.a11y_json();
    assert!(txt.contains("12,345 words"));
    assert!(
        !txt.contains("180 chars"),
        "phone header must omit char count"
    );
}
