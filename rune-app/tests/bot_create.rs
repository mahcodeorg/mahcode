//! Creating bots: what is sent, and what becomes of the reply.

mod bot_create_support;

use bot_create_support::{Answer, PHONE, WIDE, app, bot, daemon, settle};
use mahcode_app::loader;
use mahcode_app::model::overview::api::{Data, Want};
use mahcode_app::model::overview::types::UtilityModels;
use mahcode_app::model::overview::worker::Message;
use mahcode_app::ui::sidebar::Tab;
use mahcode_app::ui::sidebar::bot_dialog::{
    MAX_BELONGS_TO_CHARS, MAX_BOT_NAME_CHARS, MAX_DESCRIPTION_CHARS,
};
use mahcode_app::ui::{Reply, Request};
use rune::Key;
use serde_json::json;

#[test]
fn a_minimal_project_bot_sends_what_the_web_sends() {
    let server = daemon(Answer::Create);
    let mut a = app(&server.url, WIDE, &["p1"], vec![]);
    a.click("add-bot:p1");
    a.type_in("fork-name-input", "  Gardener  ");
    a.click("fork-submit");
    a.serve();

    let writes = server.writes.lock().unwrap().clone();
    assert_eq!(writes.len(), 1);
    assert_eq!(writes[0].0, "POST");
    assert_eq!(writes[0].1, "/api/projects/p1/bots");
    assert_eq!(
        writes[0].2,
        json!({
            "name": "Gardener",
            "icon": "avatar:200",
            "color": "purple",
            "auto_compact_tokens": 300000,
            "auto_compact_on_idle": true,
            "context_enabled": true,
            "quota_resume_enabled": true,
        })
    );
}

#[test]
fn a_minimal_personal_bot_leaves_the_threshold_and_switches_to_the_daemon() {
    let server = daemon(Answer::Create);
    let mut a = app(&server.url, WIDE, &["p1"], vec![]);
    a.rt.update(|st, _| st.set_sidebar_tab(Tab::Personal));
    settle(&mut a.rt);
    a.click("new-personal-bot");
    a.requests();
    a.type_in("fork-name-input", "Helper");
    a.click("fork-submit");
    a.serve();

    let writes = server.writes.lock().unwrap().clone();
    assert_eq!(writes[0].1, "/api/personal-bots");
    assert_eq!(
        writes[0].2,
        json!({
            "name": "Helper",
            "icon": "avatar:200",
            "color": "purple",
            "auto_compact_on_idle": true,
            "context_enabled": true,
            "quota_resume_enabled": true,
        })
    );
}

#[test]
fn a_personal_bot_with_every_field_set_sends_them_all() {
    let server = daemon(Answer::Create);
    let mut a = app(&server.url, WIDE, &["p1"], vec![]);
    a.rt.update(|st, _| {
        let saved = UtilityModels {
            new_personal_bots: Some("private".to_owned()),
            ..Default::default()
        };
        st.apply_overview(Message::Fetched(Want::Utility, Ok(Data::Utility(saved))));
        st.set_sidebar_tab(Tab::Personal);
    });
    settle(&mut a.rt);
    a.click("personal-empty-new");
    a.requests();
    a.type_in("fork-name-input", "Helper");
    a.type_in("fork-belongs-to-input", "Sam");
    a.click("fork-quota-resume");
    a.click("fork-auto-compact-idle");
    a.click("fork-keep-context");
    a.type_in("fork-description-input", "Homework");
    a.click("fork-avatar-avatar:203");
    a.click("fork-color-rose");
    a.type_in("fork-instructions-input", "Be kind");
    a.rt.update(|st, _| {
        let form = st.sidebar.bot_dialog.as_mut().unwrap();
        form.model = "acme/large".to_owned();
    });
    a.rt.update(|_, tx| {
        tx.scroll_into_view("fork-compact");
        tx.focus("fork-compact", true);
    });
    settle(&mut a.rt);
    a.press(Key::Right);
    a.click("fork-utility-general");
    a.rt.update(|st, _| {
        let form = st.sidebar.bot_dialog.as_mut().unwrap();
        form.picked_own = Some(Some("acme/small".to_owned()));
    });
    a.click("fork-folder-existing");
    a.type_in("fork-folder-input", " /srv/family ");
    a.click("fork-permission-web");
    a.click("fork-submit");
    a.serve();

    let writes = server.writes.lock().unwrap().clone();
    assert_eq!(
        writes[0].2,
        json!({
            "name": "Helper",
            "belongs_to": "Sam",
            "description": "Homework",
            "icon": "avatar:203",
            "color": "rose",
            "instructions": "Be kind",
            "model": "acme/large",
            "utility": "general",
            "compactor_model": "acme/small",
            "auto_compact_tokens": 250000,
            "auto_compact_on_idle": false,
            "context_enabled": false,
            "quota_resume_enabled": false,
            "folder": "/srv/family",
            "permissions": {"files": true, "files_elsewhere": false, "web": false},
        })
    );
}

