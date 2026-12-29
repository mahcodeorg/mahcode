//! Shared fixtures and headless app for the live compaction tests.
#![allow(dead_code)]

use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver};

use mahcode_app::loader;
use mahcode_app::model::compaction::{
    CompactionInputItem, CompactionLiveInput, CompactionLiveSnapshot, CompactionLiveStage,
    CompactionLiveStatus,
};
use mahcode_app::model::context::{ContextCommand, ContextReply, StampedContextCommand};
use mahcode_app::model::socket::Incoming;
use mahcode_app::model::source::Source;
use mahcode_app::model::wire::{Event, ServerMessage};
use mahcode_app::ui::{self, Request, State};
use rune::{App, AppSpec, Env, Key, KeyEvent, Mods, Runtime};
use serde_json::json;

pub const WIDE: (f32, f32) = (1200.0, 820.0);
pub const PHONE: (f32, f32) = (360.0, 640.0);

pub fn base_live() -> CompactionLiveSnapshot {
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

pub fn write_two_bot_fixtures(name: &str) -> Source {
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

pub struct Harness {
    pub rt: Runtime<State>,
    pub requests: Receiver<Request>,
    pub ctx_rx: Receiver<StampedContextCommand>,
    pub source: Source,
}

impl Harness {
    pub fn new(name: &str, size: (f32, f32), reduced_motion: bool) -> Self {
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

    pub fn drain(&mut self) {
        let reqs = &self.requests;
        let src = &self.source;
        self.rt.update(|s, _| loader::serve_pending(s, reqs, src));
    }

    pub fn open_bot(&mut self, bot_id: &str) {
        let id = bot_id.to_owned();
        self.rt.update(move |s, _| s.select(&id));
        self.drain();
        self.rt.frame(1.0 / 60.0);
    }

    pub fn open_modal(&mut self, session_id: &str) {
        let sid = session_id.to_owned();
        self.rt
            .update(move |s, _| s.open_compaction_live_from(&sid, Some("activity-compaction")));
        self.rt.frame(1.0 / 60.0);
    }

    pub fn reply_snapshot(&mut self, snap: Option<CompactionLiveSnapshot>) {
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

    pub fn emit(&mut self, event: Event) {
        self.rt
            .update(move |s, _| s.live(Incoming::Messages(vec![ServerMessage::Event(event)])));
        self.rt.frame(1.0 / 60.0);
    }

    pub fn drain_fetches(&mut self) -> usize {
        let mut n = 0;
        while let Ok(cmd) = self.ctx_rx.try_recv() {
            if matches!(cmd.command, ContextCommand::FetchCompactionLive { .. }) {
                n += 1;
            }
        }
        n
    }

    pub fn press_key(&mut self, key: Key) {
        self.rt.key(KeyEvent {
            key,
            mods: Mods::default(),
        });
        self.rt.frame(1.0 / 60.0);
    }
}
