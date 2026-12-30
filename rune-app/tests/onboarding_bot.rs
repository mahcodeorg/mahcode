//! Step 3: the first bot and its folder, against a fixture daemon.

#[path = "onboarding_support/harness.rs"]
mod harness;
#[path = "onboarding_support/mod.rs"]
mod onboarding_support;

use std::sync::{Arc, Mutex};

use harness::{Harness, PHONE, WIDE, scratch};
use mahcode_app::model::onboarding::draft::{self, Draft};
use onboarding_support::{Daemon, FREE, Seen, models_json, setup_json};
use rune::Key;
use serde_json::{Value, json};

/// Refusals of the next creations of a bot, first one first.
type Refusals = Arc<Mutex<Vec<&'static str>>>;

fn bot() -> Value {
    json!({"id": "b1", "session_id": "s1", "name": "Alpha", "icon": "avatar:200",
           "color": "purple", "status": "idle", "kind": "project"})
}

fn folder(path: &str, parent: Value, git: bool, folders: Value) -> String {
    json!({"path": path, "parent": parent, "git": git, "folders": folders, "truncated": false})
        .to_string()
}

fn daemon() -> (Daemon, Refusals) {
    let refusals: Refusals = Arc::default();
    let next = Arc::clone(&refusals);
    let made = Arc::new(Mutex::new(false));
    let projects = Arc::new(Mutex::new(0));
    let server = Daemon::start(move |seen: &Seen| {
        let ok = |v: Value| (200, v.to_string());
        let create = |seen: &Seen| {
            let mut next = next.lock().unwrap();
            if next.is_empty() {
                *made.lock().unwrap() = true;
                return (200, bot().to_string());
            }
            let _ = seen;
            (400, json!({"message": next.remove(0)}).to_string())
        };
        match (seen.method.as_str(), seen.path.as_str()) {
            (_, "/api/onboarding") => ok(json!({"show": true})),
            ("GET", "/api/onboarding/setup") => {
                ok(setup_json("not_found", "not_found", "not_found"))
            }
            ("GET", "/api/models") => ok(models_json(&[FREE])),
            ("GET", "/api/utility-models") => ok(json!({"general": null, "private": null})),
            ("GET", "/api/bots") if *made.lock().unwrap() => ok(json!([bot()])),
            ("GET", "/api/bots") => ok(json!([])),
            ("POST", "/api/onboarding/project") => {
                let mut n = projects.lock().unwrap();
                *n += 1;
                ok(json!({"project": {"id": format!("p{n}")}}))
            }
            ("POST", "/api/personal-bots") => create(seen),
            ("POST", p) if p.starts_with("/api/projects/") => create(seen),
            ("GET", "/api/onboarding/folders") => (
                200,
                folder(
                    "",
                    json!(null),
                    false,
                    json!([{"name": "gone", "path": "/gone", "git": false}]),
                ),
            ),
            // Above the top: the drives, as Windows lists them.
            ("GET", "/api/onboarding/folders?path=") => (
                200,
                folder(
                    "",
                    json!(null),
                    false,
                    json!([{"name": "D:", "path": "D:", "git": false}]),
                ),
            ),
            ("GET", "/api/onboarding/folders?path=%2Fhome%2Fsam") => (
                200,
                folder(
                    "/home/sam",
                    json!(""),
                    false,
                    json!([{"name": "app", "path": "/home/sam/app", "git": true}]),
                ),
            ),
            ("GET", "/api/onboarding/folders?path=%2Fhome%2Fsam%2Fapp") => (
                200,
                folder("/home/sam/app", json!("/home/sam"), true, json!([])),
            ),
            ("GET", p) if p.starts_with("/api/onboarding/folders") => {
                (400, json!({"message": "No such folder."}).to_string())
            }
            _ => (404, String::new()),
        }
    });
    (server, refusals)
}

fn open(name: &str, draft: Draft, size: (f32, f32)) -> (Daemon, Refusals, Harness) {
    let (server, refusals) = daemon();
    let path = scratch(name).join("setup.json");
    draft::save(&path, Some(&draft));
    let h = Harness::open(&server.url, path, size);
    (server, refusals, h)
}

fn at_step_3() -> Draft {
    Draft {
        step: 2,
        ..Draft::default()
    }
}

