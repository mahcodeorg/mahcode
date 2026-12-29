//! Live-motion tests for running rows in the overview panel and left sidebar menu.

use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver};

use mahcode_app::loader;
use mahcode_app::model::overview::api;
use mahcode_app::model::overview::types::Session;
use mahcode_app::model::overview::worker::{Command, Message};
use mahcode_app::model::sidebar::worker as sidebar_worker;
use mahcode_app::model::source::Source;
use mahcode_app::ui::{self, Request, State};
use rune::{App, AppSpec, Env, Runtime};
use serde_json::{Value, json};

const WIDE: (f32, f32) = (1440.0, 900.0);

fn write_json(dir: &Path, file: &str, body: Value) {
    std::fs::write(dir.join(file), body.to_string()).unwrap();
}

fn overview_fixtures(name: &str, sessions: Value) -> Source {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(name);
    std::fs::create_dir_all(&dir).unwrap();
    write_json(
        &dir,
        "bots.json",
        json!([{"id": "b1", "session_id": "s1", "name": "Gardener", "icon": "avatar:201",
                "status": "idle", "selected_model": "example/model"}]),
    );
    write_json(&dir, "m_s1.json", json!([]));
    write_json(&dir, "sessions.json", sessions);
    Source::Fixtures(dir)
}

fn sidebar_fixtures(name: &str, status: &str) -> Source {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(name);
    std::fs::create_dir_all(&dir).unwrap();
    write_json(
        &dir,
        "bots.json",
        json!([{"id": "b1", "session_id": "bs1", "name": "Gardener", "project_id": "p1"}]),
    );
    write_json(
        &dir,
        "projects.json",
        json!([{"id": "p1", "name": "greenhouse"}]),
    );
    write_json(
        &dir,
        "workspaces_p1.json",
        json!([{"id": "w1", "project_id": "p1", "kind": "primary", "name": "greenhouse"}]),
    );
    write_json(
        &dir,
        "sessions.json",
        json!([{
            "id": "task1",
            "workspace_id": "w1",
            "project_id": "p1",
            "title": "Water the ferns",
            "status": status,
            "created_at": "2026-03-01T10:00:00Z",
            "updated_at": "2026-03-01T10:00:00Z"
        }]),
    );
    write_json(&dir, "m_bs1.json", json!([]));
    Source::Fixtures(dir)
}

struct Harness {
    rt: Runtime<State>,
    requests: Receiver<Request>,
    overview_cmds: Receiver<Command>,
    source: Source,
}

impl Harness {
    fn new(source: Source, reduced_motion: bool) -> Self {
        let (send, requests) = mpsc::channel();
        let (ov_tx, overview_cmds) = mpsc::channel();
        let mut state = State::new(source.name(), send);
        state.overview.connect(ov_tx);
        state.online = true;
        state.retry();
        loader::serve_pending(&mut state, &requests, &source);
        sidebar_worker::fetch_all_sync(&source, |want, result| state.apply_sidebar(&want, result));
        state.sidebar.seed_collapsed();
        let spec = AppSpec::without_init("live-rows", WIDE, ui::view);
        let mut rt = App::new(spec)
            .init(move || state)
            .headless_runtime(WIDE, Env::new(true, 1.0));
        rt.set_system_reduced_motion(reduced_motion);
        let mut h = Self {
            rt,
            requests,
            overview_cmds,
            source,
        };
        h.serve();
        h
    }

    fn settle(&mut self) {
        for _ in 0..90 {
            self.rt.frame(1.0 / 60.0);
        }
    }

    fn serve(&mut self) {
        for _ in 0..5 {
            self.settle();
            for req in self.requests.try_iter().collect::<Vec<_>>() {
                if let Some(reply) = loader::fetch(&self.source, req) {
                    self.rt.update(|state, _| state.apply(reply));
                }
            }
            for cmd in self.overview_cmds.try_iter().collect::<Vec<_>>() {
                if let Command::Fetch(want) = cmd {
                    let result = api::fetch(&self.source, &want);
                    self.rt.update(|state, _| {
                        state.apply_overview(Message::Fetched(want, result));
                    });
                }
            }
        }
    }

    fn rect(&self, key: &str) -> Option<[f32; 4]> {
        self.rt
            .presented(key)
            .map(|(r, _)| [r[0], r[1], r[2], r[3]])
            .filter(|r| r[2] > 0.0)
    }
}

#[test]
fn overview_running_managed_session_animates_and_presents_dot() {
    let source = overview_fixtures(
        "live-rows-running",
        json!([
            {"id": "busy", "owner_session_id": "s1", "title": "Prune the roses",
             "status": "running", "updated_at": "2026-03-01T11:00:00Z"}
        ]),
    );
    let mut h = Harness::new(source, false);
    h.rt.click("bot-b1");
    h.serve();

    assert!(
        h.rt.animating(),
        "running managed session should animate; reasons={:?}",
        h.rt.animating_reasons()
    );
    assert!(
        h.rect("session-busy-dot").is_some(),
        "managed row key + '-dot' should be presented"
    );
}

