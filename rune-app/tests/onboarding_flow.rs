//! The guide's frame and step 1, through clicks and keys against a fixture daemon.

#[path = "onboarding_support/harness.rs"]
mod harness;
#[path = "onboarding_support/mod.rs"]
mod onboarding_support;

use std::sync::{Arc, Mutex};

use harness::{Harness, PHONE, WIDE, scratch};
use mahcode_app::model::onboarding::draft;
use mahcode_app::model::onboarding::rules::ChoiceId;
use onboarding_support::{Daemon, FREE, Seen, models_json, setup_json};
use rune::Key;
use serde_json::{Value, json};

const MODELS: [&str; 4] = [
    "claude-code/opus",
    "claude-code/sonnet",
    "gateway/main",
    FREE,
];

/// What the fixture daemon answers; a test changes it as it goes.
#[derive(Clone)]
struct Facts {
    progress: Value,
    setup: Value,
    models: Value,
    /// Answers of the connect job, the last one repeats.
    connect: Vec<Value>,
}

fn facts() -> Facts {
    Facts {
        progress: json!({"state": null, "show": true, "has_bots": false}),
        setup: setup_json("ready", "signed_out", "not_found"),
        models: models_json(&MODELS),
        connect: Vec::new(),
    }
}

fn daemon(facts: Facts) -> (Daemon, Arc<Mutex<Facts>>) {
    let shared = Arc::new(Mutex::new(facts));
    let read = Arc::clone(&shared);
    let server = Daemon::start(move |seen: &Seen| {
        let mut f = read.lock().unwrap();
        let ok = |v: &Value| (200, v.to_string());
        match (seen.method.as_str(), seen.path.as_str()) {
            (_, "/api/onboarding") if f.progress.is_null() => (404, String::new()),
            (_, "/api/onboarding") => ok(&f.progress),
            ("GET", "/api/onboarding/setup") => ok(&f.setup),
            ("GET", "/api/models") => ok(&f.models),
            ("POST", "/api/models/refresh") => ok(&json!({"refreshed": true})),
            ("GET", "/api/utility-models") => ok(&json!({"general": null, "private": null})),
            ("GET", "/api/bots") => (200, "[]".to_owned()),
            (_, p) if p.starts_with("/api/models/engines/") => {
                if f.connect.is_empty() {
                    return (400, json!({"message": "The installer failed."}).to_string());
                }
                let answer = if f.connect.len() > 1 {
                    f.connect.remove(0)
                } else {
                    f.connect[0].clone()
                };
                ok(&answer)
            }
            _ => (404, String::new()),
        }
    });
    (server, shared)
}

fn open(name: &str, facts: Facts) -> (Daemon, Arc<Mutex<Facts>>, Harness) {
    let (server, shared) = daemon(facts);
    let draft = scratch(name).join("setup.json");
    let h = Harness::open(&server.url, draft, WIDE);
    (server, shared, h)
}

fn job(phase: &str, message: &str, sign_in: Value) -> Value {
    json!({"engine": "codex", "phase": phase, "message": message, "sign_in": sign_in})
}

fn sign_in(url: &str) -> Value {
    json!({"url": url, "user_code": "INVE-NTED", "accepts_code": true, "this_computer_only": true})
}

fn marks(server: &Daemon) -> Vec<Value> {
    server
        .calls("PUT /api/onboarding")
        .iter()
        .map(Seen::json)
        .collect()
}

#[test]
fn the_daemon_decides_whether_it_opens() {
    let (server, _, h) = open("onboarding-opens", facts());
    assert!(h.rt.state.onboarding.open);
    assert!(h.rt.presented("setup-view").is_some());
    for words in [
        "Step 1 of 3",
        "Skip",
        "Your AI",
        "Claude Code",
        "Codex",
        "Antigravity",
        "Your API providers",
        "Free models",
        "Ready",
        "Not signed in",
        "Not installed",
    ] {
        assert!(h.shows(words), "{words}: {}", h.text());
    }
    assert_eq!(marks(&server), [json!({"state": "started"})]);
    // The normal view is not there at all.
    assert!(h.rt.presented("sidebar-column").is_none());

    let shown = json!({"state": "completed", "show": false, "has_bots": false});
    let (server, _, h) = open(
        "onboarding-closed",
        Facts {
            progress: shown,
            ..facts()
        },
    );
    assert!(!h.rt.state.onboarding.open && h.rt.state.onboarding.supported);
    assert!(marks(&server).is_empty());
    assert!(server.calls("GET /api/onboarding/setup").is_empty());

    let (server, _, mut h) = open(
        "onboarding-old",
        Facts {
            progress: Value::Null,
            ..facts()
        },
    );
    h.rt.update(|s, _| s.retry());
    h.serve();
    assert!(!h.rt.state.onboarding.open && !h.rt.state.onboarding.supported);
    assert_eq!(server.calls("GET /api/onboarding").len(), 1, "asked once");
}