fn posts(server: &Daemon) -> Vec<String> {
    server
        .requests()
        .iter()
        .filter(|s| s.method == "POST" && !s.path.contains("check-model"))
        .map(|s| s.path.clone())
        .collect()
}

#[test]
fn enter_makes_the_project_then_the_bot_and_opens_its_chat() {
    let (server, _, mut h) = open("bot_create", at_step_3(), WIDE);
    h.click("setup-name");
    h.type_text("Alpha");
    h.click("setup-example-0");
    assert!(h.shows("~/mahcode-projects/alpha"), "{}", h.text());
    h.click("setup-name");
    h.press(Key::Enter);

    assert_eq!(
        posts(&server),
        ["/api/onboarding/project", "/api/projects/p1/bots"]
    );
    let project = server.calls("POST /api/onboarding/project")[0].json();
    assert_eq!(project, json!({"name": "Alpha"}));
    let sent = server.calls("POST /api/projects/p1/bots")[0].json();
    let purpose = h.rt.state.onboarding.purpose.text.clone();
    assert_eq!(sent["name"], "Alpha");
    assert_eq!(sent["icon"], "avatar:200");
    assert_eq!(sent["color"], "purple");
    assert_eq!(sent["model"], FREE);
    assert_eq!(sent["description"], sent["instructions"]);
    assert_eq!(sent["description"], json!(purpose));
    let marks = server.calls("PUT /api/onboarding");
    assert_eq!(marks.last().unwrap().json(), json!({"state": "completed"}));

    assert!(!h.rt.state.onboarding.open);
    assert!(!h.draft.exists());
    assert_eq!(h.rt.state.selected_bot_id(), Some("b1"));
    h.settle();
    h.type_text("hello");
    assert_eq!(
        h.rt.state.draft.text, "hello",
        "the cursor is in the message box"
    );
}

#[test]
fn a_second_try_reuses_the_project_of_the_same_name() {
    let (server, refusals, mut h) = open("bot_retry", at_step_3(), WIDE);
    refusals.lock().unwrap().extend([
        "The disk is full.",
        "The disk is full.",
        "Project not found",
    ]);
    h.click("setup-name");
    h.type_text("Alpha");
    h.click("setup-create");
    assert!(
        h.shows("Could not create the bot. The disk is full. Your choices are kept; try again."),
        "{}",
        h.text()
    );
    h.click("setup-create");
    assert_eq!(
        posts(&server),
        [
            "/api/onboarding/project",
            "/api/projects/p1/bots",
            "/api/projects/p1/bots"
        ]
    );
    // Another name is another folder.
    h.click("setup-name");
    h.type_text(" Two");
    h.click("setup-create");
    assert_eq!(
        posts(&server)[3..],
        ["/api/onboarding/project", "/api/projects/p2/bots"]
    );
    // That refusal forgot the project.
    h.click("setup-create");
    assert_eq!(
        posts(&server)[5..],
        ["/api/onboarding/project", "/api/projects/p3/bots"]
    );
    assert!(!h.rt.state.onboarding.open);
}

#[test]
fn a_personal_bot_needs_no_project() {
    let (server, _, mut h) = open("bot_personal", at_step_3(), PHONE);
    // A long example wraps inside the phone's width.
    for i in 0..3 {
        let ([x, _, w, _], _) = h.rt.presented(&format!("setup-example-{i}")).unwrap();
        assert!(x + w <= PHONE.0 - 16.0, "example {i} ends at {}", x + w);
    }
    // The long one takes two lines rather than running past its own border.
    let ([.., h_long], _) = h.rt.presented("setup-example-1").unwrap();
    assert!(h_long > 30.0, "{h_long}");
    h.click("setup-create");
    assert_eq!(posts(&server), Vec::<String>::new(), "no name yet");
    h.click("setup-personal");
    assert!(h.shows("A personal bot helps you"), "{}", h.text());
    assert!(!h.shows("Project folder"));
    assert!(h.shows("Make a project bot instead"));
    h.click("setup-name");
    h.type_text("Alpha");
    h.click("setup-create");
    assert_eq!(posts(&server), ["/api/personal-bots"]);
}