#[test]
fn a_project_bot_with_fields_set_carries_no_personal_ones() {
    let server = daemon(Answer::Create);
    let mut a = app(&server.url, WIDE, &["p1"], vec![]);
    a.click("add-bot:p1");
    assert!(!a.shown("fork-belongs-to-input"));
    assert!(!a.shown("fork-folder-new"));
    a.type_in("fork-name-input", "Builder");
    a.type_in("fork-description-input", "Ships");
    a.click("fork-color-blue");
    a.click("fork-submit");
    a.serve();
    let body = server.writes.lock().unwrap()[0].2.clone();
    assert_eq!(body["description"], "Ships");
    assert_eq!(body["color"], "blue");
    assert_eq!(body.as_object().unwrap().len(), 8);
}

#[test]
fn texts_stop_at_the_webs_limits_and_a_blank_name_cannot_be_sent() {
    let server = daemon(Answer::Create);
    let mut a = app(&server.url, WIDE, &["p1"], vec![]);
    a.rt.update(|st, _| st.set_sidebar_tab(Tab::Personal));
    settle(&mut a.rt);
    a.click("new-personal-bot");
    a.requests();
    a.type_in("fork-name-input", "   ");
    a.click("fork-submit");
    a.press(Key::Enter);
    assert!(a.requests().is_empty());

    a.type_in("fork-name-input", &"n".repeat(90));
    a.type_in("fork-belongs-to-input", &"b".repeat(90));
    a.type_in("fork-description-input", &"d".repeat(300));
    let form = a.rt.state.sidebar.bot_dialog.as_ref().unwrap();
    assert_eq!(form.name.text.chars().count(), MAX_BOT_NAME_CHARS);
    assert_eq!(form.belongs_to.text.chars().count(), MAX_BELONGS_TO_CHARS);
    assert_eq!(form.description.text.chars().count(), MAX_DESCRIPTION_CHARS);
}

#[test]
fn return_and_two_presses_send_one_request_and_nothing_closes_it() {
    let server = daemon(Answer::Create);
    let mut a = app(&server.url, WIDE, &["p1"], vec![]);
    a.click("add-bot:p1");
    a.type_in("fork-name-input", "Gardener");
    a.press(Key::Enter);
    a.press(Key::Enter);
    a.click("fork-submit");
    a.click("fork-submit");
    assert!(a.shown("bot-dialog-spinner"));
    a.press(Key::Escape);
    a.click("fork-cancel");
    a.click("fork-bot-dialog-close");
    a.rt.update(|st, _| st.reset_drawer());
    assert!(a.open());
    assert_eq!(a.requests().len(), 1);
}

#[test]
fn a_refusal_keeps_every_input_and_shows_the_daemons_words() {
    let server = daemon(Answer::Refuse);
    let mut a = app(&server.url, WIDE, &["p1"], vec![]);
    a.click("add-bot:p1");
    a.type_in("fork-name-input", "Gardener");
    a.type_in("fork-instructions-input", "Water daily");
    a.click("fork-submit");
    a.serve();

    assert!(a.shown("fork-error"));
    let form = a.rt.state.sidebar.bot_dialog.as_ref().unwrap();
    assert!(!form.pending);
    assert_eq!(form.error.as_deref(), Some("name already taken"));
    assert_eq!(form.name.text, "Gardener");
    assert_eq!(form.instructions.text, "Water daily");
    assert!(a.rt.state.bots.is_empty());
}

#[test]
fn a_lost_connection_says_the_outcome_is_unknown_and_is_not_sent_again() {
    let server = daemon(Answer::Drop);
    let mut a = app(&server.url, WIDE, &["p1"], vec![]);
    a.click("add-bot:p1");
    a.type_in("fork-name-input", "Gardener");
    a.click("fork-submit");
    a.serve();

    let form = a.rt.state.sidebar.bot_dialog.as_ref().unwrap();
    let error = form.error.as_deref().unwrap();
    assert!(
        error.contains("not known whether the bot was created"),
        "{error}"
    );
    assert!(!form.pending);
    assert!(a.requests().is_empty());
    assert_eq!(server.writes.lock().unwrap().len(), 1);
}