#[test]
fn skip_says_so_drops_the_draft_and_closes() {
    let (server, _, mut h) = open("onboarding-skip", facts());
    h.click("setup-choice-free");
    assert!(h.draft.exists());
    h.click("setup-skip");
    assert!(!h.rt.state.onboarding.open);
    assert!(!h.draft.exists());
    assert_eq!(marks(&server).last(), Some(&json!({"state": "skipped"})));
}

#[test]
fn a_choice_brings_its_model_and_the_draft_survives_a_restart() {
    let (server, _, mut h) = open("onboarding-choice", facts());
    let o = &h.rt.state.onboarding;
    assert_eq!(o.choice().unwrap().id, ChoiceId::ClaudeCode);
    assert_eq!(o.model().as_deref(), Some("claude-code/sonnet"));
    // Codex is signed out: its card cannot be picked.
    h.click("setup-choice-codex");
    assert_eq!(
        h.rt.state.onboarding.choice().unwrap().id,
        ChoiceId::ClaudeCode
    );
    h.click("setup-choice-api");
    assert_eq!(
        h.rt.state.onboarding.model().as_deref(),
        Some("gateway/main")
    );
    h.click("setup-choice-claude-code");
    h.click("setup-model");
    assert!(h.rt.state.onboarding.picker.open);
    h.type_text("opus");
    h.press(Key::Enter);
    assert_eq!(
        h.rt.state.onboarding.model().as_deref(),
        Some("claude-code/opus")
    );
    h.click("setup-continue");
    assert!(h.shows("Step 2 of 3"));

    let h = Harness::open(&server.url, h.draft, PHONE);
    let kept = draft::load(&h.draft);
    assert_eq!(kept.step, 1);
    assert_eq!(kept.model.as_deref(), Some("claude-code/opus"));
    assert!(h.shows("Step 2 of 3"));
}

#[test]
fn check_again_discovers_anew_and_an_engine_without_models_is_looked_at_again() {
    let empty = Facts {
        setup: setup_json("installed", "not_found", "not_found"),
        models: models_json(&[FREE]),
        ..facts()
    };
    let (server, shared, mut h) = open("onboarding-relook", empty);
    assert!(h.shows("Looking for its models…"));
    let reads = || server.calls("GET /api/onboarding/setup").len();
    assert_eq!(reads(), 1);
    h.wait(3.0);
    assert_eq!(reads(), 1);
    h.wait(1.1);
    assert_eq!(reads(), 2);
    for _ in 0..12 {
        h.wait(4.1);
    }
    assert_eq!(reads(), 9, "eight looks and no more");
    assert!(h.shows("No models were listed. Check again in a moment."));
    assert!(!h.rt.animating(), "{:?}", h.rt.animating_reasons());
    assert!(h.rt.wake_deadline().is_none());

    shared.lock().unwrap().models = models_json(&MODELS);
    h.click("setup-check-again");
    assert_eq!(server.calls("POST /api/models/refresh").len(), 1);
    // A ready provider of one's own beats an engine that is only installed.
    assert_eq!(h.rt.state.onboarding.choice().unwrap().id, ChoiceId::Api);
    assert!(
        h.shows("1 model set up. Keys aren’t tested here."),
        "{}",
        h.text()
    );
}

