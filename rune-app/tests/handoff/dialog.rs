//! The preselection rules (`handoffPreset.test.ts`, `HandoffSheet.test.tsx`).

use mahcode_app::model::handoff::{HandoffPreference, PresetSection, handoff_preset};
use mahcode_app::ui::Reply;

use super::support::*;

fn pref(section: Option<&str>, model: Option<&str>) -> HandoffPreference {
    HandoffPreference {
        model: model.map(str::to_owned),
        section: section.map(str::to_owned),
    }
}

fn selected(desk: &Desk) -> Option<String> {
    desk.state.handoff.dialog.as_ref().unwrap().selected.clone()
}

#[test]
fn the_private_model_wins_over_a_remembered_one() {
    let got = handoff_preset(
        Ok(&pref(Some("private"), Some("a/private"))),
        |_| true,
        false,
        true,
    );
    assert_eq!(got.section, PresetSection::Private);
    assert_eq!(got.private_model.as_deref(), Some("a/private"));
    assert_eq!(got.select, Some(Some("a/private".into())));
    let none = handoff_preset(Ok(&pref(Some("private"), None)), |_| true, false, true);
    assert_eq!(none.select, Some(None));
}

#[test]
fn a_model_picked_by_hand_is_never_replaced() {
    let private = handoff_preset(
        Ok(&pref(Some("private"), Some("a/private"))),
        |_| true,
        true,
        true,
    );
    assert_eq!(private.select, None);
    assert_eq!(handoff_preset(Err(()), |_| true, true, true).select, None);
}

#[test]
fn an_unknown_section_clears_the_preselection() {
    let got = handoff_preset(Err(()), |_| true, false, true);
    assert_eq!(got.section, PresetSection::Unknown);
    assert_eq!(got.select, Some(None));
}

#[test]
fn a_general_chat_keeps_a_remembered_model() {
    let general = pref(None, Some("a/general"));
    assert_eq!(
        handoff_preset(Ok(&general), |_| true, false, true).select,
        None
    );
    assert_eq!(
        handoff_preset(Ok(&general), |_| true, false, false).select,
        Some(Some("a/general".into()))
    );
}

#[test]
fn command_line_agents_are_left_out_and_the_first_native_model_stands_in() {
    let mut desk = desk();
    // The bot's own model is a command-line agent.
    desk.state.open_handoff();
    let dialog = desk.state.handoff.dialog.as_ref().unwrap();
    assert!(dialog.models.iter().all(|m| m.id != CLI));
    assert_eq!(dialog.selected.as_deref(), Some(NATIVE));
    assert!(!dialog.override_current);
}

#[test]
fn the_remembered_model_is_preselected() {
    let mut desk = desk();
    desk.state.app_prefs.handoff_model = Some(OTHER.into());
    desk.state.open_handoff();
    assert_eq!(selected(&desk).as_deref(), Some(OTHER));
}

#[test]
fn nothing_is_confirmed_before_the_daemon_has_answered() {
    let mut desk = desk();
    desk.state.open_handoff();
    desk.state.confirm_handoff();
    assert!(desk.commands.try_recv().is_err());
    assert!(desk.state.handoff.dialog.is_some());
}

#[test]
fn a_private_chat_neither_keeps_nor_writes_the_remembered_model() {
    let mut desk = desk();
    desk.state.app_prefs.handoff_model = Some(OTHER.into());
    desk.state.open_handoff();
    let asked = ticket(&desk.requests);
    preference(&mut desk.state, asked, Some(NATIVE), Some("private"));
    assert_eq!(selected(&desk).as_deref(), Some(NATIVE));
    desk.state.confirm_handoff();
    assert_eq!(desk.state.app_prefs.handoff_model.as_deref(), Some(OTHER));
}

#[test]
fn a_failed_check_clears_the_model_and_its_choice_is_not_remembered() {
    let mut desk = desk();
    desk.state.open_handoff();
    let asked = ticket(&desk.requests);
    desk.state.apply(Reply::HandoffModel {
        ticket: asked,
        result: Err("no".into()),
    });
    assert_eq!(selected(&desk), None);
    desk.state.confirm_handoff();
    assert!(
        desk.commands.try_recv().is_err(),
        "nothing to send without a model"
    );
    desk.state.pick_handoff_model(OTHER.into());
    desk.state.confirm_handoff();
    assert!(desk.commands.try_recv().is_ok());
    assert_eq!(desk.state.app_prefs.handoff_model, None);
}

#[test]
fn a_late_answer_keeps_the_pick_and_an_older_dialogs_answer_is_dropped() {
    let mut desk = desk();
    desk.state.open_handoff();
    let first = ticket(&desk.requests);
    desk.state.close_handoff_dialog();
    desk.state.open_handoff();
    let second = ticket(&desk.requests);
    preference(&mut desk.state, first, Some(OTHER), Some("private"));
    let dialog = desk.state.handoff.dialog.as_ref().unwrap();
    assert_eq!(dialog.section, None);
    desk.state.pick_handoff_model(OTHER.into());
    preference(&mut desk.state, second, Some(NATIVE), Some("private"));
    assert_eq!(selected(&desk).as_deref(), Some(OTHER));
}

#[test]
fn the_dialog_says_what_the_webs_says() {
    let mut screen = Screen::new((1200.0, 800.0));
    screen.command();
    assert!(screen.shows("handoff"));
    let words = screen.words();
    for expected in [
        "Handoff session",
        "Choose a model to summarize this session and create a new session in the same project.",
        "Handoff model",
        "Override current session instead of creating a new one",
    ] {
        assert!(words.contains(expected), "{expected} in {words}");
    }
    let asked = ticket(&screen.requests);
    screen.update(|s| {
        s.apply(Reply::HandoffModel {
            ticket: asked,
            result: Err("no".into()),
        })
    });
    assert!(screen.words().contains(
        "Could not check which utility model this chat uses. Pick the model for this handoff."
    ));
}

#[test]
fn a_private_section_without_a_model_links_to_the_settings() {
    let mut screen = Screen::new((390.0, 844.0));
    screen.command();
    let asked = ticket(&screen.requests);
    screen.update(|s| preference(s, asked, None, Some("private")));
    let words = screen.words();
    assert!(
        words.contains("uses the Private utility model. None is chosen."),
        "{words}"
    );
    screen.click("handoff-settings");
    assert!(screen.rt.state.handoff.dialog.is_none());
    assert!(screen.rt.state.app_settings.open);
}

#[test]
fn no_native_models_says_so() {
    let mut screen = Screen::new((1200.0, 800.0));
    screen.update(|s| {
        s.apply(Reply::Models(Ok(vec![mahcode_app::model::types::Model {
            id: CLI.into(),
            name: CLI.into(),
            ..Default::default()
        }])));
    });
    screen.command();
    assert!(
        screen
            .words()
            .contains("No native LLM models available for handoff summarization.")
    );
}

#[test]
fn the_dialog_picks_a_model_from_the_native_list() {
    let mut screen = Screen::new((1200.0, 800.0));
    screen.command();
    screen.click("handoff-model");
    assert!(screen.rt.state.handoff.picker.open);
    assert!(!screen.words().contains(CLI));
}
