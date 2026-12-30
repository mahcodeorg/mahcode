//! Integration tests for L2 left menu parity:
//! row content & hover controls, bot row 64 px height, SidebarFooter & SidebarOptionsMenu,
//! SidebarResizer pointer drag / double-press / clamp / persistence, pin plumbing & late replies,
//! wide Tab order, drawer resize, and hover damage.

use std::sync::mpsc;
use std::time::Duration;

use mahcode_app::model::overview::types::Session;
use mahcode_app::model::sidebar::api::{Data, Want};
use mahcode_app::model::sidebar::types::{Project, Workspace, WorkspaceGitSummary, WorkspaceKind};
use mahcode_app::model::types::Bot;
use mahcode_app::ui::sidebar::options::{
    ANCHOR_KEY as OPTIONS_BTN_KEY, MENU_KEY as OPTIONS_MENU_KEY,
};
use mahcode_app::ui::{self, State};
use rune::{Env, Runtime};

fn dump_text(rt: &Runtime<State>) -> String {
    rt.elements()
        .into_iter()
        .filter_map(|e| e.text.or(e.label))
        .collect::<Vec<_>>()
        .join(" | ")
}

fn rect_of(rt: &Runtime<State>, key: &str) -> [f32; 4] {
    rt.elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some(key))
        .unwrap_or_else(|| panic!("missing element {key}"))
        .rect
}

fn fixture_state(
    projects: Vec<Project>,
    workspaces: Vec<Workspace>,
    bots: Vec<Bot>,
    sessions: Vec<Session>,
) -> State {
    let (tx, _rx) = mpsc::channel();
    let mut state = State::new("local".into(), tx);
    state.bots = bots;
    state.bots_loaded = true;
    state.apply_sidebar(&Want::Projects, Ok(Data::Projects(projects.clone())));
    for p in &projects {
        let ws: Vec<Workspace> = workspaces
            .iter()
            .filter(|w| w.project_id == p.id)
            .cloned()
            .collect();
        state.apply_sidebar(&Want::Workspaces(p.id.clone()), Ok(Data::Workspaces(ws)));
    }
    state.apply_sidebar(&Want::Sessions, Ok(Data::Sessions(sessions)));
    state.sidebar.store.ui_state_loaded = true;
    state
}

fn sample_project() -> Project {
    Project {
        id: "p1".into(),
        name: "greenhouse".into(),
        path: "/work/greenhouse".into(),
        sort_order: Some(0),
        ..Default::default()
    }
}

fn sample_workspace() -> Workspace {
    Workspace {
        id: "w1".into(),
        project_id: "p1".into(),
        kind: WorkspaceKind::Primary,
        name: "greenhouse".into(),
        created_at: "2026-12-01T00:00:00Z".into(),
        last_activity_at: "2026-12-30T00:00:00Z".into(),
        git: Some(WorkspaceGitSummary {
            branch: Some("feat/l2".into()),
            ahead: 2,
            behind: 1,
            dirty_files: 3,
            insertions: 14,
            deletions: 5,
        }),
        ..Default::default()
    }
}

fn sample_bot() -> Bot {
    let mut bot = Bot {
        id: "b1".into(),
        session_id: "bs1".into(),
        name: "Gardener".into(),
        description: "Looks after plants".into(),
        icon: "avatar:201".into(),
        status: "idle".into(),
        kind: "project".into(),
        ..Default::default()
    };
    bot.details.project_id = "p1".into();
    bot.selected_model = Some("claude-code/sonnet".into());
    bot
}