#[test]
fn a_folder_is_typed_or_picked() {
    let (server, _, mut h) = open("bot_folder", at_step_3(), WIDE);
    h.click("setup-folder-existing");
    h.click("setup-path");
    h.type_text("/nowhere");
    h.wait(0.5);
    h.serve();
    assert!(h.shows("No such folder."), "{}", h.text());

    // A path that cannot be listed opens at the home folder, once.
    h.click("setup-browse");
    assert_eq!(server.calls("GET /api/onboarding/folders").len(), 1);
    assert!(h.shows("Choose a folder"), "{}", h.text());
    h.click("setup-folder-use");
    assert!(h.rt.presented("setup-folders").is_some(), "nothing to use");
    // The next failure is said.
    h.click("setup-folder-0");
    assert!(h.shows("No such folder."), "{}", h.text());
    h.click("setup-folder-cancel");

    h.rt.update(|state, _| {
        state.onboarding.path = rune::TextEdit::new("/home/sam".to_owned());
        state.onboarding.draft.path = "/home/sam".to_owned();
    });
    h.serve();
    h.click("setup-browse");
    assert!(h.shows("app (git repository)"), "{}", h.text());
    h.click("setup-folder-0");
    h.click("setup-folder-up");
    // Up from the top asks for the empty path: the list of drives.
    h.click("setup-folder-up");
    assert_eq!(server.calls("GET /api/onboarding/folders?path=").len(), 1);
    h.click("setup-folder-use");
    assert!(
        h.rt.presented("setup-folders").is_some(),
        "drives are no folder"
    );
    h.click("setup-folder-cancel");

    h.click("setup-browse");
    h.click("setup-folder-0");
    h.click("setup-folder-use");
    assert_eq!(h.rt.state.onboarding.draft.path, "/home/sam/app");
    h.wait(0.5);
    h.serve();
    assert!(!h.shows("isn’t a git repository"), "{}", h.text());

    h.click("setup-name");
    h.type_text("Alpha");
    h.press(Key::Enter);
    assert_eq!(
        server.calls("POST /api/onboarding/project")[0].json(),
        json!({"name": "", "path": "/home/sam/app"})
    );
}

#[test]
fn a_folder_without_git_is_said_and_the_page_rests() {
    let draft = Draft {
        folder: mahcode_app::model::onboarding::draft::FolderKind::Existing,
        path: "/home/sam".to_owned(),
        ..at_step_3()
    };
    let (_, _, mut h) = open("bot_rest", draft, WIDE);
    h.wait(0.5);
    h.serve();
    assert!(
        h.shows("This folder isn’t a git repository."),
        "{}",
        h.text()
    );
    h.wait(1.0);
    assert!(!h.rt.animating(), "{:?}", h.rt.animating_reasons());
    assert!(h.rt.wake_deadline().is_none());
}

#[test]
fn tab_walks_from_the_name_to_the_purpose() {
    let (_, _, mut h) = open("bot_tab", at_step_3(), WIDE);
    h.click("setup-name");
    assert!(h.rt.state.onboarding.name.focused);
    let mut presses = 0;
    while !h.rt.state.onboarding.purpose.focused && presses < 12 {
        h.press(Key::Tab);
        presses += 1;
    }
    // Six avatars and "More" lie between.
    assert_eq!(presses, 8);
    h.press(Key::Tab);
    assert!(!h.rt.state.onboarding.purpose.focused);
}

#[test]
fn settings_opens_the_guide_again_after_skip() {
    let (server, _, mut h) = open("bot_settings", at_step_3(), WIDE);
    h.click("setup-skip");
    assert!(!h.rt.state.onboarding.open);
    h.rt.update(|state, _| {
        state.open_app_settings(Some(
            mahcode_app::model::app_prefs::SettingsSection::General,
        ));
    });
    h.serve();
    assert!(h.shows("FIRST STEPS"), "{}", h.text());
    h.click("app-settings-setup-open");
    assert!(!h.rt.state.app_settings.open);
    assert!(h.rt.state.onboarding.open);
    // Skipped, so the draft is gone: the guide starts over.
    assert!(h.shows("Step 1 of 3"), "{}", h.text());
    assert_eq!(
        server.calls("PUT /api/onboarding").last().unwrap().json(),
        json!({"state": "skipped"})
    );
}
