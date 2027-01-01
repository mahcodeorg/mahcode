//! Headless Runtime tests for Compaction and Bot Context (real pointer/key events, fake HTTP
//! server, isolation across bots, failed saves, reduced motion, 360 px layout, and frame timing).

#[path = "compaction_and_context/disabled.rs"]
mod disabled;

use std::io::{Read, Write};
use std::net::TcpListener;
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver};
use std::sync::{Arc, Mutex};
use std::thread;

use mahcode_app::loader;
use mahcode_app::model::api::Client;
use mahcode_app::model::compaction::{
    CompactionInputItem, CompactionLiveInput, CompactionLiveSnapshot, CompactionLiveStage,
    CompactionLiveStatus,
};
use mahcode_app::model::context::{
    self, BotContext, BotContextItem, BotContextProgress, ContextCommand, ContextReply,
    StampedContextCommand,
};
use mahcode_app::model::overview::api::{Data, Want};
use mahcode_app::model::overview::worker::Message as OvMsg;
use mahcode_app::model::socket::Incoming;
use mahcode_app::model::source::Source;
use mahcode_app::model::wire::{Event, ServerMessage};
use mahcode_app::ui::overview::compaction_state::CompactionTab;
use mahcode_app::ui::overview::context_state::{ContextTab, UpdateCardState, UpdatePhase};
use mahcode_app::ui::{self, Request, State};
use rune::{App, AppSpec, Env, Ime, Key, KeyEvent, Mods, Runtime};
use serde_json::{Value, json};

// The rail takes 64 of the width, so the card still has the room beside the chat.
const WIDE: (f32, f32) = (1500.0, 820.0);
const PHONE: (f32, f32) = (360.0, 760.0);

fn sample_context(bot_id: &str) -> Value {
    json!({
        "enabled": true,
        "building": false,
        "version": 3,
        "updated_at": 1_760_000_000_000i64,
        "last_attempt_at": 1_760_000_000_000i64,
        "last_error": null,
        "last_failed_at": null,
        "read_messages": null,
        "total_messages": null,
        "updating": false,
        "utility_missing": null,
        "progress": null,
        "pending_messages": 2,
        "rendered": "## Focus\n- Keep builds green\n",
        "rendered_chars": 29,
        "budget_chars": 4000,
        "items": [
            {
                "id": format!("{bot_id}-i1"),
                "section": "focus",
                "text": "Keep builds green",
                "status": "active",
                "pinned": true,
                "edited_by": "user",
                "source_message_id": "m1",
                "source_quote": "Please make sure builds stay green.",
                "created_at": 1_760_000_000_000i64,
                "updated_at": 1_760_000_000_000i64,
                "confirmed_at": 1_760_000_000_000i64
            },
            {
                "id": format!("{bot_id}-i2"),
                "section": "preferences",
                "text": "Prefer concise diffs",
                "status": "active",
                "pinned": false,
                "edited_by": "bot",
                "source_message_id": "m2",
                "source_quote": null,
                "created_at": 1_759_999_000_000i64,
                "updated_at": 1_759_999_000_000i64,
                "confirmed_at": null
            },
            {
                "id": format!("{bot_id}-i3"),
                "section": "decisions",
                "text": "Archived old decision",
                "status": "archived",
                "pinned": false,
                "edited_by": "bot",
                "source_message_id": null,
                "source_quote": null,
                "created_at": 1_759_998_000_000i64,
                "updated_at": 1_759_998_500_000i64,
                "confirmed_at": null
            }
        ]
    })
}

fn write_fixtures(name: &str) -> Source {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(name);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let bots = json!([
        {
            "id": "b1", "session_id": "s1", "name": "Gardener",
            "description": "Looks after plants", "icon": "avatar:201",
            "status": "idle", "context_enabled": true, "keep_recent_turns": 4,
            "context_tokens": 12000, "auto_compact_tokens": 32000
        },
        {
            "id": "b2", "session_id": "s2", "name": "Cook",
            "description": "Plans meals", "icon": "icon:coffee",
            "status": "idle", "context_enabled": true, "keep_recent_turns": 4
        }
    ]);
    std::fs::write(dir.join("bots.json"), bots.to_string()).unwrap();
    std::fs::write(
        dir.join("m_s1.json"),
        json!([
            {"id": "m1", "role": "user", "content": "Check the ferns.", "created_at": "2026-03-01T10:00:00Z"},
            {"id": "m2", "role": "assistant", "content": "All watered.", "created_at": "2026-03-01T10:01:00Z"}
        ])
        .to_string(),
    )
    .unwrap();
    std::fs::write(
        dir.join("m_s2.json"),
        json!([
            {"id": "m3", "role": "user", "content": "Plan dinner.", "created_at": "2026-03-01T10:02:00Z"}
        ])
        .to_string(),
    )
    .unwrap();
    std::fs::write(
        dir.join("context_b1.json"),
        sample_context("b1").to_string(),
    )
    .unwrap();
    std::fs::write(
        dir.join("context_b2.json"),
        sample_context("b2").to_string(),
    )
    .unwrap();
    Source::Fixtures(dir)
}