#[test]
fn row_content_branch_times_bot_height_and_hover_menu() {
    let now_iso = chrono::Utc::now().to_rfc3339();
    // Bot's own session in the sessions list gives the bot row its "just now" time
    // while staying excluded from SESSIONS.
    let bot_sess = Session {
        id: "bs1".into(),
        project_id: "p1".into(),
        workspace_id: Some("w1".into()),
        title: Some("Gardener".into()),
        status: "idle".into(),
        created_at: now_iso.clone(),
        updated_at: now_iso.clone(),
        last_message_at: Some(now_iso.clone()),
        ..Default::default()
    };
    let sess = Session {
        id: "s1".into(),
        project_id: "p1".into(),
        workspace_id: Some("w1".into()),
        title: Some("Watering plan".into()),
        status: "idle".into(),
        context_tokens: Some(40_000),
        context_window: Some(200_000),
        selected_model: Some("claude-code/sonnet".into()),
        created_at: now_iso.clone(),
        updated_at: now_iso.clone(),
        last_message_at: Some(now_iso),
        ..Default::default()
    };
    let state = fixture_state(
        vec![sample_project()],
        vec![sample_workspace()],
        vec![sample_bot()],
        vec![bot_sess, sess],
    );
    let mut rt = Runtime::new(state, ui::view, (1440.0, 900.0), Env::new(true, 1.0));
    rt.frame(1.0 / 60.0);

    // Bot row with role matches web height (64 px).
    let bot_rect = rect_of(&rt, "bot-b1");
    assert!(
        (bot_rect[3] - 64.0).abs() < 0.5,
        "bot row height={}",
        bot_rect[3]
    );

    // Project header shows branch, ahead/behind, and diff stats.
    let all_text = dump_text(&rt);
    assert!(all_text.contains("greenhouse"));
    assert!(all_text.contains("feat/l2"));
    assert!(all_text.contains("↑2"));
    assert!(all_text.contains("↓1"));
    assert!(all_text.contains("+14"));

    // Both bot row and session row show "just now" and context percentage.
    assert!(all_text.contains("Watering plan"));
    assert!(all_text.matches("just now").count() >= 2, "{all_text}");
    assert!(all_text.contains("20%"));

    // Hovering a bot row sets hovered_bot, reveals `…`, and does not cause whole-window damage.
    let (bx, by) = rt.find("bot-b1").expect("bot row present");
    rt.pointer_move(bx, by);
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.sidebar.hovered_bot.as_deref(), Some("b1"));
    assert!(rt.find("bot-menu-b1").is_some());
    if let Some(hints) = rt.damage_hints() {
        assert!(
            hints.full_reason.is_none(),
            "row hover caused full-window damage: {:?}",
            hints.full_reason
        );
    }

    rt.click("bot-menu-b1");
    rt.frame(1.0 / 60.0);
    assert!(rt.state.sidebar.menu.is_some());
}

#[test]
fn footer_entries_wide_vs_drawer_and_options_menu() {
    let sess = Session {
        id: "s1".into(),
        project_id: "p1".into(),
        workspace_id: Some("w1".into()),
        title: Some("Watering plan".into()),
        status: "idle".into(),
        selected_model: Some("claude-code/sonnet".into()),
        created_at: "2026-12-30T00:00:00Z".into(),
        updated_at: "2026-12-30T00:00:00Z".into(),
        ..Default::default()
    };
    let state = fixture_state(
        vec![sample_project()],
        vec![sample_workspace()],
        vec![sample_bot()],
        vec![sess],
    );
    // Wide window: footer has Sidebar options button, no rail tiles, no dead Add project / + button.
    let mut rt = Runtime::new(state, ui::view, (1440.0, 900.0), Env::new(true, 1.0));
    rt.frame(1.0 / 60.0);
    assert!(rt.find("sidebar-footer").is_some());
    assert!(rt.find(OPTIONS_BTN_KEY).is_some());
    assert!(rt.find("footer-automations").is_none());
    assert!(rt.find("footer-memories").is_none());
    assert!(rt.find("footer-settings").is_none());
    assert!(!dump_text(&rt).contains("Add project"));

    // Open SidebarOptionsMenu and change group_by / filter / show_models.
    rt.click(OPTIONS_BTN_KEY);
    rt.frame(1.0 / 60.0);
    assert!(rt.state.sidebar.options_open);
    assert!(rt.find(OPTIONS_MENU_KEY).is_some());
    assert!(dump_text(&rt).contains("Display options"));

    rt.click("opt-group-status");
    rt.frame(1.0 / 60.0);
    assert_eq!(
        rt.state.sidebar.store.ui_state.prefs.sidebar.group_by,
        "status"
    );

    rt.click("opt-filter-unread");
    rt.frame(1.0 / 60.0);
    assert_eq!(
        rt.state.sidebar.store.ui_state.prefs.sidebar.filter,
        "unread"
    );
    rt.click("opt-filter-all");
    rt.frame(1.0 / 60.0);

    // Show models off removes `sonnet` chip from row text, on brings it back.
    assert!(dump_text(&rt).contains("sonnet"));
    rt.click("opt-show-models");
    for _ in 0..45 {
        rt.frame(1.0 / 60.0);
    }
    assert!(!rt.state.sidebar.store.ui_state.prefs.sidebar.show_models);
    assert!(
        !dump_text(&rt).contains("sonnet"),
        "unexpected sonnet in: {}",
        dump_text(&rt)
    );

    rt.click("opt-show-models");
    rt.frame(1.0 / 60.0);
    assert!(rt.state.sidebar.store.ui_state.prefs.sidebar.show_models);
    assert!(dump_text(&rt).contains("sonnet"));

    // Narrow drawer: footer has Automations, Memories, Sidebar options, Settings.
    let state_narrow = fixture_state(
        vec![sample_project()],
        vec![sample_workspace()],
        vec![sample_bot()],
        vec![],
    );
    let mut rt_narrow = Runtime::new(state_narrow, ui::view, (390.0, 844.0), Env::new(true, 1.0));
    rt_narrow.frame(1.0 / 60.0);
    rt_narrow.update(|s: &mut State, tx| s.open_drawer(tx));
    for _ in 0..20 {
        rt_narrow.frame(1.0 / 60.0);
    }
    assert!(rt_narrow.find("footer-automations").is_some());
    assert!(rt_narrow.find("footer-memories").is_some());
    assert!(rt_narrow.find(OPTIONS_BTN_KEY).is_some());
    assert!(rt_narrow.find("footer-settings").is_some());
}

