//! Step 2: the utility models, against a fixture daemon.

#[path = "onboarding_support/harness.rs"]
mod harness;
#[path = "onboarding_support/mod.rs"]
mod onboarding_support;

use std::sync::{Arc, Mutex};

use harness::{Harness, PHONE, WIDE, scratch};
use mahcode_app::model::onboarding::draft::{self, Draft};
use mahcode_app::ui::onboarding::Check;
use onboarding_support::{Daemon, FREE, Seen, models_json, setup_json};
use serde_json::{Value, json};

const ROUTER: &str = "kilo/kilo-auto/free";

#[derive(Default)]
struct Answers {
    saved_general: Value,
    saved_private: Value,
    failing: bool,
    refuse_save: bool,
}

fn open(name: &str, models: &[&str], answers: Answers, draft: Draft) -> (Daemon, Harness) {
    open_sized(name, models, answers, draft, WIDE)
}

fn open_sized(
    name: &str,
    models: &[&str],
    answers: Answers,
    draft: Draft,
    size: (f32, f32),
) -> (Daemon, Harness) {
    let models = models_json(models);
    let free = if models.to_string().contains(ROUTER) {
        ROUTER
    } else {
        FREE
    };
    let answers = Arc::new(Mutex::new(answers));
    let server = Daemon::start(move |seen: &Seen| {
        let a = answers.lock().unwrap();
        let ok = |v: &Value| (200, v.to_string());
        match (seen.method.as_str(), seen.path.as_str()) {
            (_, "/api/onboarding") => ok(&json!({"show": true})),
            ("GET", "/api/onboarding/setup") => {
                let mut setup = setup_json("not_found", "not_found", "not_found");
                setup["default_model"] = json!("gateway/main");
                setup["free_models"] = json!([free]);
                ok(&setup)
            }
            ("GET", "/api/models") => ok(&models),
            ("GET", "/api/utility-models") => ok(&json!({
                "general": a.saved_general, "private": a.saved_private,
                "general_off": false, "free_models": [free],
            })),
            ("PUT", "/api/utility-models") if a.refuse_save => (
                400,
                json!({"message": "model is not configured"}).to_string(),
            ),
            ("PUT", "/api/utility-models") => ok(&json!({"general": "gateway/main"})),
            ("POST", "/api/onboarding/check-model") => ok(&json!({"ok": !a.failing})),
            ("GET", "/api/bots") => (200, "[]".to_owned()),
            _ => (404, String::new()),
        }
    });
    let path = scratch(name).join("setup.json");
    draft::save(&path, Some(&draft));
    let h = Harness::open(&server.url, path, size);
    (server, h)
}

fn at_step_2() -> Draft {
    Draft {
        step: 1,
        ..Draft::default()
    }
}

fn put(server: &Daemon) -> Value {
    server.calls("PUT /api/utility-models")[0].json()
}

fn checks(server: &Daemon) -> Vec<String> {
    server
        .calls("POST /api/onboarding/check-model")
        .iter()
        .map(|s| s.json()["model"].as_str().unwrap_or_default().to_owned())
        .collect()
}

#[test]
fn says_what_it_is_and_why_before_the_two_cards() {
    let (_, h) = open(
        "onboarding-utility-words",
        &[FREE, "gateway/main"],
        Answers::default(),
        at_step_2(),
    );
    let text = h.text();
    let at = |words: &str| {
        text.find(words)
            .unwrap_or_else(|| panic!("no {words}: {text}"))
    };
    let order = [
        "A utility model is a second model",
        "Why it matters",
        "A weak model can lose or garble details",
        "Everyday background work.",
        "For sensitive text. Never uses General.",
        "Use the same model for both",
    ];
    let places: Vec<usize> = order.iter().map(|words| at(words)).collect();
    assert!(places.is_sorted(), "{places:?}");
    for words in [
        "Utility models",
        "Step 2 of 3",
        "Suggested",
        "Coding",
        "Client work",
        "Private work waits: no shortening and no notes until you choose.",
        "Decide later",
        "Back",
    ] {
        assert!(h.shows(words), "{words}");
    }
    // A free model stands in the General card until one is saved, with its provider's links.
    assert!(h.shows("Text is sent to Kilo and on to NVIDIA."));
    assert!(h.shows("What Kilo says") && h.shows("NVIDIA’s trial terms"));
    assert!(!h.shows("Claude Code, Codex and Antigravity can’t do this job"));
}

