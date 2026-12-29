//! Frame-time measurement for idle vs active compaction/context animation in Rune's headless
//! Runtime (debug build).
//! Run with: `capped cargo test --test compaction_perf -- --ignored --nocapture`

use std::sync::mpsc;
use std::time::Instant;

use mahcode_app::model::overview::api::{Data, Want};
use mahcode_app::model::overview::types::{BotContext, BotDetails};
use mahcode_app::model::overview::worker::Message as OvMsg;
use mahcode_app::model::socket::Incoming;
use mahcode_app::model::types::Bot;
use mahcode_app::model::wire::{Event, ServerMessage};
use mahcode_app::ui::{self, Reply, State};
use rune::{App, AppSpec, Env};

const SIZE: (f32, f32) = (1200.0, 820.0);

fn build_state() -> State {
    let (tx, _rx) = mpsc::channel();
    let mut state = State::new("perf".to_owned(), tx);
    state.apply(Reply::Bots(Ok(vec![Bot {
        id: "b1".into(),
        session_id: "s1".into(),
        name: "Gardener".into(),
        description: "Perf test bot".into(),
        icon: "avatar:201".into(),
        status: "idle".into(),
        details: BotDetails {
            context_enabled: true,
            keep_recent_turns: 4,
            ..Default::default()
        },
        ..Bot::default()
    }])));
    state.select("b1");
    state.apply_overview(OvMsg::Fetched(
        Want::Context("b1".into()),
        Ok(Data::Context(BotContext {
            enabled: true,
            ..Default::default()
        })),
    ));
    state
}

#[test]
#[ignore]
fn measure_idle_vs_animating_frame_times() {
    let mut spec = AppSpec::without_init("perf", SIZE, ui::view);
    spec.poll = Some(ui::poll);
    let mut rt = App::new(spec)
        .init(build_state)
        .headless_runtime(SIZE, Env::new(true, 1.0));
    for _ in 0..30 {
        rt.frame(1.0 / 60.0);
    }

    let idle_frames = 60;
    let t0 = Instant::now();
    for _ in 0..idle_frames {
        rt.frame(1.0 / 60.0);
    }
    let idle_avg_ms = t0.elapsed().as_secs_f64() * 1000.0 / idle_frames as f64;

    rt.update(|s, _| {
        s.live(Incoming::Messages(vec![ServerMessage::Event(
            Event::CompactionStarted {
                session_id: "s1".into(),
            },
        )]));
        s.live(Incoming::Messages(vec![ServerMessage::Event(
            Event::SessionSummaryProgress {
                session_id: "s1".into(),
                delta: "Writing summary tokens now.".into(),
                thinking: false,
                words: Some(120),
            },
        )]));
    });

    let active_frames = 60;
    let t1 = Instant::now();
    for _ in 0..active_frames {
        rt.frame(1.0 / 60.0);
    }
    let active_avg_ms = t1.elapsed().as_secs_f64() * 1000.0 / active_frames as f64;

    println!("idle_avg_ms={idle_avg_ms:.3} active_avg_ms={active_avg_ms:.3}");
}