struct Harness {
    rt: Runtime<State>,
    requests: Receiver<Request>,
    ctx_rx: Receiver<StampedContextCommand>,
    source: Source,
}

impl Harness {
    fn new(name: &str, size: (f32, f32), dark: bool, reduced_motion: bool) -> Self {
        let source = write_fixtures(name);
        let (send, requests) = mpsc::channel();
        let (ctx_tx, ctx_rx) = mpsc::channel();
        let mut state = State::new(source.name(), send);
        state.overview.connect_context(ctx_tx);
        state.retry();
        loader::serve_pending(&mut state, &requests, &source);
        let env = Env::new(dark, 1.0);
        let _ = reduced_motion;
        let mut spec = AppSpec::without_init("test", size, ui::view);
        spec.poll = Some(ui::poll);
        let rt = App::new(spec)
            .init(move || state)
            .headless_runtime(size, env);
        let mut h = Self {
            rt,
            requests,
            ctx_rx,
            source,
        };
        h.settle(12);
        h
    }

    fn settle(&mut self, frames: usize) {
        for _ in 0..frames {
            self.rt.frame(1.0 / 60.0);
        }
    }

    fn serve_chat(&mut self) {
        for req in self.requests.try_iter().collect::<Vec<_>>() {
            if let Some(reply) = loader::fetch(&self.source, req) {
                self.rt.update(|s, _| s.apply(reply));
            }
        }
        self.settle(8);
    }

    fn serve_context(&mut self) {
        while let Ok(stamped) = self.ctx_rx.try_recv() {
            let reply = context::execute(&self.source, stamped.command);
            self.rt
                .update(|s, _| s.apply_context_reply(stamped.generation, reply));
        }
        self.settle(8);
    }

    fn open_bot(&mut self, bot_id: &str) {
        if self.rt.presented(&format!("bot-{bot_id}")).is_none() {
            // On a phone the bots are in the menu drawer.
            self.rt.click("menu");
            self.settle(20);
        }
        self.rt.click(&format!("bot-{bot_id}"));
        self.serve_chat();
        let ctx: BotContext =
            serde_json::from_value(sample_context(bot_id)).expect("valid sample context");
        let id = bot_id.to_owned();
        self.rt.update(|s, _| {
            s.apply_overview(OvMsg::Fetched(Want::Context(id), Ok(Data::Context(ctx))));
        });
        self.settle(8);
    }
}

fn live_snapshot(stage: CompactionLiveStage, active: bool) -> CompactionLiveSnapshot {
    CompactionLiveSnapshot {
        seq: Some(5),
        active,
        status: if active {
            CompactionLiveStatus::Running
        } else {
            CompactionLiveStatus::Completed
        },
        model: Some("nova-compact".into()),
        started_at_ms: 1_760_000_000_000,
        elapsed_ms: 14_000,
        stage,
        attempt: 1,
        input: Some(CompactionLiveInput {
            total_messages: 42,
            older_message_count: 34,
            kept_tail_count: 8,
            kept_turns: 4,
            tokens_before: 28_000,
            context_tokens_before: Some(28_000),
            has_previous_checkpoint: true,
            previous_checkpoint_chars: 1_240,
            previous_checkpoint_preview: Some("Earlier summary checkpoint...".into()),
            input_chars: 19_400,
            older_messages: vec![CompactionInputItem {
                role: "user".into(),
                chars: 220,
                preview: "Refactor the overview card to match the web layout.".into(),
                created_at: 1_759_999_000_000,
            }],
            omitted_messages: 33,
        }),
        thinking_text: "Checking which decisions are still active.".into(),
        thinking_chars: 42,
        output_text: "Summary of the conversation so far.".into(),
        output_chars: 35,
        words: 6,
        tokens_after: (!active).then_some(6_400),
        ..CompactionLiveSnapshot::default()
    }
}