#[test]
fn says_so_when_no_provider_of_ones_own_can_do_the_job() {
    let (_, h) = open(
        "onboarding-utility-none",
        &[FREE, "claude-code/sonnet"],
        Answers::default(),
        at_step_2(),
    );
    assert!(h.shows("Claude Code, Codex and Antigravity can’t do this job"));
}

#[test]
fn asks_each_shown_model_once_and_again_after_check_again() {
    let answers = Answers {
        failing: true,
        ..Answers::default()
    };
    let (server, mut h) = open(
        "onboarding-utility-check",
        &[FREE, "gateway/main"],
        answers,
        at_step_2(),
    );
    assert_eq!(checks(&server), [FREE]);
    assert_eq!(h.rt.state.onboarding.checks[FREE], Check::Failed);
    assert!(h.shows("It didn’t answer just now."));
    h.click("setup-back");
    h.click("setup-continue");
    assert_eq!(checks(&server).len(), 1, "asked once");
    h.click("setup-back");
    h.click("setup-check-again");
    h.click("setup-continue");
    assert_eq!(checks(&server).len(), 2);
}

#[test]
fn private_takes_a_pick_the_same_model_and_the_personal_default_then_saves() {
    let (server, mut h) = open(
        "onboarding-utility-save",
        &[FREE, "gateway/main", "gateway/other"],
        Answers::default(),
        at_step_2(),
    );
    assert!(!h.shows("New personal bots use Private"));
    h.click("setup-utility-private-btn");
    h.type_text("other");
    h.press(rune::Key::Enter);
    assert_eq!(
        h.rt.state.onboarding.private().as_deref(),
        Some("gateway/other")
    );
    assert!(h.shows("It answered just now."));
    assert!(h.shows("New personal bots use Private"));
    h.click("setup-utility-general-chip-0");
    assert_eq!(
        h.rt.state.onboarding.general().as_deref(),
        Some("gateway/main")
    );
    h.click("setup-same");
    assert_eq!(
        h.rt.state.onboarding.private().as_deref(),
        Some("gateway/main")
    );
    h.click("setup-same");
    h.click("setup-personal-private");
    h.click("setup-continue");
    assert_eq!(
        put(&server),
        json!({"general": "gateway/main", "private": "gateway/other", "new_personal_bots": "general"})
    );
    assert!(h.shows("Step 3 of 3"));
}

#[test]
fn a_recording_model_never_goes_to_private() {
    let answers = Answers {
        saved_private: json!(ROUTER),
        ..Answers::default()
    };
    let draft = Draft {
        same: true,
        ..at_step_2()
    };
    let (server, mut h) = open(
        "onboarding-utility-router",
        &[ROUTER, "gateway/main"],
        answers,
        draft,
    );
    assert_eq!(h.rt.state.onboarding.general().as_deref(), Some(ROUTER));
    assert_eq!(h.rt.state.onboarding.private(), None);
    assert!(h.shows("Not possible with a free model that records what it is sent."));
    h.click("setup-same");
    assert!(h.rt.state.onboarding.draft.same, "the box is off limits");
    h.click("setup-continue");
    assert_eq!(
        put(&server),
        json!({"general": ROUTER, "private": null, "new_personal_bots": "general"})
    );
}

#[test]
fn a_refused_save_stays_and_decide_later_saves_nothing() {
    let answers = Answers {
        refuse_save: true,
        ..Answers::default()
    };
    let (server, mut h) = open_sized(
        "onboarding-utility-later",
        &[FREE, "gateway/main"],
        answers,
        at_step_2(),
        PHONE,
    );
    h.rt.update(|s, _| s.setup_save_utility());
    h.serve();
    assert!(h.shows("Could not save that choice. model is not configured."));
    assert!(h.shows("Step 2 of 3"));
    h.rt.update(|s, _| s.setup_later());
    h.serve();
    assert!(h.shows("Step 3 of 3"));
    assert_eq!(server.calls("PUT /api/utility-models").len(), 1);
}

#[test]
fn the_two_cards_are_equally_tall_side_by_side() {
    let picked = Answers {
        saved_general: json!("gateway/main"),
        ..Answers::default()
    };
    let (_, h) = open("u_tall", &["gateway/main", ROUTER], picked, at_step_2());
    let height = |side: &str| {
        let key = format!("setup-utility-panel-{side}");
        h.rt.presented(&key).expect("panel").0[3]
    };
    assert_eq!(height("general"), height("private"), "{}", h.text());
}
