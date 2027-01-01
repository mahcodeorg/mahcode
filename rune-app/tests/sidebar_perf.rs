//! Integration & speed test for the projects sidebar using 60 projects, 100 bots and 500 sessions
//! of invented data.

use std::sync::mpsc;
use std::time::Instant;

use mahcode_app::model::overview::types::Session;
use mahcode_app::model::sidebar::api::{Data, Want};
use mahcode_app::model::sidebar::types::{Project, Workspace, WorkspaceKind};
use mahcode_app::model::types::Bot;
use mahcode_app::ui::{self, State};
use rune::{Env, Ime, Runtime};

fn synthetic_state(projects: usize, bots: usize, sessions: usize) -> State {
    let (tx, _rx) = mpsc::channel();
    let mut state = State::new("synthetic".into(), tx);

    let project_list: Vec<Project> = (0..projects)
        .map(|i| Project {
            id: format!("proj-{i:02}"),
            name: format!("project-{i:02}"),
            path: format!("/work/project-{i:02}"),
            sort_order: Some(i as i64),
            ..Default::default()
        })
        .collect();

    let mut bot_list = Vec::with_capacity(bots);
    for i in 0..bots {
        let mut bot = Bot {
            id: format!("bot-{i:03}"),
            session_id: format!("bot-sess-{i:03}"),
            name: format!("Bot {i:03}"),
            description: "Handles synthetic benchmark workloads".into(),
            icon: format!("avatar:{}", 200 + (i % 40)),
            status: if i % 7 == 0 { "running" } else { "idle" }.into(),
            unread: i % 11 == 0,
            kind: if i < 6 { "personal" } else { "project" }.into(),
            ..Default::default()
        };
        bot.details.project_id = format!("proj-{:02}", i % projects);
        bot.selected_model = Some(
            match i % 4 {
                0 => "claude-code/opus#medium",
                1 => "google/gemini-4-neon",
                2 => "openai/gpt-5",
                _ => "deepseek/deepseek-r1",
            }
            .into(),
        );
        bot.details.context_tokens = Some(12_000 + (i as u64 * 1_500) % 180_000);
        bot.details.auto_compact_tokens = Some(200_000);
        bot_list.push(bot);
    }

    let mut session_list = Vec::with_capacity(sessions);
    for i in 0..sessions {
        let proj_idx = i % projects;
        session_list.push(Session {
            id: format!("sess-{i:03}"),
            project_id: format!("proj-{proj_idx:02}"),
            workspace_id: Some(format!("ws-{proj_idx:02}")),
            title: Some(format!("Task thread {i:03}")),
            status: if i % 9 == 0 { "running" } else { "idle" }.into(),
            unread: i % 13 == 0,
            message_count: Some(3),
            context_tokens: Some(15_000),
            context_window: Some(200_000),
            created_at: "2026-12-01T10:00:00Z".into(),
            updated_at: "2026-12-28T10:00:00Z".into(),
            ..Default::default()
        });
    }

    state.bots = bot_list;
    state.bots_loaded = true;
    state.apply_sidebar(&Want::Projects, Ok(Data::Projects(project_list)));
    for i in 0..projects {
        let pid = format!("proj-{i:02}");
        state.apply_sidebar(
            &Want::Workspaces(pid.clone()),
            Ok(Data::Workspaces(vec![Workspace {
                id: format!("ws-{i:02}"),
                project_id: pid,
                kind: WorkspaceKind::Primary,
                name: "main".into(),
                created_at: "2026-12-01T00:00:00Z".into(),
                last_activity_at: "2026-12-28T00:00:00Z".into(),
                ..Default::default()
            }])),
        );
    }
    state.apply_sidebar(&Want::Sessions, Ok(Data::Sessions(session_list)));
    state
}

