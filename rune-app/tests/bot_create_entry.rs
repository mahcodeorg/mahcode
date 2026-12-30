//! Where bots are created from, the dialog's focus, and deleting one.

mod bot_create_support;

use bot_create_support::{Answer, WIDE, app, bot, daemon, settle};
use mahcode_app::model::overview::api::{Data, Want};
use mahcode_app::model::overview::types::Session;
use mahcode_app::model::overview::worker::Message;
use mahcode_app::model::settings::types::{Reply, StampedReply};
use mahcode_app::ui::sidebar::Tab;
use mahcode_app::ui::sidebar::bot_dialog::Mode;
use rune::Key;

fn mode(a: &bot_create_support::Harness) -> Mode {
    a.rt.state.sidebar.bot_dialog.as_ref().unwrap().mode.clone()
}

fn project(id: &str) -> Mode {
    Mode::Project {
        project_id: id.to_owned(),
    }
}

#[test]
fn every_project_has_its_own_add_button_with_or_without_bots() {
    let server = daemon(Answer::Create);
    let mut a = app(
        &server.url,
        WIDE,
        &["p1", "p2"],
        vec![bot("b1", "p1", false)],
    );
    a.click("add-bot:p2");
    assert_eq!(mode(&a), project("p2"));
    a.click("fork-cancel");
    a.click("add-bot:p1");
    assert_eq!(mode(&a), project("p1"));
}

#[test]
fn a_folded_bots_section_keeps_its_add_button() {
    let server = daemon(Answer::Create);
    let mut a = app(&server.url, WIDE, &["p1"], vec![bot("b1", "p1", false)]);
    a.rt.update(|st, _| st.toggle_sidebar_fold("bots:p1"));
    settle(&mut a.rt);
    a.click("add-bot:p1");
    assert_eq!(mode(&a), project("p1"));
}

#[test]
fn the_personal_header_button_is_only_on_the_personal_tab() {
    let server = daemon(Answer::Create);
    let mut a = app(&server.url, WIDE, &["p1"], vec![bot("h", "p1", true)]);
    assert!(!a.shown("new-personal-bot"));
    a.rt.update(|st, _| st.set_sidebar_tab(Tab::Personal));
    settle(&mut a.rt);
    a.click("new-personal-bot");
    assert_eq!(mode(&a), Mode::Personal);
}

#[test]
fn the_empty_bots_tab_creates_in_the_picked_project() {
    let server = daemon(Answer::Create);
    let mut a = app(&server.url, WIDE, &["p1", "p2"], vec![]);
    a.rt.update(|st, _| st.set_sidebar_tab(Tab::Bots));
    settle(&mut a.rt);
    a.click("bots-empty-project");
    a.click("bots-empty-project-opt-1");
    a.click("bots-empty-new");
    assert_eq!(mode(&a), project("p2"));
}

#[test]
fn without_a_project_the_empty_bots_tab_has_no_button() {
    let server = daemon(Answer::Create);
    let mut a = app(&server.url, WIDE, &[], vec![]);
    a.rt.update(|st, _| st.set_sidebar_tab(Tab::Bots));
    settle(&mut a.rt);
    assert!(!a.shown("bots-empty-new"));
    assert!(!a.shown("bots-empty-project"));
}

#[test]
fn the_name_has_focus_and_escape_gives_it_back_to_the_button() {
    let server = daemon(Answer::Create);
    let mut a = app(&server.url, WIDE, &["p1"], vec![]);
    a.rt.update(|_, tx| tx.focus("add-bot:p1", true));
    settle(&mut a.rt);
    a.press(Key::Enter);
    assert_eq!(a.rt.presented_focus_key(), Some("fork-name-input"));
    a.press(Key::Escape);
    assert!(!a.open());
    assert_eq!(a.rt.presented_focus_key(), Some("add-bot:p1"));
}

#[test]
fn deleting_the_open_bot_leaves_its_chat_and_closes_its_tab() {
    let server = daemon(Answer::Create);
    let bots = vec![bot("b1", "p1", false), bot("b2", "p1", false)];
    let mut a = app(&server.url, WIDE, &["p1"], bots);
    a.rt.update(|st, _| {
        let own = Session {
            id: "s-b1".to_owned(),
            ..Default::default()
        };
        st.apply_overview(Message::Fetched(
            Want::Sessions,
            Ok(Data::Sessions(vec![own])),
        ));
    });
    a.click("bot-b1");
    assert_eq!(a.rt.state.chat_id().as_deref(), Some("s-b1"));
    a.rt.update(|st, _| {
        let reply = Reply::BotDeleted {
            bot_id: "b1".to_owned(),
            result: Ok(()),
        };
        st.apply_preferences(StampedReply {
            generation: 0,
            reply,
        });
    });
    settle(&mut a.rt);
    assert!(!a.shown("bot-b1"));
    assert!(a.rt.state.overview.store.session("s-b1").is_none());
    assert_eq!(a.rt.state.selected_bot_id(), None);
    let layout = format!("{:?}", a.rt.state.layout);
    assert!(!layout.contains("s-b1"), "{layout}");
}