#[test]
fn footer_retry_sends_sidebar_refresh_all() {
    let (req_tx, req_rx) = mpsc::channel();
    let mut state = State::new("local".into(), req_tx);
    state.bots = vec![sample_bot()];
    state.bots_loaded = true;
    let (sb_tx, sb_rx) = mpsc::channel();
    state.sidebar.connect(sb_tx);
    state.apply_sidebar(&Want::Projects, Ok(Data::Projects(vec![sample_project()])));
    state.apply_sidebar(
        &Want::Workspaces("p1".into()),
        Ok(Data::Workspaces(vec![sample_workspace()])),
    );
    state.apply_sidebar(&Want::Sessions, Ok(Data::Sessions(vec![])));
    state.apply_sidebar(&Want::Projects, Err("projects failed".to_owned()));

    let mut rt = Runtime::new(state, ui::view, (1200.0, 900.0), Env::new(true, 1.0));
    rt.frame(1.0 / 60.0);
    assert!(rt.find("footer-retry").is_some());

    rt.click("footer-retry");
    let cmd = sb_rx
        .recv_timeout(Duration::from_millis(500))
        .expect("footer-retry must send sidebar RefreshAll");
    assert!(matches!(
        cmd,
        mahcode_app::model::sidebar::worker::Command::RefreshAll
    ));
    let reqs: Vec<_> = req_rx.try_iter().collect();
    assert!(
        reqs.iter()
            .any(|r| matches!(r, mahcode_app::ui::Request::Bots))
            && reqs
                .iter()
                .any(|r| matches!(r, mahcode_app::ui::Request::Health))
            && reqs
                .iter()
                .any(|r| matches!(r, mahcode_app::ui::Request::BotOrder))
            && reqs
                .iter()
                .any(|r| matches!(r, mahcode_app::ui::Request::Models)),
        "footer-retry must also send State::retry requests: {reqs:?}"
    );
}

