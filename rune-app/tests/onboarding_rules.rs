//! The guide's rules, draft and routes, without UI. The rule cases are `setupModel.test.ts`.

#[path = "onboarding_support/mod.rs"]
mod onboarding_support;

use std::path::PathBuf;

use mahcode_app::model::api::Client;
use mahcode_app::model::onboarding::draft::{self, Draft, FolderKind, Made};
use mahcode_app::model::onboarding::rules::{
    ChoiceId, api_models, choices, default_choice, default_model_for, folder_slug,
};
use mahcode_app::model::onboarding::types::{
    CliEngine, Code, ConnectPhase, EngineStatus, Mark, NewBot, NewProject, Setup, SignIn,
};
use mahcode_app::model::onboarding::{api, worker};
use mahcode_app::model::source::Source;
use mahcode_app::model::types::Model;
use onboarding_support::{Daemon, FREE, models_json, setup_json};
use serde_json::json;

fn model(id: &str) -> Model {
    Model {
        id: id.to_owned(),
        name: id.to_owned(),
        ..Model::default()
    }
}

fn setup(claude: &str, agy: &str) -> Setup {
    serde_json::from_value(setup_json(claude, "not_found", agy)).unwrap()
}

fn models() -> Vec<Model> {
    [
        "claude-code/opus",
        "claude-code/sonnet",
        "antigravity/claude-opus-medium",
        "antigravity/gemini-helium-medium",
        FREE,
    ]
    .map(model)
    .to_vec()
}

#[test]
fn prefers_a_ready_engine_then_an_installed_one_then_the_free_models() {
    let pick =
        |claude, agy, models: &[Model]| default_choice(&choices(&setup(claude, agy), models));
    assert_eq!(
        pick("ready", "installed", &models()),
        Some(ChoiceId::ClaudeCode)
    );
    assert_eq!(
        pick("signed_out", "installed", &models()),
        Some(ChoiceId::Antigravity)
    );
    assert_eq!(
        pick("signed_out", "not_found", &models()),
        Some(ChoiceId::Free)
    );
    assert_eq!(pick("signed_out", "not_found", &[]), None);
}

#[test]
fn starts_each_engine_on_a_sensible_model() {
    let setup = setup("ready", "installed");
    let all = choices(&setup, &models());
    let pick = |id| default_model_for(all.iter().find(|c| c.id == id).unwrap(), &setup);
    assert_eq!(
        pick(ChoiceId::ClaudeCode).as_deref(),
        Some("claude-code/sonnet")
    );
    assert_eq!(
        pick(ChoiceId::Antigravity).as_deref(),
        Some("antigravity/gemini-helium-medium")
    );
    assert_eq!(pick(ChoiceId::Free).as_deref(), Some(FREE));
    assert_eq!(pick(ChoiceId::Codex), None);
}

#[test]
fn five_choices_and_the_login_command_of_the_daemon() {
    let mut payload = setup_json("signed_out", "not_found", "installed");
    let command = r#"& "C:\Users\My User\.local\bin\claude.exe" auth login"#;
    payload["engines"][0]["login_command"] = json!(command);
    let all = choices(&serde_json::from_value(payload).unwrap(), &models());
    assert_eq!(
        all.iter().map(|c| c.id.title()).collect::<Vec<_>>(),
        [
            "Claude Code",
            "Codex",
            "Antigravity",
            "Your API providers",
            "Free models"
        ]
    );
    assert_eq!(all[0].login_command.as_deref(), Some(command));
    assert_eq!(all[1].login_command, None);
    assert_eq!(all[3].status, EngineStatus::NotFound);
    assert!(!all[3].usable);
}

#[test]
fn own_providers_leave_out_engines_and_the_built_in_gateway() {
    let list = [
        "claude-code/opus",
        "codex/x",
        "agy/y",
        "kilo/z",
        "gateway/main",
    ]
    .map(model);
    assert_eq!(api_models(&list), vec![model("gateway/main")]);
}

#[test]
fn shows_the_folder_name_the_computer_will_use() {
    assert_eq!(folder_slug("  My Bot! "), "my-bot");
    assert_eq!(folder_slug("!!!"), "project");
    assert_eq!(folder_slug("Бот № 2"), "бот-2");
    assert_eq!(folder_slug(&"a".repeat(60)).len(), 40);
}