#[test]
fn success_closes_the_dialog_lists_the_bot_and_opens_its_chat() {
    let server = daemon(Answer::Create);
    let mut a = app(&server.url, WIDE, &["p1"], vec![bot("b1", "p1", false)]);
    a.click("add-bot:p1");
    a.type_in("fork-name-input", "Gardener");
    a.click("fork-submit");
    a.serve();

    assert!(!a.open());
    assert!(a.shown("bot-b-new"));
    assert_eq!(a.rt.state.selected_bot_id(), Some("b-new"));
    assert_eq!(a.rt.state.chat_id().as_deref(), Some("s-new"));
}

#[test]
fn a_bot_listed_by_a_live_event_before_the_reply_is_there_once() {
    let server = daemon(Answer::Create);
    let mut a = app(&server.url, WIDE, &["p1"], vec![]);
    a.click("add-bot:p1");
    a.type_in("fork-name-input", "Gardener");
    a.click("fork-submit");
    let sent = a.requests();
    a.rt.update(|st, _| st.apply(Reply::Bots(Ok(vec![bot("b-new", "p1", false)]))));
    settle(&mut a.rt);
    assert!(a.open());
    for request in sent {
        a.answer(request);
    }
    assert!(!a.open());
    let listed = a.rt.state.bots.iter().filter(|b| b.id == "b-new").count();
    assert_eq!(listed, 1);
}

#[test]
fn a_reply_after_a_server_switch_changes_nothing() {
    let server = daemon(Answer::Create);
    let mut a = app(&server.url, WIDE, &["p1"], vec![]);
    a.click("add-bot:p1");
    a.type_in("fork-name-input", "Gardener");
    a.click("fork-submit");
    let sent = a.requests();
    // Another server: its dialog is open and waiting when the old reply lands.
    a.rt.update(|st, _| {
        st.sidebar = Default::default();
        st.bots.clear();
        st.open_new_personal_bot_dialog();
        let form = st.sidebar.bot_dialog.as_mut().unwrap();
        form.name = rune::TextEdit::new("Helper");
        st.submit_bot_dialog();
    });
    for request in sent {
        let reply = loader::fetch(&a.source, request).unwrap();
        a.rt.update(|st, _| st.apply(reply));
    }
    settle(&mut a.rt);
    assert!(a.rt.state.bots.is_empty());
    assert_eq!(a.rt.state.selected_bot_id(), None);
    let form = a.rt.state.sidebar.bot_dialog.as_ref().unwrap();
    assert!(form.pending);
    assert!(
        a.requests()
            .iter()
            .all(|r| matches!(r, Request::CreateBot { .. }))
    );
}

#[test]
fn at_phone_width_the_keyboard_reaches_submit_and_sends() {
    let server = daemon(Answer::Create);
    let mut a = app(&server.url, PHONE, &["p1"], vec![]);
    a.click("menu");
    a.rt.update(|_, tx| tx.focus("add-bot:p1", true));
    settle(&mut a.rt);
    a.press(Key::Enter);
    assert!(a.open());
    assert_eq!(a.rt.presented_focus_key(), Some("fork-name-input"));
    a.rt.ime(rune::Ime::Commit("Gardener".into()));
    settle(&mut a.rt);
    a.rt.set_keyboard_inset(300.0);
    settle(&mut a.rt);
    let (rect, _) = a.rt.presented("fork-submit").expect("submit on screen");
    assert!(rect[1] + rect[3] <= PHONE.1 - 300.0, "{rect:?}");
    let mut steps = 0;
    while a.rt.presented_focus_key() != Some("fork-submit") {
        a.press(Key::Tab);
        steps += 1;
        assert!(steps < 200, "Tab never reached submit");
    }
    a.press(Key::Enter);
    assert_eq!(a.requests().len(), 1);
}

#[test]
fn arrows_in_the_name_field_leave_the_threshold_alone() {
    let server = daemon(Answer::Create);
    let mut a = app(&server.url, WIDE, &["p1"], vec![]);
    a.click("add-bot:p1");
    a.type_in("fork-name-input", "Gardener");
    a.press(Key::Left);
    a.press(Key::Home);
    let form = a.rt.state.sidebar.bot_dialog.as_ref().unwrap();
    assert_eq!(form.auto_compact_tokens, 300_000);
}