#[test]
fn compaction_card_tracks_real_stages_and_opens_live_modal() {
    let mut h = Harness::new("compaction-stages", WIDE, true, false);
    h.open_bot("b1");

    // Start compaction -> Reading stage.
    h.rt.update(|s, _| {
        s.live(Incoming::Messages(vec![ServerMessage::Event(
            Event::CompactionStarted {
                session_id: "s1".into(),
            },
        )]));
    });
    h.settle(10);
    assert!(h.rt.find("overview-compaction-card").is_some());
    assert!(h.rt.find("working-compacting").is_none());
    assert!(h.rt.find("activity-compaction").is_some());

    // Queue waiting stage.
    h.rt.update(|s, _| {
        s.live(Incoming::Messages(vec![ServerMessage::Event(
            Event::UtilityQueued {
                session_id: "s1".into(),
                waiting: true,
            },
        )]));
    });
    h.settle(6);
    assert!(h.rt.find("overview-compaction-s1-stage-waiting").is_some());

    // Thinking stage.
    h.rt.update(|s, _| {
        s.live(Incoming::Messages(vec![ServerMessage::Event(
            Event::SessionSummaryProgress {
                session_id: "s1".into(),
                delta: "Analyzing older turns".into(),
                thinking: true,
                words: None,
            },
        )]));
    });
    h.settle(6);
    assert!(h.rt.find("overview-compaction-s1-stage-thinking").is_some());

    // Writing stage.
    h.rt.update(|s, _| {
        s.live(Incoming::Messages(vec![ServerMessage::Event(
            Event::SessionSummaryProgress {
                session_id: "s1".into(),
                delta: "Here is the concise summary ".repeat(8),
                thinking: false,
                words: Some(48),
            },
        )]));
    });
    h.settle(6);
    assert!(h.rt.find("overview-compaction-s1-stage-writing").is_some());

    // Open Live compaction modal via pointer click.
    h.rt.click("overview-compaction-card");
    h.settle(4);
    assert!(h.rt.state.overview.compaction_live.is_some());
    let cmd = h.ctx_rx.try_recv().expect("FetchCompactionLive requested");
    let snap = live_snapshot(CompactionLiveStage::Writing, true);
    h.rt.update(|s, _| {
        s.apply_context_reply(
            cmd.generation,
            ContextReply::CompactionLive {
                session_id: "s1".into(),
                result: Ok(Some(snap)),
            },
        );
    });
    h.settle(8);
    assert!(h.rt.find("compaction-live-dialog").is_some());
    assert!(h.rt.find("compaction-thinking-toggle").is_some());

    // Switch to Reading tab and toggle previous checkpoint.
    h.rt.click("compaction-tabs-1");
    h.settle(6);
    assert_eq!(
        h.rt.state.overview.compaction_live.as_ref().unwrap().tab,
        CompactionTab::Reading
    );
    assert!(h.rt.find("compaction-prev-toggle").is_some());
    h.rt.click("compaction-prev-toggle");
    h.settle(6);

    // Escape closes the modal.
    h.rt.key(KeyEvent {
        key: Key::Escape,
        mods: Mods::default(),
    });
    h.settle(6);
    assert!(h.rt.state.overview.compaction_live.is_none());
}

