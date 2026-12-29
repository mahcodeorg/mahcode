//! Headless screenshot helper for Compaction and Bot Context scenes.
//! Run with: `unset WAYLAND_DISPLAY DISPLAY && capped cargo run --example snap_features -- --scene <name> --snap <path> --settle --size WxH --theme dark|light`

use std::sync::mpsc;

use mahcode_app::model::compaction::{
    CompactionInputItem, CompactionLiveInput, CompactionLiveSnapshot, CompactionLiveStage,
    CompactionLiveStatus, ModelRetry,
};
use mahcode_app::model::context::{
    BotContext, BotContextChange, BotContextItem, BotContextProgress,
};
use mahcode_app::model::overview::api::{Data, Want};
use mahcode_app::model::overview::types::BotDetails;
use mahcode_app::model::overview::worker::Message as OvMsg;
use mahcode_app::model::socket::Incoming;
use mahcode_app::model::types::{Bot, Message, Role};
use mahcode_app::model::wire::{Event, ServerMessage};
use mahcode_app::ui::overview::compaction_state::{CompactionLiveSession, CompactionTab};
use mahcode_app::ui::overview::context_state::{
    BotContextSession, ContextTab, ItemDraft, UpdatePhase,
};
use mahcode_app::ui::{self, Reply, State};
use rune::{App, AppSpec, Cx, El, TextEdit, col};