#[test]
fn overview_running_managed_session_reduced_motion_does_not_animate() {
    let source = overview_fixtures(
        "live-rows-running-rm",
        json!([
            {"id": "busy", "owner_session_id": "s1", "title": "Prune the roses",
             "status": "running", "updated_at": "2026-03-01T11:00:00Z"}
        ]),
    );
    let mut h = Harness::new(source, true);
    h.rt.click("bot-b1");
    h.serve();

    assert!(
        !h.rt.animating(),
        "reduced motion should not animate; reasons={:?}",
        h.rt.animating_reasons()
    );
}

#[test]
fn overview_idle_faulted_done_sessions_do_not_animate() {
    let source = overview_fixtures(
        "live-rows-quiet",
        json!([
            {"id": "idle", "owner_session_id": "s1", "title": "Wait quietly",
             "status": "idle", "updated_at": "2026-03-01T10:00:00Z"},
            {"id": "fault", "owner_session_id": "s1", "title": "Broken task",
             "status": "faulted", "updated_at": "2026-03-01T10:00:00Z"},
            {"id": "done", "owner_session_id": "s1", "title": "Finished task",
             "status": "completed", "updated_at": "2026-03-01T10:00:00Z"}
        ]),
    );
    let mut h = Harness::new(source, false);
    h.rt.click("bot-b1");
    h.serve();

    assert!(
        !h.rt.animating(),
        "idle/faulted/done sessions with an idle bot should not animate; reasons={:?}",
        h.rt.animating_reasons()
    );
}

#[test]
fn overview_row_rect_matches_between_running_and_idle_same_title() {
    use mahcode_app::ui::kit::{self, Entry, EntryLive, Theme};
    use rune::{Cx, El, col};

    fn view(live: &EntryLive, _: &mut Cx<EntryLive>) -> El {
        let theme = Theme::new(true);
        col().w(300.0).child(kit::entry(
            &theme,
            "row",
            Entry {
                dot: theme.accent,
                title: "Water the ferns",
                title_color: theme.fg,
                detail: Some("model · 1m ago".to_owned()),
                trailing: None,
                selected: false,
                live: *live,
            },
            None::<fn(&mut EntryLive)>,
            None,
        ))
    }
    let live = EntryLive {
        dot: true,
        title: true,
        reduced_motion: false,
    };
    let mut rt_run = App::new(AppSpec::without_init("rect-run", (320.0, 120.0), view))
        .init(move || live)
        .headless_runtime((320.0, 120.0), Env::new(true, 1.0));
    let mut rt_idle = App::new(AppSpec::without_init("rect-idle", (320.0, 120.0), view))
        .init(EntryLive::default)
        .headless_runtime((320.0, 120.0), Env::new(true, 1.0));
    rt_run.frame(0.0);
    rt_idle.frame(0.0);
    let r_run = rt_run.presented("row").expect("running row rect").0;
    let r_idle = rt_idle.presented("row").expect("idle row rect").0;
    for i in 0..4 {
        assert!(
            (r_run[i] - r_idle[i]).abs() <= 0.5,
            "rect[{i}] mismatch: running={r_run:?} idle={r_idle:?}"
        );
    }

    // In the full overview, running adds the trailing stop button, so left/top/height match.
    let running_src = overview_fixtures(
        "live-rows-rect-run",
        json!([
            {"id": "one", "owner_session_id": "s1", "title": "Water the ferns",
             "status": "running", "updated_at": "2026-03-01T10:00:00Z"}
        ]),
    );
    let idle_src = overview_fixtures(
        "live-rows-rect-idle",
        json!([
            {"id": "one", "owner_session_id": "s1", "title": "Water the ferns",
             "status": "idle", "updated_at": "2026-03-01T10:00:00Z"}
        ]),
    );
    let mut h_run = Harness::new(running_src, false);
    h_run.rt.click("bot-b1");
    h_run.serve();

    let mut h_idle = Harness::new(idle_src, false);
    h_idle.rt.click("bot-b1");
    h_idle.serve();

    let ov_run = h_run.rect("session-one").expect("running overview row");
    let ov_idle = h_idle.rect("session-one").expect("idle overview row");
    for i in [0, 1, 3] {
        assert!(
            (ov_run[i] - ov_idle[i]).abs() <= 0.5,
            "overview rect[{i}] mismatch: running={ov_run:?} idle={ov_idle:?}"
        );
    }
}

#[test]
fn sidebar_session_row_animates_when_running_and_stops_when_idle() {
    let source = sidebar_fixtures("live-rows-sidebar", "running");
    let mut h = Harness::new(source, false);
    assert!(
        h.rect("sess-task1").is_some(),
        "sidebar session row should be presented"
    );
    assert!(
        h.rt.animating(),
        "running sidebar session row should animate; reasons={:?}",
        h.rt.animating_reasons()
    );

    let idle_session: Session = serde_json::from_value(json!({
        "id": "task1",
        "workspace_id": "w1",
        "project_id": "p1",
        "title": "Water the ferns",
        "status": "idle",
        "created_at": "2026-03-01T10:00:00Z",
        "updated_at": "2026-03-01T10:00:00Z"
    }))
    .unwrap();
    h.rt.update(|state, _| {
        state.apply_overview(Message::Fetched(
            api::Want::Sessions,
            Ok(api::Data::Sessions(vec![idle_session])),
        ));
    });
    h.settle();

    assert!(
        !h.rt.animating(),
        "idle sidebar session row should stop animating; reasons={:?}",
        h.rt.animating_reasons()
    );
}