#[test]
fn bot_context_modal_isolates_bots_guards_unsaved_edits_and_pages_history() {
    let mut h = Harness::new("ctx-modal", WIDE, false, false);
    h.open_bot("b1");

    // Open Bot Context dialog.
    h.rt.click("open-bot-context");
    h.settle(4);
    h.serve_context();
    assert!(h.rt.find("bot-context-dialog").is_some());
    assert!(h.rt.find("ctx-item-b1-i1").is_some());

    // Start adding an item and type unsaved text.
    h.rt.click("ctx-add-item");
    h.settle(4);
    h.rt.click("ctx-editor-text");
    h.rt.ime(Ime::Commit("Unsaved note".into()));
    h.settle(4);

    // Background refresh MUST NOT drop the unsaved edit.
    let refreshed: BotContext =
        serde_json::from_value(sample_context("b1")).expect("valid sample context");
    h.rt.update(|s, _| {
        s.apply_overview(OvMsg::Fetched(
            Want::Context("b1".into()),
            Ok(Data::Context(refreshed)),
        ));
    });
    h.settle(4);
    assert_eq!(
        h.rt.state
            .overview
            .context_session
            .as_ref()
            .unwrap()
            .draft
            .as_ref()
            .unwrap()
            .text
            .text,
        "Unsaved note"
    );

    // Escape opens the discard confirmation bar instead of closing.
    h.rt.key(KeyEvent {
        key: Key::Escape,
        mods: Mods::default(),
    });
    h.settle(4);
    assert!(h.rt.find("ctx-discard-bar").is_some());

    // Keep editing preserves the draft.
    h.rt.click("ctx-discard-keep");
    h.settle(4);
    assert!(h.rt.find("ctx-discard-bar").is_none());
    assert!(h.rt.find("ctx-editor").is_some());

    // Discard closes cleanly and drops state.
    h.rt.key(KeyEvent {
        key: Key::Escape,
        mods: Mods::default(),
    });
    h.settle(4);
    h.rt.click("ctx-discard-confirm");
    h.settle(4);
    assert!(h.rt.state.overview.context_session.is_none());

    // Stale reply from a closed session is ignored.
    h.rt.update(|s, _| {
        s.apply_context_reply(
            0,
            ContextReply::ContextFetched {
                bot_id: "b1".into(),
                result: Ok(BotContext::default()),
            },
        );
    });
    assert!(h.rt.state.overview.context_session.is_none());

    // Reopen for b2 -> zero leakage from b1.
    h.open_bot("b2");
    h.rt.click("open-bot-context");
    h.settle(4);
    h.serve_context();
    assert!(h.rt.find("ctx-item-b2-i1").is_some());
    assert!(h.rt.find("ctx-item-b1-i1").is_none());

    // Switch to History tab.
    h.rt.click("ctx-tabs-2");
    h.settle(4);
    assert_eq!(
        h.rt.state.overview.context_session.as_ref().unwrap().tab,
        ContextTab::History
    );
}

