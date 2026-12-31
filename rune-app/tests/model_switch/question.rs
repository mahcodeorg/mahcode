//! The question (`MigrationBanner.test.tsx`).

use mahcode_app::model::app_prefs::SettingsSection;
use mahcode_app::model::types::SwitchPreview;
use rune::Key;

use super::support::*;

#[test]
fn it_offers_two_choices_with_the_summary_preselected_focused_and_sent_by_return() {
    let mut s = Screen::new((1200.0, 800.0));
    s.ask(question());
    let words = s.words();
    for wanted in [
        "Switch to Comet",
        "This chat is long. What should the new model get?",
        "Summarize",
        "Recommended",
        "Sends the newest 180 of 420 messages. 240 older messages are left out.",
        "Cancel",
        "Send",
    ] {
        assert!(words.contains(wanted), "{wanted:?} in {words}");
    }
    assert!(!words.contains("lantern/comet"), "{words}");
    assert!(!words.contains("Open Settings"), "{words}");
    assert_eq!(s.focused(), "switch-0");
    let (left, right) = (
        s.rt.presented("switch-0").unwrap().0,
        s.rt.presented("switch-1").unwrap().0,
    );
    assert!(
        (left[1] - right[1]).abs() < 1.0,
        "side by side: {left:?} {right:?}"
    );
    s.key(Key::Enter);
    assert_eq!(s.strategies(), ["summarize"]);
}

#[test]
fn the_arrows_change_the_choice() {
    let mut s = Screen::new((1200.0, 800.0));
    let mut whole = question();
    (whole.omitted, whole.carried) = (0, 420);
    s.ask(whole);
    assert!(s.words().contains("Sends the whole conversation."));
    s.key(Key::Down);
    assert_eq!(s.focused(), "switch-1");
    s.key(Key::Up);
    assert_eq!(s.focused(), "switch-0");
    s.key(Key::Right);
    s.key(Key::Enter);
    assert_eq!(s.strategies(), ["as_is"]);
}

#[test]
fn escape_closes_it_alone_and_gives_the_keyboard_back_to_the_message_box() {
    let mut s = Screen::new((1200.0, 800.0));
    s.ask(question());
    s.key(Key::Escape);
    assert!(!s.shows("switch"));
    assert_eq!(s.rt.state.draft.text, TEXT);
    assert_eq!(s.focused(), "draft");
    assert_eq!(s.rt.state.chat_id().as_deref(), Some("s1"));
    assert!(s.sent.lock().unwrap().is_empty());
}

#[test]
fn return_on_cancel_cancels_instead_of_sending() {
    let mut s = Screen::new((1200.0, 800.0));
    s.ask(question());
    s.update(|_| {});
    s.click("switch-cancel");
    assert_eq!(s.rt.state.draft.text, TEXT);
    assert!(s.strategies().is_empty());
}

#[test]
fn without_a_utility_model_it_says_so_and_leads_to_the_setting() {
    let mut s = Screen::new((390.0, 844.0));
    s.ask(SwitchPreview {
        summary_available: false,
        ..question()
    });
    let words = s.words();
    for wanted in [
        "A short summary of earlier messages, plus the latest ones. Takes a moment.",
        "Choose a utility model first to get a summary.",
        "Open Settings",
    ] {
        assert!(words.contains(wanted), "{wanted:?} in {words}");
    }
    assert!(!words.contains("Recommended"), "{words}");
    assert_eq!(s.focused(), "switch-1");
    s.key(Key::Up);
    assert_eq!(s.focused(), "switch-1", "the summary is not there to pick");
    let [_, _, _, height] = s.rt.presented("switch-cancel").unwrap().0;
    assert!(height >= 44.0, "a finger's size: {height}");
    s.click("switch-hint");
    assert!(s.rt.state.app_settings.open);
    assert_eq!(s.rt.state.app_settings.section, SettingsSection::Utility);
    s.update(|state| assert!(state.chats["s1"].switch.is_some()));
}

#[test]
fn while_the_choice_is_saved_nothing_can_be_changed_and_an_error_comes_back() {
    let mut s = Screen::new((1200.0, 800.0));
    s.ask(question());
    s.click("switch-confirm");
    assert!(s.words().contains("Sending…"));
    assert!(s.shows("switch-cancel"), "Cancel stays where it was");
    s.click("switch-cancel");
    s.key(Key::Escape);
    s.update(|state| assert!(state.chats["s1"].switch.as_ref().unwrap().submitting));
    s.update(|state| saved(state, Err("The model is not available".into())));
    assert!(s.words().contains("The model is not available"));
    assert_eq!(s.focused(), "switch-0");
    s.key(Key::Escape);
    assert_eq!(s.rt.state.draft.text, TEXT);
}

#[test]
fn a_saved_choice_sends_and_gives_the_keyboard_back() {
    let mut s = Screen::new((1200.0, 800.0));
    s.ask(question());
    s.click("switch-confirm");
    s.update(|state| saved(state, Ok(())));
    assert!(!s.shows("switch"));
    assert_eq!(s.focused(), "draft");
    assert_eq!(s.sent.lock().unwrap().len(), 1);
}

#[test]
fn only_the_id_is_cut_from_the_models_name() {
    let mut s = Screen::new((1200.0, 800.0));
    let mut preview = question();
    preview.model_label = "GPT (fast) (openai/x)".into();
    s.ask(preview);
    let words = s.words();
    assert!(words.contains("Switch to GPT (fast)"), "{words}");
    assert!(!words.contains("openai/x"), "{words}");
}