#[test]
fn large_sidebar_builds_and_lays_out_in_debug() {
    let state = synthetic_state(60, 100, 500);
    let t0 = Instant::now();
    let mut rt = Runtime::new(state, ui::view, (1200.0, 900.0), Env::new(true, 1.0));
    rt.frame(1.0 / 60.0);
    let first_frame = t0.elapsed();

    let t1 = Instant::now();
    rt.frame(1.0 / 60.0);
    let next_frame = t1.elapsed();

    println!(
        "sidebar perf (60 projects, 100 bots, 500 sessions): first_frame={first_frame:?} next_frame={next_frame:?}"
    );
    assert!(
        first_frame.as_secs() < 5,
        "first frame too slow: {first_frame:?}"
    );
}

#[test]
fn folding_and_selecting_work_in_runtime() {
    let state = synthetic_state(3, 4, 6);
    let mut rt = Runtime::new(state, ui::view, (1200.0, 900.0), Env::new(true, 1.0));
    rt.frame(1.0 / 60.0);

    rt.update(|s: &mut State, _| s.toggle_sidebar_fold("project:proj-00"));
    rt.frame(1.0 / 60.0);
    assert!(rt.state.sidebar.collapsed.contains("project:proj-00"));

    rt.update(|s: &mut State, _| s.toggle_sidebar_fold("project:proj-00"));
    rt.frame(1.0 / 60.0);
    assert!(!rt.state.sidebar.collapsed.contains("project:proj-00"));

    rt.update(|s: &mut State, _| s.select("bot-000"));
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.selected_bot_id(), Some("bot-000"));
    assert_eq!(rt.state.chat_id().as_deref(), Some("bot-sess-000"));

    rt.update(|s: &mut State, _| s.open_session("sess-001"));
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.managed_session_id(), Some("sess-001"));
    assert_eq!(rt.state.chat_id().as_deref(), Some("sess-001"));
}

/// Times of the frames that do real work; run with `--nocapture` to read them.
#[test]
fn large_sidebar_frames_after_changes() {
    let state = synthetic_state(60, 100, 500);
    let mut rt = Runtime::new(state, ui::view, (1200.0, 900.0), Env::new(true, 1.0));
    let run = |rt: &mut Runtime<State>, frames: usize| {
        let mut worst = std::time::Duration::ZERO;
        let mut total = std::time::Duration::ZERO;
        for _ in 0..frames {
            let t = Instant::now();
            rt.frame(1.0 / 60.0);
            worst = worst.max(t.elapsed());
            total += t.elapsed();
        }
        (total / frames as u32, worst)
    };
    run(&mut rt, 90);

    let mut sessions = rt
        .state
        .overview
        .store
        .sessions()
        .data
        .unwrap_or_default()
        .to_vec();
    sessions[0].title = Some("Renamed".into());
    let t = Instant::now();
    rt.update(|s: &mut State, _| s.apply_sidebar(&Want::Sessions, Ok(Data::Sessions(sessions))));
    rt.frame(1.0 / 60.0);
    let data = t.elapsed();
    run(&mut rt, 60);

    let t = Instant::now();
    rt.update(|s: &mut State, _| s.select("bot-000"));
    rt.frame(1.0 / 60.0);
    let select = t.elapsed();
    run(&mut rt, 90);

    rt.click("draft");
    run(&mut rt, 30);
    let mut typing = std::time::Duration::ZERO;
    for _ in 0..20 {
        let t = Instant::now();
        rt.ime(Ime::Commit("a".into()));
        rt.frame(1.0 / 60.0);
        typing += t.elapsed() / 20;
    }
    assert_eq!(rt.state.draft.text.len(), 20);

    rt.update(|s: &mut State, _| s.toggle_sidebar_fold("project:proj-00"));
    let fold = run(&mut rt, 20);
    run(&mut rt, 60);

    let (x, y) = rt.find("sidebar-scroll").expect("the sidebar scrolls");
    let mut scroll = (std::time::Duration::ZERO, std::time::Duration::ZERO);
    for _ in 0..30 {
        rt.wheel(x, y, -60.0);
        let (mean, worst) = run(&mut rt, 1);
        scroll = (scroll.0 + mean / 30, scroll.1.max(worst));
    }
    let idle = run(&mut rt, 30);
    println!(
        "new data {data:?}; select {select:?}; key press {typing:?}; fold (mean, worst) {fold:?}; scroll {scroll:?}; idle {idle:?}"
    );
}