fn scratch(name: &str) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(name);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn the_draft_survives_a_restart_per_server_and_is_dropped_when_done() {
    let dir = scratch("onboarding-draft");
    let path = draft::path_in(&dir, "srv/1");
    let saved = Draft {
        step: 2,
        name: "Sam".to_owned(),
        choice: Some(ChoiceId::ClaudeCode),
        general: Some(None),
        folder: FolderKind::Existing,
        project: Some(Made {
            key: "new:sam".to_owned(),
            id: "p1".to_owned(),
        }),
        ..Draft::default()
    };
    draft::save(&path, Some(&saved));
    // Cleared (`null`) and untouched (absent) stay apart.
    assert_eq!(draft::load(&path), saved);
    assert_eq!(draft::load(&path).private, None);
    assert_eq!(
        draft::load(&draft::path_in(&dir, "other")),
        Draft::default()
    );
    draft::save(&path, None);
    assert_eq!(draft::load(&path), Draft::default());
    std::fs::write(&path, "not json").unwrap();
    assert_eq!(draft::load(&path), Draft::default());
}

#[test]
fn secrets_are_never_printed() {
    let sign_in = SignIn {
        url: "https://sign.example/abc".to_owned(),
        user_code: Some("INVENT-42".to_owned()),
        ..SignIn::default()
    };
    let printed = format!("{sign_in:?} {:?}", Code("pasted-secret".to_owned()));
    for secret in ["sign.example", "INVENT-42", "pasted-secret"] {
        assert!(!printed.contains(secret), "{printed}");
    }
    assert!(sign_in.safe());
    assert!(
        !SignIn {
            url: "http://x".to_owned(),
            ..sign_in
        }
        .safe()
    );
}

fn daemon() -> Daemon {
    Daemon::start(|seen| {
        let ok = |v: serde_json::Value| (200, v.to_string());
        match (seen.method.as_str(), seen.path.as_str()) {
            (_, "/api/onboarding") => ok(json!({"state": null, "show": true, "has_bots": false})),
            ("GET", "/api/onboarding/setup") => ok(setup_json("signed_out", "ready", "installed")),
            ("POST", "/api/onboarding/check-model") => {
                ok(json!({"ok": false, "error": "no answer"}))
            }
            ("POST", "/api/onboarding/project") => {
                ok(json!({"project": {"id": "p-7", "name": "x"}, "is_git": false}))
            }
            ("POST", "/api/projects/p-7/bots" | "/api/personal-bots") => {
                ok(json!({"id": "b1", "session_id": "s1", "name": "Sam"}))
            }
            ("POST", "/api/models/refresh") => ok(json!({"refreshed": true, "modelCount": 1})),
            ("GET", "/api/models") => ok(models_json(&[FREE])),
            ("GET", "/api/utility-models") => ok(json!({"general": null, "private": null})),
            ("GET", p) if p.starts_with("/api/onboarding/folders") => ok(json!({
                "path": "/home/dev", "parent": "/home", "git": false, "truncated": true,
                "folders": [{"name": "app", "path": "/home/dev/app", "git": true}],
            })),
            (_, p) if p.starts_with("/api/models/engines/codex/connect") => ok(json!({
                "engine": "codex", "phase": "signing_in", "message": "Waiting…",
                "sign_in": {"url": "https://sign.example/d", "user_code": "AB-12",
                            "accepts_code": true, "this_computer_only": false},
            })),
            (_, p) if p.starts_with("/api/models/engines/claude-code/connect") => (
                400,
                json!({"error": "bad_request", "message": "Not now."}).to_string(),
            ),
            _ => (404, String::new()),
        }
    })
}

