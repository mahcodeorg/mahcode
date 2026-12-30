//! A rejected token while the guide is open: the sign-in notice's dialogs lie over the guide.

#[path = "onboarding_support/harness.rs"]
mod harness;
#[path = "onboarding_support/mod.rs"]
mod onboarding_support;

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use harness::{Harness, PHONE, WIDE, scratch};
use mahcode_app::model::api::Client;
use mahcode_app::model::auth::{AuthGate, AuthState};
use mahcode_app::model::onboarding::draft::{self, Draft};
use mahcode_app::model::servers::Token;
use mahcode_app::model::source::Source;
use mahcode_app::ui::servers::form::{CANCEL_KEY, FORM_KEY};
use onboarding_support::{Daemon, FREE, Seen, models_json, setup_json};
use rune::Key;
use serde_json::json;

fn rejected(name: &str, size: (f32, f32)) -> (Daemon, Harness) {
    let refuse = Arc::new(AtomicBool::new(false));
    let now = Arc::clone(&refuse);
    let server = Daemon::start(move |seen: &Seen| {
        if now.load(Ordering::SeqCst) {
            return (401, json!({"error": "unauthorized"}).to_string());
        }
        match (seen.method.as_str(), seen.path.as_str()) {
            (_, "/api/onboarding") => (200, json!({"show": true}).to_string()),
            ("GET", "/api/onboarding/setup") => (
                200,
                setup_json("not_found", "not_found", "not_found").to_string(),
            ),
            ("GET", "/api/models") => (200, models_json(&[FREE]).to_string()),
            ("GET", "/api/utility-models") => (200, json!({}).to_string()),
            ("GET", "/api/bots") => (200, "[]".to_owned()),
            _ => (404, String::new()),
        }
    });
    let path = scratch(name).join("setup.json");
    let kept = Draft {
        step: 2,
        name: "Alpha".to_owned(),
        ..Draft::default()
    };
    draft::save(&path, Some(&kept));
    let mut h = Harness::open(&server.url, path, size);

    // The real gate hears the daemon's 401.
    let gate = Arc::new(AuthGate::new());
    h.source = Source::Daemon(Client::with_token_and_gate(
        &server.url,
        Some(Token::new("invented")),
        Arc::clone(&gate),
    ));
    refuse.store(true, Ordering::SeqCst);
    h.click("setup-folder-existing");
    h.click("setup-browse");
    h.click("setup-folder-cancel");
    let auth = gate.state();
    assert_eq!(auth, AuthState::TokenRejected);
    h.rt.update(|state, _| state.auth = auth);
    h.serve();
    (server, h)
}

fn guide_is_untouched(h: &Harness) {
    assert!(h.rt.presented(FORM_KEY).is_none());
    assert!(h.rt.state.onboarding.open);
    assert_eq!(h.rt.state.onboarding.draft.name, "Alpha");
    assert!(h.shows("Step 3 of 3"), "{}", h.text());
}

#[test]
fn update_token_opens_over_the_guide_and_closes_alone() {
    for (name, size) in [("auth_wide", WIDE), ("auth_phone", PHONE)] {
        let (_server, mut h) = rejected(name, size);
        h.click("auth-update-token");
        assert!(h.rt.presented(FORM_KEY).is_some(), "{}", h.text());
        h.click(CANCEL_KEY);
        guide_is_untouched(&h);

        h.click("auth-update-token");
        h.press(Key::Escape);
        guide_is_untouched(&h);

        // A press beside the dialog closes it and reaches nothing under it.
        h.click("auth-update-token");
        h.rt.pointer_move(4.0, 4.0);
        h.rt.pointer_down(4.0, 4.0);
        h.rt.pointer_up(4.0, 4.0);
        h.serve();
        guide_is_untouched(&h);
    }
}
