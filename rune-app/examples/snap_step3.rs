//! Headless screenshot helper for Step 3 Live compaction modal (dark and light at 2x).

use std::path::PathBuf;
use std::sync::mpsc;

use mahcode_app::loader;
use mahcode_app::model::compaction::{
    CompactionInputItem, CompactionLiveInput, CompactionLiveSnapshot, CompactionLiveStage,
    CompactionLiveStatus,
};
use mahcode_app::model::context::ContextReply;
use mahcode_app::model::source::Source;
use mahcode_app::ui::overview::compaction_state::CompactionTab;
use mahcode_app::ui::{self, State};
use rune::{App, AppSpec};
use serde_json::json;

fn fixtures(name: &str) -> Source {
    let dir = PathBuf::from(".tmp/rune-app/snap-step3-fixtures").join(name);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let bots = json!([{
        "id": "b1", "session_id": "s1", "name": "Gardener",
        "description": "Looks after plants and herbs", "icon": "avatar:201",
        "status": "running", "context_enabled": true, "keep_recent_turns": 4,
        "context_tokens": 18240, "auto_compact_tokens": 32000,
        "selected_model": "openai/gpt-5", "compacting": true
    }]);
    std::fs::write(dir.join("bots.json"), bots.to_string()).unwrap();
    let msgs = json!([
        {"id": "m1", "role": "user", "content": "Check the ferns and run the garden sensor tests.", "created_at": "2026-03-01T10:00:00Z"},
        {"id": "m2", "role": "assistant", "content": "Sure, inspecting moisture readings now.", "created_at": "2026-03-01T10:01:00Z"}
    ]);
    std::fs::write(dir.join("m_s1.json"), msgs.to_string()).unwrap();
    Source::Fixtures(dir)
}

fn sample_input() -> CompactionLiveInput {
    CompactionLiveInput {
        total_messages: 18,
        older_message_count: 14,
        kept_tail_count: 4,
        kept_turns: 2,
        tokens_before: 16_400,
        context_tokens_before: Some(18_240),
        has_previous_checkpoint: true,
        previous_checkpoint_chars: 186,
        previous_checkpoint_preview: Some(
            "## Prior checkpoint\n- Calibrated greenhouse soil sensors across beds A-D.\n- Verified irrigation pump schedule and added frost alert threshold (2 C).\n- Next: review weekly moisture trend."
                .into(),
        ),
        input_chars: 14_280,
        older_messages: vec![
            CompactionInputItem {
                role: "user".into(),
                chars: 92,
                preview: "Can we check why bed B moisture dropped faster than bed A overnight?".into(),
                created_at: 100,
            },
            CompactionInputItem {
                role: "assistant".into(),
                chars: 214,
                preview: "Inspecting the valve log: bed B drip line ran 12 minutes shorter after the filter flush. Adjusting duration and verifying sensor drift.".into(),
                created_at: 200,
            },
            CompactionInputItem {
                role: "tool".into(),
                chars: 480,
                preview: "{\"bed_a\": 48.2, \"bed_b\": 41.7, \"ambient_temp_c\": 14.3, \"valve_ok\": true}".into(),
                created_at: 300,
            },
            CompactionInputItem {
                role: "user".into(),
                chars: 64,
                preview: "Looks good, keep an eye on it and summarize our changes.".into(),
                created_at: 400,
            },
        ],
        omitted_messages: 10,
    }
}