#[test]
fn reads_every_reply() {
    let server = daemon();
    let source = Source::Daemon(Client::new(&server.url));
    let progress = api::progress(&source).unwrap();
    assert!(progress.show && !progress.has_bots && progress.state.is_none());
    let setup = api::setup(&source).unwrap();
    assert_eq!(setup.engines[0].status, EngineStatus::SignedOut);
    assert_eq!(setup.engines[2].status, EngineStatus::Installed);
    let check = api::check_model(&source, FREE).unwrap();
    assert!(!check.ok);
    assert_eq!(check.error.as_deref(), Some("no answer"));
    let listing = api::folders(&source, None).unwrap();
    assert!(listing.truncated && listing.folders[0].git);
    assert_eq!(listing.parent.as_deref(), Some("/home"));
    for view in [
        api::connect(&source, CliEngine::Codex).unwrap(),
        api::connect_status(&source, CliEngine::Codex).unwrap(),
        api::connect_code(&source, CliEngine::Codex, &Code("c".to_owned())).unwrap(),
    ] {
        assert_eq!(view.phase, ConnectPhase::SigningIn);
        assert_eq!(view.sign_in.unwrap().user_code.as_deref(), Some("AB-12"));
    }
    let refused = api::connect(&source, CliEngine::ClaudeCode).unwrap_err();
    assert_eq!(
        (refused.status, refused.message.as_str()),
        (400, "Not now.")
    );
    let facts = worker::execute(&source, worker::Command::Load { refresh: true });
    let Some(worker::Reply::Loaded { result, .. }) = facts else {
        panic!("no facts");
    };
    assert_eq!(result.unwrap().models[0].id, FREE);
    assert_eq!(server.calls("POST /api/models/refresh").len(), 1);
}

#[test]
fn sends_the_bodies_the_daemon_reads() {
    let server = daemon();
    let source = Source::Daemon(Client::new(&server.url));
    api::mark(&source, Mark::Skipped).unwrap();
    assert_eq!(
        server.calls("PUT /api/onboarding")[0].json(),
        json!({"state": "skipped"})
    );
    api::check_model(&source, "a/b").unwrap();
    assert_eq!(
        server.calls("POST /api/onboarding/check-model")[0].json(),
        json!({"model": "a/b"})
    );
    api::folders(&source, Some("/home/dev/a b")).unwrap();
    api::folders(&source, Some("")).unwrap();
    assert_eq!(
        server
            .calls("GET /api/onboarding/folders?path=%2Fhome%2Fdev%2Fa%20b")
            .len(),
        1
    );
    assert_eq!(server.calls("GET /api/onboarding/folders?path=").len(), 1);
    let project = NewProject {
        name: String::new(),
        path: Some("~/code/app".to_owned()),
    };
    assert_eq!(api::create_project(&source, &project).unwrap(), "p-7");
    assert_eq!(
        server.calls("POST /api/onboarding/project")[0].json(),
        json!({"name": "", "path": "~/code/app"})
    );
    let bot = NewBot {
        name: "Sam".to_owned(),
        icon: "avatar:200".to_owned(),
        color: "purple".to_owned(),
        model: Some("a/b".to_owned()),
        ..NewBot::default()
    };
    assert_eq!(
        api::create_bot(&source, Some("p-7"), &bot).unwrap().id,
        "b1"
    );
    api::create_bot(&source, None, &bot).unwrap();
    let want = json!({"name": "Sam", "icon": "avatar:200", "color": "purple", "model": "a/b"});
    assert_eq!(server.calls("POST /api/projects/p-7/bots")[0].json(), want);
    assert_eq!(server.calls("POST /api/personal-bots")[0].json(), want);
    api::connect_code(&source, CliEngine::Codex, &Code("xy#z".to_owned())).unwrap();
    assert_eq!(
        server.calls("POST /api/models/engines/codex/connect/code")[0].json(),
        json!({"code": "xy#z"})
    );
}

#[test]
fn an_older_daemon_answers_404_and_saved_responses_are_never_written() {
    let server = Daemon::start(|_| (404, String::new()));
    let source = Source::Daemon(Client::new(&server.url));
    assert_eq!(api::progress(&source).unwrap_err().status, 404);

    let dir = scratch("onboarding-fixtures");
    let fixtures = Source::Fixtures(dir.clone());
    assert!(api::progress(&fixtures).is_err());
    std::fs::write(dir.join("onboarding.json"), r#"{"show":true}"#).unwrap();
    assert!(api::progress(&fixtures).unwrap().show);
    assert!(api::create_project(&fixtures, &NewProject::default()).is_err());
    assert!(api::create_bot(&fixtures, None, &NewBot::default()).is_err());
    assert!(api::connect(&fixtures, CliEngine::Codex).is_err());
}