#[test]
fn bot_context_failed_save_keeps_text_and_shows_error() {
    // Fake HTTP server that returns 500 on POST /items.
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let hits = Arc::new(Mutex::new(Vec::<String>::new()));
    let hits_srv = hits.clone();
    thread::spawn(move || {
        for stream in listener.incoming().take(4) {
            let Ok(mut stream) = stream else { break };
            let mut buf = [0u8; 4096];
            let n = stream.read(&mut buf).unwrap_or(0);
            let req = String::from_utf8_lossy(&buf[..n]).to_string();
            let first = req.lines().next().unwrap_or("").to_owned();
            hits_srv.lock().unwrap().push(first.clone());
            let (status, body) = if first.starts_with("POST /api/bots/b1/context/items") {
                (
                    "500 Internal Server Error",
                    r#"{"error":"Database locked"}"#,
                )
            } else {
                ("200 OK", r#"{"enabled":true,"items":[]}"#)
            };
            let resp = format!(
                "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            let _ = stream.write_all(resp.as_bytes());
        }
    });

    let source = Source::Daemon(Client::new(&format!("http://{addr}")));
    let mut h = Harness::new("ctx-fail-save", WIDE, true, false);
    h.source = source.clone();
    h.open_bot("b1");
    h.rt.click("open-bot-context");
    h.settle(4);
    // Drain initial fetch using fixtures context so editor works.
    let _ = h.ctx_rx.try_recv();
    h.rt.click("ctx-add-item");
    h.settle(4);
    h.rt.click("ctx-editor-text");
    h.rt.ime(Ime::Commit("Keep me on error".into()));
    h.settle(4);
    h.rt.click("ctx-editor-save");
    h.settle(4);
    let stamped = h.ctx_rx.try_recv().expect("AddItem command sent");
    let reply = context::execute(&source, stamped.command);
    h.rt.update(|s, _| s.apply_context_reply(stamped.generation, reply));
    h.settle(6);

    // Editor MUST stay open, text MUST be preserved, error MUST be visible.
    assert!(h.rt.find("ctx-editor").is_some());
    assert!(h.rt.find("ctx-save-error").is_some());
    assert_eq!(
        h.rt.state
            .overview
            .context_session
            .as_ref()
            .unwrap()
            .draft
            .as_ref()
            .unwrap()
            .text
            .text,
        "Keep me on error"
    );
}

#[test]
fn bot_context_edit_survives_patching_another_item() {
    let mut h = Harness::new("ctx-edit-survives-patch", WIDE, true, false);
    h.open_bot("b1");
    h.rt.click("open-bot-context");
    h.settle(4);
    h.serve_context();
    assert!(h.rt.find("ctx-item-b1-i1").is_some());

    // Open an edit of item A and type into it.
    h.rt.click("ctx-item-b1-i1");
    h.settle(4);
    h.rt.click("ctx-edit-b1-i1");
    h.settle(4);
    h.rt.click("ctx-editor-text");
    h.settle(2);
    h.rt.ime(Ime::Commit(" and more".into()));
    h.settle(4);

    // Pin item B: this sends a PatchItem for B only. Collapse A's card first, then
    // wheel the body so B's card is in view.
    h.rt.click("ctx-item-b1-i1");
    h.settle(4);
    let body = h.rt.presented("bot-context-body").expect("context body").0;
    for _ in 0..10 {
        h.rt.wheel(body[0] + body[2] * 0.5, body[1] + body[3] * 0.5, -300.0);
        h.settle(2);
        if h.rt.find("ctx-item-b1-i2").is_some() {
            let (r, _) = h.rt.presented("ctx-item-b1-i2").unwrap();
            if r[1] >= body[1] && r[1] + r[3] <= body[1] + body[3] {
                break;
            }
        }
    }
    h.rt.click("ctx-item-b1-i2");
    h.settle(4);
    h.rt.click("ctx-pin-b1-i2");
    h.settle(4);
    let (generation_b, _) = take_patch(&mut h, "b1-i2");
    h.rt.update(move |s, _| {
        s.apply_context_reply(
            generation_b,
            ContextReply::ItemPatched {
                bot_id: "b1".into(),
                result: Ok(BotContextItem {
                    id: "b1-i2".into(),
                    pinned: true,
                    ..Default::default()
                }),
            },
        );
    });
    h.settle(6);

    // B's reply must not close A's open edit.
    assert!(
        h.rt.find("ctx-editor").is_some(),
        "editor closed after another item was pinned"
    );
    let ses = h.rt.state.overview.context_session.as_ref().unwrap();
    assert!(!ses.saving_draft);
    assert_eq!(
        ses.draft.as_ref().expect("draft still open").text.text,
        "Keep builds green and more"
    );

    // Saving A: its own reply closes the edit.
    h.rt.click("ctx-editor-save");
    h.settle(4);
    let (generation_a, _) = take_patch(&mut h, "b1-i1");
    h.rt.update(move |s, _| {
        s.apply_context_reply(
            generation_a,
            ContextReply::ItemPatched {
                bot_id: "b1".into(),
                result: Ok(BotContextItem {
                    id: "b1-i1".into(),
                    text: "Keep builds green and more".into(),
                    ..Default::default()
                }),
            },
        );
    });
    h.settle(6);
    assert!(
        h.rt.find("ctx-editor").is_none(),
        "editor stayed open after saving its own item"
    );
    assert!(
        h.rt.state
            .overview
            .context_session
            .as_ref()
            .unwrap()
            .draft
            .is_none()
    );
}

fn take_patch(h: &mut Harness, item_id: &str) -> (u64, ContextCommand) {
    while let Ok(cmd) = h.ctx_rx.try_recv() {
        if let ContextCommand::PatchItem { item_id: id, .. } = &cmd.command
            && id == item_id
        {
            return (cmd.generation, cmd.command);
        }
    }
    panic!("no PatchItem for {item_id}");
}

#[test]
fn update_card_progress_starts_from_zero_on_a_new_run() {
    let mut card = UpdateCardState::default();
    let mut ctx = BotContext {
        updating: true,
        progress: Some(BotContextProgress {
            stage: "saving".into(),
            chunk: 2,
            chunks: 2,
            retry: None,
            queued: false,
        }),
        ..BotContext::default()
    };
    card.sync_for_bot("b1", Some(&ctx), 0.0);
    card.sync_for_bot("b1", Some(&ctx), 0.1);
    assert_eq!(card.phase, UpdatePhase::Running);
    assert!(card.furthest > 0.9, "part 2 of 2 nears the end");

    // The run ends.
    ctx.updating = false;
    ctx.progress = None;
    card.sync_for_bot("b1", Some(&ctx), 1.0);
    assert_eq!(card.phase, UpdatePhase::Done);

    // A new update starts without progress -> the bar begins at 0.0, not where the last one ended.
    ctx.updating = true;
    card.sync_for_bot("b1", Some(&ctx), 2.0);
    assert_eq!(card.phase, UpdatePhase::Running);
    assert_eq!(
        card.furthest, 0.0,
        "new run's bar must start at zero, not at the previous run's end"
    );
    assert!(
        card.progress.is_none(),
        "new run starts without the previous run's progress"
    );
}

#[test]
fn update_card_tracks_running_progress_done_and_failed() {
    let mut h = Harness::new("ctx-update-card", WIDE, true, false);
    h.open_bot("b1");

    h.rt.update(|s, _| {
        s.live(Incoming::Messages(vec![ServerMessage::Event(
            Event::BotContextUpdateStarted {
                session_id: "s1".into(),
                bot_id: "b1".into(),
                trigger: "manual".into(),
            },
        )]));
    });
    h.settle(6);
    assert_eq!(h.rt.state.overview.update_card.phase, UpdatePhase::Running);
    assert!(h.rt.find("overview-ctx-update-card").is_some());

    h.rt.update(|s, _| {
        s.live(Incoming::Messages(vec![ServerMessage::Event(
            Event::BotContextProgress {
                session_id: "s1".into(),
                bot_id: "b1".into(),
                trigger: "manual".into(),
                stage: "verifying".into(),
                chunk: 2,
                chunks: 3,
                retry: None,
                queued: false,
            },
        )]));
    });
    h.settle(6);
    let f1 = h.rt.state.overview.update_card.furthest;
    assert!(f1 > 0.5, "expected progress > 0.5, got {f1}");

    // Progress bar never regresses within a run.
    let p_back = BotContextProgress {
        stage: "reading".into(),
        chunk: 1,
        chunks: 3,
        retry: None,
        queued: false,
    };
    let mut ctx = serde_json::from_value::<BotContext>(sample_context("b1")).unwrap();
    ctx.updating = true;
    ctx.progress = Some(p_back);
    h.rt.update(|s, _| s.overview.update_card.sync_for_bot("b1", Some(&ctx), 1.0));
    assert_eq!(h.rt.state.overview.update_card.furthest, f1);

    // Finish with failure -> Dismiss button visible.
    h.rt.update(|s, _| {
        s.live(Incoming::Messages(vec![ServerMessage::Event(
            Event::BotContextUpdateFinished {
                session_id: "s1".into(),
                bot_id: "b1".into(),
                trigger: "manual".into(),
                ok: false,
                error: Some("Model timed out".into()),
            },
        )]));
    });
    h.settle(6);
    assert_eq!(h.rt.state.overview.update_card.phase, UpdatePhase::Failed);
    assert!(h.rt.find("overview-ctx-update-dismiss").is_some());
    h.rt.click("overview-ctx-update-dismiss");
    h.settle(6);
    assert_eq!(h.rt.state.overview.update_card.phase, UpdatePhase::Hidden);
}

#[test]
fn phone_360px_dialogs_do_not_overflow() {
    let mut h = Harness::new("phone-360", PHONE, false, true);
    h.open_bot("b1");
    h.rt.update(|s, _| s.open_bot_context("b1"));
    h.serve_context();
    let (rect, _) =
        h.rt.presented("bot-context-dialog")
            .expect("bot context dialog presented");
    assert!(
        rect[0] >= -0.5 && rect[0] + rect[2] <= PHONE.0 + 0.5,
        "Bot Context dialog overflowed 360px: {rect:?}"
    );
    h.rt.key(KeyEvent {
        key: Key::Escape,
        mods: Mods::default(),
    });
    h.settle(4);

    h.rt.update(|s, _| s.open_compaction_live("s1"));
    let cmd = h.ctx_rx.try_recv().unwrap();
    h.rt.update(|s, _| {
        s.apply_context_reply(
            cmd.generation,
            ContextReply::CompactionLive {
                session_id: "s1".into(),
                result: Ok(Some(live_snapshot(CompactionLiveStage::Writing, true))),
            },
        );
    });
    h.settle(6);
    let (rect2, _) =
        h.rt.presented("compaction-live-dialog")
            .expect("compaction live dialog presented");
    assert!(
        rect2[0] >= -0.5 && rect2[0] + rect2[2] <= PHONE.0 + 0.5,
        "Live compaction dialog overflowed 360px: {rect2:?}"
    );
}
