//! Drag-and-drop performance benchmark with 60 projects, 100 bots and 500 sessions (debug build).
//! Run with: `capped cargo test --test bot_drag_perf -- --ignored --nocapture`

use std::sync::mpsc;
use std::time::Instant;

use mahcode_app::model::overview::api::{Data as OvData, Want as OvWant};
use mahcode_app::model::overview::types::{BotDetails, Session};
use mahcode_app::model::overview::worker::Message as OvMsg;
use mahcode_app::model::sidebar::types::{Project, Workspace, WorkspaceKind};
use mahcode_app::model::types::Bot;
use mahcode_app::ui::{self, Reply, State};
use rune::{App, AppSpec, Env};

const SIZE: (f32, f32) = (1200.0, 820.0);

fn build_large_state() -> State {
    let (tx, _rx) = mpsc::channel();
    let mut state = State::new("bench".to_owned(), tx);

    let mut projects = Vec::with_capacity(60);
    for p in 0..60 {
        let pid = format!("p{p}");
        projects.push(Project {
            id: pid.clone(),
            name: format!("project-{p:02}"),
            ..Project::default()
        });
        state.sidebar.store.workspaces.insert(
            pid.clone(),
            vec![Workspace {
                id: format!("w{p}"),
                project_id: pid,
                kind: WorkspaceKind::Primary,
                name: format!("ws-{p:02}"),
                ..Workspace::default()
            }],
        );
    }
    state.sidebar.store.projects = projects;
    state.sidebar.store.projects_loaded = true;

    let mut bots = Vec::with_capacity(100);
    for b in 0..100 {
        // Put 10 bots in p0 so we can drag within a dense section.
        let pid = if b < 10 {
            "p0".to_owned()
        } else {
            format!("p{}", (b - 10) % 60)
        };
        bots.push(Bot {
            id: format!("b{b}"),
            session_id: format!("bs{b}"),
            name: format!("Bot {b:02}"),
            description: format!("Handles tasks in {pid}"),
            icon: format!("avatar:{}", 200 + (b % 40)),
            color: "purple".to_owned(),
            kind: "project".to_owned(),
            created_at: b as i64,
            details: BotDetails {
                project_id: pid,
                ..Default::default()
            },
            ..Bot::default()
        });
    }
    state.apply(Reply::Bots(Ok(bots)));

    let mut sessions = Vec::with_capacity(500);
    for i in 0..500 {
        let p = i % 60;
        sessions.push(Session {
            id: format!("s{i}"),
            project_id: format!("p{p}"),
            workspace_id: Some(format!("w{p}")),
            title: Some(format!("Session {i}")),
            status: "idle".to_owned(),
            created_at: format!("2026-03-{:02}T10:00:00Z", (i % 28) + 1),
            updated_at: "2026-03-20T10:00:00Z".to_owned(),
            ..Session::default()
        });
    }
    state.apply_overview(OvMsg::Fetched(
        OvWant::Sessions,
        Ok(OvData::Sessions(sessions)),
    ));
    state
}

fn stats(samples: &[f64]) -> (f64, f64, f64) {
    let mut sorted = samples.to_vec();
    sorted.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let sum: f64 = sorted.iter().sum();
    let mean = sum / sorted.len() as f64;
    let p95 = sorted[((sorted.len() as f64 * 0.95).ceil() as usize).min(sorted.len() - 1)];
    let max = *sorted.last().unwrap();
    (mean, p95, max)
}

#[test]
#[ignore]
fn measure_drag_and_drop_frames_debug() {
    let state = build_large_state();
    let spec = AppSpec::without_init("bench", SIZE, ui::view);
    let mut rt = App::new(spec)
        .init(move || state)
        .headless_runtime(SIZE, Env::new(true, 1.0));
    for _ in 0..10 {
        rt.frame(1.0 / 60.0);
    }

    let (rect, _) = rt.presented("bot-b0").expect("bot-b0 visible");
    let (x, y0) = (rect[0] + 60.0, rect[1] + rect[3] * 0.5);
    rt.pointer_move(x, y0);
    rt.pointer_down(x, y0);
    rt.frame(1.0 / 60.0);

    let mut drag_ms = Vec::with_capacity(20);
    for step in 1..=20 {
        let y = y0 + step as f32 * 14.0;
        let t0 = Instant::now();
        rt.pointer_move(x, y);
        rt.frame(1.0 / 60.0);
        drag_ms.push(t0.elapsed().as_secs_f64() * 1000.0);
    }

    let t_drop = Instant::now();
    rt.pointer_up(x, y0 + 280.0);
    rt.frame(1.0 / 60.0);
    let drop_first_ms = t_drop.elapsed().as_secs_f64() * 1000.0;

    let mut settle_ms = Vec::with_capacity(19);
    for _ in 0..19 {
        let t0 = Instant::now();
        rt.frame(1.0 / 60.0);
        settle_ms.push(t0.elapsed().as_secs_f64() * 1000.0);
    }

    let (d_mean, d_p95, d_max) = stats(&drag_ms);
    let (s_mean, s_p95, s_max) = stats(&settle_ms);
    println!(
        "perf(60p/100b/500s debug): drag(20f) mean={d_mean:.2}ms p95={d_p95:.2}ms max={d_max:.2}ms | drop_first={drop_first_ms:.2}ms | post_drop(19f) mean={s_mean:.2}ms p95={s_p95:.2}ms max={s_max:.2}ms"
    );
    assert!(rt.state.sidebar.drag.is_none());
}