fn sample_context() -> BotContext {
    serde_json::from_value(serde_json::json!({
        "enabled": true,
        "building": false,
        "version": 4,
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
        "rendered": "## Focus\n- Keep all tests green\n- Polish animations\n",
        "rendered_chars": 49,
        "budget_chars": 4000,
        "items": [
            {
                "id": "i1",
                "section": "focus",
                "text": "Keep all tests green and match the web animations closely",
                "status": "active",
                "pinned": true,
                "edited_by": "user",
                "source_message_id": "m1",
                "source_quote": "Please match the web app behaviour, wording, and calm animations.",
                "created_at": 1_760_000_000_000i64,
                "updated_at": 1_760_000_000_000i64,
                "confirmed_at": 1_760_000_000_000i64
            },
            {
                "id": "i2",
                "section": "preferences",
                "text": "Prefer concise, readable modules under 400 lines",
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
                "id": "i3",
                "section": "decisions",
                "text": "Retired the legacy polling helper after adding live events",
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
    }))
    .unwrap()
}

fn sample_live(stage: CompactionLiveStage) -> CompactionLiveSnapshot {
    CompactionLiveSnapshot {
        seq: Some(7),
        active: true,
        status: CompactionLiveStatus::Running,
        model: Some("nova-compact-v2".into()),
        started_at_ms: chrono::Utc::now().timestamp_millis() - 18_000,
        elapsed_ms: 18_000,
        stage,
        attempt: 1,
        input: Some(CompactionLiveInput {
            total_messages: 48,
            older_message_count: 38,
            kept_tail_count: 10,
            kept_turns: 4,
            tokens_before: 29_400,
            context_tokens_before: Some(29_400),
            has_previous_checkpoint: true,
            previous_checkpoint_chars: 1_120,
            previous_checkpoint_preview: Some(
                "Previously agreed on keeping the overview clean and reusing kit components.".into(),
            ),
            input_chars: 21_600,
            older_messages: vec![
                CompactionInputItem {
                    role: "user".into(),
                    chars: 240,
                    preview: "Bring compaction and Bot Context up to the web app.".into(),
                    created_at: 1_759_999_000_000,
                },
                CompactionInputItem {
                    role: "assistant".into(),
                    chars: 680,
                    preview: "I read the web components and built the animated kit primitives.".into(),
                    created_at: 1_759_999_060_000,
                },
                CompactionInputItem {
                    role: "tool".into(),
                    chars: 320,
                    preview: "cargo test --test compaction_and_context: 5 passed".into(),
                    created_at: 1_759_999_120_000,
                },
            ],
            omitted_messages: 35,
        }),
        thinking_text: "Preserving active decisions, open test results, and exact UI requirements."
            .into(),
        thinking_chars: 76,
        output_text: "## Summary\n- Built reusable animated kit primitives (condensing lines, snake border, shimmer, stage sweep, segmented tabs).\n- Added live compaction modal with Live and Reading tabs.\n- Added Bot Context modal with sectioned items, editor, delete confirmation, and paged history.".into(),
        output_chars: 288,
        words: 42,
        ..Default::default()
    }
}

fn base_state(scene: &str) -> State {
    let (tx, _rx) = mpsc::channel();
    let mut s = State::new("demo".into(), tx);
    s.apply(Reply::Bots(Ok(vec![Bot {
        id: "b1".into(),
        session_id: "s1".into(),
        name: "Gardener".into(),
        description: "Looks after the greenhouse".into(),
        icon: "avatar:201".into(),
        status: "idle".into(),
        selected_model: Some("nova/nova-large".into()),
        details: BotDetails {
            context_enabled: true,
            keep_recent_turns: 4,
            context_tokens: Some(14_200),
            auto_compact_tokens: Some(32_000),
            ..Default::default()
        },
        ..Default::default()
    }])));
    s.select("b1");
    s.apply(Reply::Messages {
        session_id: "s1".into(),
        before: None,
        page: Ok(mahcode_app::model::types::Page {
            messages: vec![
                Message {
                    id: "m1".into(),
                    role: Role::User,
                    content: "Bring compaction and Bot Context up to the web app.".into(),
                    created_at: "2026-03-01T10:00:00Z".into(),
                    ..Default::default()
                },
                Message {
                    id: "m2".into(),
                    role: Role::Assistant,
                    content: "Working on matching the animations, layout, and interactions.".into(),
                    created_at: "2026-03-01T10:01:00Z".into(),
                    ..Default::default()
                },
            ],
            has_more: false,
        }),
    });
    let ctx = sample_context();
    s.apply_overview(OvMsg::Fetched(
        Want::Context("b1".into()),
        Ok(Data::Context(ctx.clone())),
    ));

    match scene {
        "compaction-writing" => {
            s.live(Incoming::Messages(vec![
                ServerMessage::Event(Event::CompactionStarted {
                    session_id: "s1".into(),
                }),
                ServerMessage::Event(Event::SessionSummaryProgress {
                    session_id: "s1".into(),
                    delta: "Writing summary ".repeat(12),
                    thinking: false,
                    words: Some(140),
                }),
            ]));
        }
        "compaction-waiting" => {
            s.live(Incoming::Messages(vec![
                ServerMessage::Event(Event::CompactionStarted {
                    session_id: "s1".into(),
                }),
                ServerMessage::Event(Event::UtilityQueued {
                    session_id: "s1".into(),
                    waiting: true,
                }),
            ]));
        }
        "compaction-retry" => {
            s.live(Incoming::Messages(vec![
                ServerMessage::Event(Event::CompactionStarted {
                    session_id: "s1".into(),
                }),
                ServerMessage::Event(Event::UtilityRetry {
                    session_id: "s1".into(),
                    discard_preview: false,
                    attempt: 2,
                    max_retries: 5,
                    retry_in_seconds: 6,
                    error: "Rate limited".into(),
                }),
            ]));
        }
        "live-modal-live" | "live-modal-reading" => {
            let mut ses = CompactionLiveSession::new(1, "s1".into());
            ses.fetched = true;
            ses.loading = false;
            ses.live = Some(sample_live(CompactionLiveStage::Writing));
            ses.thinking_open = true;
            ses.prev_open = scene == "live-modal-reading";
            ses.tab = if scene == "live-modal-reading" {
                CompactionTab::Reading
            } else {
                CompactionTab::Live
            };
            s.overview.compaction_live = Some(ses);
        }
        "ctx-items" | "ctx-edit" | "ctx-delete" | "ctx-history" => {
            let mut ses =
                BotContextSession::new(1, "b1".into(), "Gardener".into(), Some(ctx.clone()));
            if scene == "ctx-items" {
                ses.open_items.insert("i1".into());
            } else if scene == "ctx-edit" {
                let first: BotContextItem = ctx.items[0].clone();
                ses.draft = Some(ItemDraft {
                    base: Some(first.clone()),
                    section: first.section.clone(),
                    text: TextEdit::new(
                        "Keep all tests green and verify both light and dark themes",
                    ),
                    pinned: first.pinned,
                });
                ses.save_error = Some("Server returned 500: Database locked".into());
            } else if scene == "ctx-delete" {
                ses.open_items.insert("i1".into());
                ses.confirming_delete = Some("i1".into());
            } else if scene == "ctx-history" {
                ses.tab = ContextTab::History;
                ses.history.open_ids.insert("ch1".into());
                ses.history.cursor = Some(Some("cursor-1".into()));
                ses.history.changes = Some(vec![
                    BotContextChange {
                        id: "ch1".into(),
                        item_id: "i1".into(),
                        action: "update".into(),
                        actor: "user".into(),
                        trigger: "user".into(),
                        before: Some(BotContextItem {
                            id: "i1".into(),
                            section: "focus".into(),
                            text: "Keep tests green".into(),
                            status: "active".into(),
                            pinned: false,
                            ..Default::default()
                        }),
                        after: Some(ctx.items[0].clone()),
                        quote: Some("Please match the web app behaviour.".into()),
                        created_at: 1_760_000_000_000,
                        undone: false,
                    },
                    BotContextChange {
                        id: "ch2".into(),
                        item_id: "i2".into(),
                        action: "add".into(),
                        actor: "bot".into(),
                        trigger: "manual".into(),
                        before: None,
                        after: Some(ctx.items[1].clone()),
                        quote: None,
                        created_at: 1_759_999_000_000,
                        undone: true,
                    },
                ]);
            }
            s.overview.context_session = Some(ses);
        }
        "ctx-update-running" => {
            s.overview.update_card.bot_id = "b1".into();
            s.overview.update_card.phase = UpdatePhase::Running;
            s.overview.update_card.was_updating = true;
            s.overview.update_card.furthest = 0.62;
            s.overview.update_card.progress = Some(BotContextProgress {
                stage: "verifying".into(),
                chunk: 2,
                chunks: 3,
                retry: Some(ModelRetry {
                    attempt: 1,
                    max_retries: 3,
                    retry_in_seconds: 4,
                    error: "Busy".into(),
                }),
                queued: false,
            });
        }
        "ctx-update-failed" => {
            s.overview.update_card.bot_id = "b1".into();
            s.overview.update_card.phase = UpdatePhase::Failed;
            s.overview.update_card.error = Some("The utility model returned an error.".into());
        }
        _ => {}
    }
    s
}

fn motion_view(_: &(), cx: &mut Cx<()>) -> El {
    let dark = cx.env().system_dark;
    let theme = mahcode_app::ui::Theme::new(dark);
    let stages = [
        (mahcode_app::ui::kit::CondenseStage::Waiting, "Waiting"),
        (mahcode_app::ui::kit::CondenseStage::Reading, "Reading"),
        (mahcode_app::ui::kit::CondenseStage::Thinking, "Thinking"),
        (mahcode_app::ui::kit::CondenseStage::Writing, "Writing"),
        (mahcode_app::ui::kit::CondenseStage::Finishing, "Finishing"),
    ];
    let mut anims = rune::row().w_full().gap(24.0);
    for (stage, label) in stages {
        anims = anims.child(
            col()
                .items_center()
                .gap(6.0)
                .child(mahcode_app::ui::kit::condense(
                    &theme,
                    mahcode_app::ui::kit::Condense {
                        key: format!("sf-cond-{label}"),
                        stage,
                        size: 48.0,
                        reduced_motion: false,
                    },
                ))
                .child(
                    rune::text(label)
                        .font(theme.text(11.0, 500.0))
                        .color(theme.muted),
                ),
        );
    }
    let card_w = mahcode_app::ui::kit::summary_progress_card(
        &theme,
        mahcode_app::ui::kit::SummaryProgressProps {
            key: "snap-summary-writing",
            headline: "Compacting the context",
            stage: mahcode_app::ui::kit::CondenseStage::Writing,
            elapsed_ms: Some(18_000),
            words: 140,
            retry: None,
            steps: mahcode_app::ui::kit::SUMMARY_STEPS,
            hint: "Messages wait until it is done.",
            footnote: "The chat is locked until this finishes.",
            error: None,
            reduced_motion: false,
        },
        None::<(&str, fn(&mut ()))>,
    );
    let card_r = mahcode_app::ui::kit::summary_progress_card(
        &theme,
        mahcode_app::ui::kit::SummaryProgressProps {
            key: "snap-summary-retry",
            headline: "Summarizing the chat for the new model",
            stage: mahcode_app::ui::kit::CondenseStage::Reading,
            elapsed_ms: Some(9_000),
            words: 0,
            retry: Some(mahcode_app::ui::kit::RetryInfo {
                attempt: 2,
                max_retries: 5,
                retry_in_seconds: 6,
                error: "Rate limited",
            }),
            steps: mahcode_app::ui::kit::SUMMARY_STEPS,
            hint: "Messages wait until it is done.",
            footnote: "The chat is locked until this finishes.",
            error: None,
            reduced_motion: false,
        },
        Some(("Cancel", |_: &mut ()| {})),
    );
    col()
        .w_full()
        .h_full()
        .padding(32.0)
        .gap(24.0)
        .fill(theme.canvas)
        .child(
            rune::text("Condensing animations & SummaryProgressCard")
                .font(theme.text(16.0, 600.0))
                .color(theme.fg),
        )
        .child(anims)
        .child(card_w)
        .child(card_r)
}

fn main() {
    let scene_env = std::env::var("SNAP_SCENE").unwrap_or_else(|_| "motion-gallery".into());
    let scene = scene_env.as_str();
    if scene == "motion-gallery" {
        App::new(AppSpec::without_init("motion", (760.0, 520.0), motion_view))
            .init(|| ())
            .app_id("mahcode-snap-motion")
            .run();
        return;
    }
    let scene_owned = scene.to_owned();
    let mut spec = AppSpec::without_init("snap", (1200.0, 820.0), ui::view);
    spec.poll = Some(ui::poll);
    App::new(spec)
        .init(move || base_state(&scene_owned))
        .app_id("mahcode-snap")
        .run();
}