fn base_snap() -> CompactionLiveSnapshot {
    CompactionLiveSnapshot {
        seq: Some(1),
        active: true,
        status: CompactionLiveStatus::Running,
        model: Some("anthropic/claude".into()),
        started_at_ms: chrono::Utc::now().timestamp_millis() - 12_000,
        elapsed_ms: 12_000,
        stage: CompactionLiveStage::Reading,
        queued: false,
        retry: None,
        attempt: 1,
        quality_retry_reason: None,
        input: Some(sample_input()),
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

fn make_state(scene: &str, dark: bool) -> State {
    let source = fixtures(scene);
    let (tx, rx) = mpsc::channel();
    let (ctx_tx, _ctx_rx) = mpsc::channel();
    let mut state = State::new(source.name(), tx);
    state.dark = Some(dark);
    state.overview.connect_context(ctx_tx);
    state.online = true;
    state.retry();
    loader::serve_pending(&mut state, &rx, &source);
    state.select("b1");
    loader::serve_pending(&mut state, &rx, &source);

    state.open_compaction_live_from("s1", Some("activity-compaction"));
    let generation = state.overview.compaction_live.as_ref().unwrap().generation;

    let mut snap = base_snap();
    match scene {
        "reading" => {
            snap.stage = CompactionLiveStage::Reading;
        }
        "waiting" => {
            snap.stage = CompactionLiveStage::Waiting;
            snap.queued = true;
        }
        "thinking" | "thinking-open-anim" => {
            snap.stage = CompactionLiveStage::Thinking;
            snap.thinking_text = "Reviewing 14 older messages.\nComparing bed A and bed B moisture logs before writing the concise checkpoint.\nPreserving frost alert threshold (2 C) and valve duration fix."
                .into();
            snap.thinking_chars = snap.thinking_text.chars().count() as u64;
        }
        "writing" | "phone-live" => {
            snap.stage = CompactionLiveStage::Writing;
            snap.thinking_text = "Identified the valve timing fix and sensor readings.".into();
            snap.thinking_chars = snap.thinking_text.chars().count() as u64;
            snap.output_text = "## Summary\n- Bed B drip line ran 12 minutes shorter after the filter flush; duration restored.\n- Soil sensors read 48.2% (A) and 41.7% (B) at 14.3 C.\n- Next: verify morning reading"
                .into();
            snap.output_chars = snap.output_text.chars().count() as u64;
            snap.words = 31;
        }
        "completed" => {
            snap.active = false;
            snap.status = CompactionLiveStatus::Completed;
            snap.output_text = "## Summary\n- Bed B drip line restored after filter flush.\n- Soil sensors verified across beds A-D.\n- Frost alert threshold stays at 2 C."
                .into();
            snap.output_chars = snap.output_text.chars().count() as u64;
            snap.words = 25;
            snap.tokens_after = Some(4_100);
        }
        "failed" => {
            snap.active = false;
            snap.status = CompactionLiveStatus::Failed;
            snap.error = Some("Compaction model returned HTTP 503: upstream overloaded.".into());
        }
        "attempt2" => {
            snap.attempt = 2;
            snap.stage = CompactionLiveStage::Writing;
            snap.quality_retry_reason =
                Some("Missing prior checkpoint facts (frost alert threshold).".into());
            snap.output_text = "## Summary (pass 2)\n- Preserved frost alert threshold (2 C) and valve timing update."
                .into();
            snap.output_chars = snap.output_text.chars().count() as u64;
            snap.words = 14;
        }
        "reading-tab" | "phone-reading" => {
            snap.stage = CompactionLiveStage::Writing;
            snap.output_text = "Draft summary in progress…".into();
            snap.output_chars = snap.output_text.chars().count() as u64;
            snap.words = 4;
        }
        _ => {}
    }

    state.apply_context_reply(
        generation,
        ContextReply::CompactionLive {
            session_id: "s1".into(),
            result: Ok(Some(snap)),
        },
    );
    if let Some(ses) = state.overview.compaction_live.as_mut() {
        if scene == "reading-tab" || scene == "phone-reading" {
            ses.set_tab(CompactionTab::Reading);
            ses.prev_open = true;
        }
        if scene == "thinking" {
            ses.thinking_open = true;
        }
        if scene == "thinking-open-anim" {
            ses.thinking_touched = true;
            ses.thinking_open = false;
        }
    }
    state
}

fn snap_poll(s: &mut State, clock: f64, tx: &mut rune::Tx) -> bool {
    let mut dirty = ui::poll(s, clock, tx);
    if std::env::var("SNAP_SCENE").as_deref() == Ok("thinking-open-anim")
        && clock >= 0.05
        && let Some(ses) = s.overview.compaction_live.as_mut()
        && !ses.thinking_open
    {
        ses.thinking_open = true;
        dirty = true;
    }
    dirty
}

fn main() {
    let scene = std::env::var("SNAP_SCENE").unwrap_or_else(|_| "writing".into());
    let dark = std::env::var("SNAP_THEME").unwrap_or_else(|_| "dark".into()) != "light";
    let size = if scene.starts_with("phone-") {
        (360.0, 640.0)
    } else {
        (1200.0, 760.0)
    };
    let state = make_state(&scene, dark);
    let mut spec = AppSpec::without_init("step3", size, ui::view);
    spec.poll = Some(snap_poll);
    App::new(spec)
        .init(move || state)
        .app_id("mahcode-snap-step3")
        .run();
}
