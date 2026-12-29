//! Regression tests for live compaction fixes (points 1-7).

mod compaction_support;
mod support;

use compaction_support::*;

use mahcode_app::model::compaction::{
    CompactionLiveSnapshot, CompactionLiveStage, CompactionLiveStatus,
};
use mahcode_app::model::context::ContextReply;
use mahcode_app::model::socket::Incoming;
use mahcode_app::model::wire::Event;
use mahcode_app::ui::overview::compaction_state::{
    CompactionLiveSession, CopyState, append_output_chunks, split_output_chunks,
};
use mahcode_app::ui::{self, Request};
use rune::{Key, KeyEvent};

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
        mods: support::keys::primary_mods(),
    });
    rt.frame(1.0 / 60.0);
    rt.key(KeyEvent {
        key: Key::Text("c".into()),
        mods: support::keys::primary_mods(),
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
                    ..Default::default()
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
                    ..Default::default()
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
                    ..Default::default()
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
