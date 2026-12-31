//! Leaving the chat by the tab strip and its keys closes the question, as any change of session
//! does on the web.

use mahcode_app::model::layout::{TabKind, find_tab_by_ref};
use mahcode_app::ui::State;

use super::support::*;

fn activate(state: &mut State, session: &str) {
    let layout = state.layout.as_ref().unwrap();
    let (tab, group) = find_tab_by_ref(layout, &TabKind::Session, session).unwrap();
    let (tab, group) = (tab.to_owned(), group.to_owned());
    state.activate_layout_tab(&group, &tab);
}

fn tab_of(state: &State, session: &str) -> String {
    let layout = state.layout.as_ref().unwrap();
    find_tab_by_ref(layout, &TabKind::Session, session)
        .unwrap()
        .0
        .to_owned()
}

type Step = (&'static str, fn(&mut State));

#[test]
fn every_way_out_closes_the_question_and_keeps_the_text() {
    let ways: [Step; 5] = [
        ("tab click", |s| activate(s, "m1")),
        ("ctrl-tab", |s| s.cycle_tab(1)),
        ("close", |s| s.close_focused_tab()),
        ("close by id", |s| {
            let tab = tab_of(s, "s1");
            s.close_layout_tab(&tab);
        }),
        ("pinned", |s| s.open_session_in_preview("m1")),
    ];
    for (name, leave) in ways {
        for answered in [true, false] {
            let (mut state, requests, sent) = state();
            state.open_managed("m1");
            activate(&mut state, "s1");
            state.draft = rune::TextEdit::new(TEXT);
            state.send();
            let id = asked(&requests);
            if answered {
                answer(&mut state, id.clone(), Ok(question()));
                state
                    .chats
                    .get_mut("s1")
                    .unwrap()
                    .switch
                    .as_mut()
                    .unwrap()
                    .submitting = true;
            }
            state.draft = rune::TextEdit::new("And the moss.");
            leave(&mut state);
            assert_ne!(state.chat_id().as_deref(), Some("s1"), "{name}");
            assert_eq!(state.draft.text, "", "{name}");
            // Both answers come late.
            answer(&mut state, id, Ok(question()));
            saved(&mut state, Ok(()));
            assert_eq!(messages_sent(&sent), 0, "{name}");
            assert!(state.chats.values().all(|c| c.switch.is_none()), "{name}");
            assert!(state.outbox.items.is_empty(), "{name}");
            state.select("b1");
            assert_eq!(state.draft.text, format!("{TEXT}\nAnd the moss."), "{name}");
        }
    }
}

#[test]
fn reopening_a_closed_tab_closes_the_question_too() {
    let (mut state, requests, sent) = state();
    state.open_managed("m1");
    state.close_focused_tab();
    assert_eq!(state.chat_id().as_deref(), Some("s1"));
    send(&mut state, &requests, question());
    state.reopen_closed_tab();
    assert_eq!(state.chat_id().as_deref(), Some("m1"));
    assert!(state.chats["s1"].switch.is_none());
    assert_eq!(state.draft.text, "");
    state.select("b1");
    assert_eq!(state.draft.text, TEXT);
    assert_eq!(messages_sent(&sent), 0);
}