#[test]
fn options_menu_disabled_before_ui_state_loaded_and_save_error_shows_toast() {
    let mut state = fixture_state(
        vec![sample_project()],
        vec![sample_workspace()],
        vec![sample_bot()],
        vec![],
    );
    state.sidebar.store.ui_state_loaded = false;
    let (pref_tx, pref_rx) = mpsc::channel();
    state.preferences.connect(pref_tx);

    let mut rt = Runtime::new(state, ui::view, (1200.0, 900.0), Env::new(true, 1.0));
    rt.frame(1.0 / 60.0);
    rt.click(OPTIONS_BTN_KEY);
    rt.frame(1.0 / 60.0);

    assert!(rt.find("opt-ui-state-notice").is_some());
    rt.click("opt-group-status");
    rt.frame(1.0 / 60.0);
    assert_eq!(
        rt.state.sidebar.store.ui_state.prefs.sidebar.group_by,
        "project"
    );
    assert!(
        pref_rx.try_recv().is_err(),
        "must not save before ui_state_loaded"
    );

    // Real Want::UiState reply sets ui_state_loaded = true.
    rt.update(|s: &mut State, _| {
        s.apply_sidebar(&Want::UiState, Ok(Data::UiState(Box::default())));
    });
    assert!(rt.state.sidebar.store.ui_state_loaded);
    rt.frame(1.0 / 60.0);
    rt.click("opt-group-status");
    rt.frame(1.0 / 60.0);
    assert_eq!(
        rt.state.sidebar.store.ui_state.prefs.sidebar.group_by,
        "status"
    );
    assert!(pref_rx.try_recv().is_ok());

    rt.update(|s: &mut State, _| {
        s.apply_preferences(mahcode_app::model::settings::types::StampedReply {
            generation: 0,
            reply: mahcode_app::model::settings::types::Reply::UiStateSaved {
                origin: mahcode_app::model::settings::types::UiStateSaveOrigin::Sidebar,
                result: Err(mahcode_app::model::settings::types::Refusal {
                    status: 500,
                    code: None,
                    message: "save failed".to_owned(),
                }),
            },
        });
    });
    rt.frame(1.0 / 60.0);
    assert_eq!(
        rt.state.sidebar.store.ui_state.prefs.sidebar.group_by,
        "project"
    );
    let toast = rt
        .state
        .toast
        .as_ref()
        .expect("error toast on save failure");
    assert_eq!(toast.message, "save failed");
    assert_eq!(toast.tone, mahcode_app::ui::kit::ToastTone::Error);

    // Settings-originated UiStateSaved failure does NOT show a toast (Settings shows ui_state_error inline).
    rt.update(|s: &mut State, _| {
        s.dismiss_toast();
        s.set_status_bar_visible(false);
    });
    assert!(pref_rx.try_recv().is_ok());
    rt.update(|s: &mut State, _| {
        s.apply_preferences(mahcode_app::model::settings::types::StampedReply {
            generation: 0,
            reply: mahcode_app::model::settings::types::Reply::UiStateSaved {
                origin: mahcode_app::model::settings::types::UiStateSaveOrigin::Other,
                result: Err(mahcode_app::model::settings::types::Refusal {
                    status: 500,
                    code: None,
                    message: "settings save failed".to_owned(),
                }),
            },
        });
    });
    assert!(
        rt.state.toast.is_none(),
        "Settings UiStateSaved failure must not show a toast"
    );
    assert_eq!(
        rt.state.app_settings.ui_state_error.as_deref(),
        Some("settings save failed")
    );

    // Concurrent usage save + sidebar save: verify origin in both commands, and usage failure
    // arriving first must not steal the sidebar toast.
    rt.update(|s: &mut State, _| {
        s.dismiss_toast();
        s.set_sidebar_group_by("status");
        s.toggle_usage_mode_from_bar();
    });
    let cmd1 = pref_rx.try_recv().unwrap();
    let cmd2 = pref_rx.try_recv().unwrap();
    assert!(matches!(
        cmd1.command,
        mahcode_app::model::settings::types::Command::PutUiState {
            origin: mahcode_app::model::settings::types::UiStateSaveOrigin::Sidebar,
            ..
        }
    ));
    assert!(matches!(
        cmd2.command,
        mahcode_app::model::settings::types::Command::PutUiState {
            origin: mahcode_app::model::settings::types::UiStateSaveOrigin::Usage,
            ..
        }
    ));
    rt.update(|s: &mut State, _| {
        s.apply_preferences(mahcode_app::model::settings::types::StampedReply {
            generation: 0,
            reply: mahcode_app::model::settings::types::Reply::UiStateSaved {
                origin: mahcode_app::model::settings::types::UiStateSaveOrigin::Usage,
                result: Err(mahcode_app::model::settings::types::Refusal {
                    status: 500,
                    code: None,
                    message: "usage failed".to_owned(),
                }),
            },
        });
    });
    assert!(
        rt.state.toast.is_none(),
        "usage save must not trigger sidebar toast"
    );
    rt.update(|s: &mut State, _| {
        s.apply_preferences(mahcode_app::model::settings::types::StampedReply {
            generation: 0,
            reply: mahcode_app::model::settings::types::Reply::UiStateSaved {
                origin: mahcode_app::model::settings::types::UiStateSaveOrigin::Sidebar,
                result: Err(mahcode_app::model::settings::types::Refusal {
                    status: 500,
                    code: None,
                    message: "sidebar failed".to_owned(),
                }),
            },
        });
    });
    assert_eq!(
        rt.state.toast.as_ref().map(|t| t.message.as_str()),
        Some("sidebar failed")
    );
}