#[test]
fn connect_shows_the_link_and_code_sends_the_pasted_code_and_picks_the_engine() {
    let url = "https://sign.example/device";
    let waiting = job("signing_in", "Waiting for you to sign in…", sign_in(url));
    let start = Facts {
        connect: vec![job("installing", "Installing Codex…", Value::Null), waiting],
        ..facts()
    };
    let (server, shared, mut h) = open("onboarding-connect", start);
    h.click("setup-connect-codex");
    assert_eq!(
        server.calls("POST /api/models/engines/codex/connect").len(),
        1
    );
    assert!(h.shows("Installing Codex…") && h.shows("Connecting…"));
    let polls = || server.calls("GET /api/models/engines/codex/connect").len();
    h.wait(0.4);
    assert_eq!(polls(), 0);
    h.wait(0.8);
    assert_eq!(polls(), 1);
    for words in [
        "Open sign-in page",
        "Copy link",
        "Enter this one-time code there:",
        "INVE-NTED",
        "This link only works in a browser on the computer running mahcode.",
        "After signing in, paste the code the page shows:",
    ] {
        assert!(h.shows(words), "{words}: {}", h.text());
    }
    h.click("setup-copy-code");
    assert!(h.shows("Copied"));
    h.wait(1.6);
    assert!(!h.shows("Copied"));
    h.click("setup-open-link");
    let opened = h.rt.take_url_requests();
    assert_eq!(opened.len(), 1, "{opened:?}");

    h.click("setup-code");
    h.type_text("pasted-code");
    h.press(Key::Enter);
    let sent = server.calls("POST /api/models/engines/codex/connect/code");
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0].json(), json!({"code": "pasted-code"}));
    // Enter sent the code and nothing else.
    assert_eq!(h.rt.state.onboarding.draft.step, 0);
    assert!(!std::fs::read_to_string(&h.draft).is_ok_and(|d| d.contains("pasted-code")));

    {
        let mut f = shared.lock().unwrap();
        f.connect = vec![job("connected", "", Value::Null)];
        f.setup = setup_json("ready", "ready", "not_found");
        f.models = models_json(&["claude-code/sonnet", "codex/invented"]);
    }
    h.wait(1.6);
    assert_eq!(server.calls("POST /api/models/refresh").len(), 1);
    assert_eq!(h.rt.state.onboarding.choice().unwrap().id, ChoiceId::Codex);
    let after = polls();
    h.wait(5.0);
    assert_eq!(polls(), after, "polling stops when connected");
}

#[test]
fn only_https_links_are_shown_and_a_failure_says_why() {
    let plain = job("signing_in", "Waiting…", sign_in("http://sign.example"));
    let start = Facts {
        connect: vec![plain],
        ..facts()
    };
    let (_, shared, mut h) = open("onboarding-http", start);
    h.click("setup-connect-codex");
    assert!(!h.shows("Open sign-in page") && !h.shows("INVE-NTED"));

    shared.lock().unwrap().connect.clear();
    h.wait(1.6);
    assert!(h.shows("Lost connection while signing in."));
    h.click("setup-connect-codex");
    assert!(h.shows("The installer failed."));
}

#[test]
fn a_closed_guide_and_another_server_take_no_late_answers() {
    let running = job("signing_in", "Waiting…", sign_in("https://sign.example/a"));
    let start = Facts {
        connect: vec![running],
        ..facts()
    };
    let (server, _, mut h) = open("onboarding-late", start);
    h.click("setup-connect-codex");
    let polls = || server.calls("GET /api/models/engines/codex/connect").len();
    h.wait(1.6);
    assert_eq!(polls(), 1);
    h.click("setup-skip");
    h.wait(5.0);
    assert_eq!(polls(), 1, "closing stops the poll");

    let (server, _, mut h) = open(
        "onboarding-switch",
        Facts {
            connect: vec![job(
                "signing_in",
                "Waiting…",
                sign_in("https://sign.example/b"),
            )],
            ..facts()
        },
    );
    // Connect is asked for, and the server changes before the answer is in.
    h.settle();
    h.rt.click("setup-connect-codex");
    h.settle();
    let old = h.asked.try_recv().expect("connect asked");
    h.rt.update(|s, _| {
        s.switch_server_anyway("two");
    });
    assert!(!h.rt.state.onboarding.open);
    let reply = mahcode_app::model::onboarding::worker::execute(&h.source, old.command).unwrap();
    h.rt.update(|s, _| {
        s.apply_onboarding(mahcode_app::model::onboarding::worker::Answered {
            epoch: old.epoch,
            reply,
        });
    });
    h.wait(5.0);
    assert!(h.rt.state.onboarding.jobs.is_empty() && !h.rt.state.onboarding.open);
    assert!(
        server
            .calls("GET /api/models/engines/codex/connect")
            .is_empty()
    );
}

#[test]
fn a_reconnect_reads_again_what_the_guide_could_not() {
    let broken = Facts {
        setup: json!("not a setup"),
        ..facts()
    };
    let (_, shared, mut h) = open("flow_reconnect", broken);
    assert!(h.shows("Couldn’t reach mahcode."), "{}", h.text());
    shared.lock().unwrap().setup = facts().setup;
    h.rt.update(|state, _| state.retry());
    h.serve();
    assert!(!h.shows("Couldn’t reach mahcode."), "{}", h.text());
    assert!(h.rt.presented("setup-choice-claude-code").is_some());
}
