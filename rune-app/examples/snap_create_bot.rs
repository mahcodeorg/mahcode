//! Headless screenshot helper for creating bots (PARITY item 4, part A), with invented data.
//! Run with: `SNAP_SCENE=project timeout 30 cargo run --example snap_create_bot -- --rune-size
//! 1200x820 --rune-theme dark --rune-at 1.5 --prefer reduce-motion --rune-snap out.png`.
//! `SNAP_LARGE=1` sets the Large text size; a width under 900 opens the drawer first.
//! Scenes: entry, personal-empty, bots-empty, project, personal, personal-end, avatars,
//! refusal, sending.

use std::sync::mpsc;

use mahcode_app::model::app_prefs::FontSizePref;
use mahcode_app::model::overview::api::{Data as Over, Want as OverWant};
use mahcode_app::model::overview::types::UtilityModels;
use mahcode_app::model::overview::worker::Message;
use mahcode_app::model::sidebar::api::{Data, Want};
use mahcode_app::model::sidebar::types::{Project, Workspace, WorkspaceKind};
use mahcode_app::model::types::{Bot, PermissionInfo};
use mahcode_app::ui::sidebar::Tab;
use mahcode_app::ui::{self, Reply, State};
use rune::{App, AppSpec, Cx, El, TextEdit};

fn permissions() -> Vec<PermissionInfo> {
    serde_json::from_value(serde_json::json!([
        {"key": "files", "label": "Files", "help": "Read and write files in its folder.", "default": true},
        {"key": "files_elsewhere", "label": "Files elsewhere", "help": "Outside its folder.",
         "default": false, "requires": "files"},
        {"key": "commands", "label": "Commands", "help": "Run programs on this computer.",
         "default": false, "requires": "files", "needs_unlock": true},
        {"key": "web", "label": "Web", "help": "Search the web and read pages.", "default": true}
    ]))
    .expect("invented permissions")
}

fn gardener() -> Bot {
    let mut bot = Bot {
        id: "b1".into(),
        session_id: "s1".into(),
        name: "Gardener".into(),
        description: "Waters on time".into(),
        icon: "avatar:201".into(),
        color: "emerald".into(),
        kind: "project".into(),
        created_at: 1,
        ..Default::default()
    };
    bot.details.project_id = "p1".into();
    bot.details.context_enabled = true;
    bot.details.quota_resume_enabled = Some(true);
    bot
}

fn base_state(scene: &str) -> State {
    let (tx, _rx) = mpsc::channel();
    let mut state = State::new("http://127.0.0.1:4141".to_owned(), tx);
    state.apply_sidebar(
        &Want::Projects,
        Ok(Data::Projects(
            [("p1", "greenhouse"), ("p2", "orchard")]
                .map(|(id, name)| Project {
                    id: id.into(),
                    name: name.into(),
                    path: format!("/work/{name}"),
                    ..Default::default()
                })
                .to_vec(),
        )),
    );
    for (id, name) in [("p1", "greenhouse"), ("p2", "orchard")] {
        state.apply_sidebar(
            &Want::Workspaces(id.into()),
            Ok(Data::Workspaces(vec![Workspace {
                id: format!("w-{id}"),
                project_id: id.into(),
                kind: WorkspaceKind::Primary,
                name: name.into(),
                ..Default::default()
            }])),
        );
    }
    state.sidebar.store.ui_state_loaded = true;
    state.online = true;
    let bots = if scene == "bots-empty" {
        Vec::new()
    } else {
        vec![gardener()]
    };
    state.apply(Reply::Bots(Ok(bots)));
    let saved = UtilityModels {
        general: Some("acme/small".into()),
        ..Default::default()
    };
    state.apply_overview(Message::Fetched(
        OverWant::Utility,
        Ok(Over::Utility(saved)),
    ));
    match scene {
        "personal-empty" => state.set_sidebar_tab(Tab::Personal),
        "bots-empty" => state.set_sidebar_tab(Tab::Bots),
        "project" | "refusal" | "sending" => state.open_new_bot_dialog("p1"),
        "personal" | "personal-end" | "avatars" => {
            state.open_new_personal_bot_dialog();
            state.apply(Reply::Permissions {
                model: String::new(),
                result: Ok(permissions()),
            });
        }
        _ => {}
    }
    if let Some(form) = &mut state.sidebar.bot_dialog
        && matches!(scene, "refusal" | "sending")
    {
        form.name = TextEdit::new("Gardener");
    }
    match scene {
        "refusal" => {
            if let Some(form) = &mut state.sidebar.bot_dialog {
                form.error = Some("name already taken".into());
            }
        }
        "sending" => state.submit_bot_dialog(),
        _ => {}
    }
    if std::env::var_os("SNAP_LARGE").is_some() {
        state.app_prefs.font_size = FontSizePref::Large;
    }
    state
}

fn view(state: &State, cx: &mut Cx<State>) -> El {
    ui::view(state, cx).on_mount(|state: &mut State, tx| {
        let scene = std::env::var("SNAP_SCENE").unwrap_or_default();
        let dialog = state.sidebar.bot_dialog.is_some();
        if !dialog && std::env::var_os("SNAP_NARROW").is_some() {
            state.open_drawer(tx);
        }
        match scene.as_str() {
            "personal-end" => tx.scroll_into_view("fork-permission-web"),
            "avatars" => tx.scroll_into_view("fork-sec-color"),
            _ => {}
        }
    })
}

fn main() {
    let scene = std::env::var("SNAP_SCENE").unwrap_or_else(|_| "entry".into());
    let mut spec = AppSpec::without_init("snap-create-bot", (1200.0, 820.0), view);
    spec.poll = Some(ui::poll);
    App::new(spec)
        .init(move || base_state(&scene))
        .app_id("mahcode-snap-create-bot")
        .run();
}
