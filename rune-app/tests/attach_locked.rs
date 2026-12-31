//! When the message box takes no files: `+`, its menu, drop and paste agree, and what an open
//! picker brings back after a lock is not lost. Invented data, no server.

use mahcode_app::model::overview::types::Session;
use mahcode_app::model::servers::{Server, ServerList};
use mahcode_app::ui::State;
use rune::Runtime;

use crate::attach_menu::*;

type Lock = fn(&mut State);

/// Both ways the box of an open chat gets disabled.
const LOCKS: [(&str, Lock); 2] = [("offline", go_offline), ("handoff", hand_off)];

fn go_offline(s: &mut State) {
    s.lost = true;
}

fn hand_off(s: &mut State) {
    s.handoff
        .active
        .insert(SID_A.to_owned(), Default::default());
}

fn assert_takes_nothing(rt: &mut Runtime<State>, key: &str, what: &str) {
    assert!(!rt.state.can_attach(), "{what}");
    let before = rt.state.attachments_of(key).len();
    press(rt, "attach");
    assert_closed(rt);
    assert!(rt.file_dialog_json().is_none(), "{what}: a picker opened");
    // Drop and paste.
    let dir = std::path::PathBuf::from(env!("CARGO_TARGET_TMPDIR"));
    let file = picture(&dir, "attach_locked.png");
    rt.update(|s, _| {
        s.attach_paths(std::slice::from_ref(&file));
        s.attach_pasted_image(vec![137, 80, 78, 71], [1, 1]);
    });
    settle(rt);
    assert_eq!(rt.state.attachments_of(key).len(), before, "{what}");
}

#[test]
fn a_disabled_box_takes_no_files() {
    for (lock_name, lock) in LOCKS {
        for phone in [false, true] {
            let what = format!("{lock_name}, phone: {phone}");
            let (mut rt, _) = open(&format!("off_{lock_name}_{phone}"), PHONE, phone);
            rt.update(|s, _| lock(s));
            settle(&mut rt);
            assert_takes_nothing(&mut rt, SID_A, &what);
        }
    }
}

#[test]
fn a_draft_takes_no_files_offline_or_while_its_session_is_made() {
    for phone in [false, true] {
        let (mut rt, _) = open(&format!("draft_offline_{phone}"), PHONE, phone);
        rt.update(|s, _| {
            s.open_draft_in_workspace("w1", None);
            s.lost = true;
        });
        settle(&mut rt);
        assert_takes_nothing(&mut rt, DRAFT, "offline draft");

        let (mut rt, dir) = open(&format!("draft_creating_{phone}"), PHONE, phone);
        let first = picture(&dir, "first.png");
        rt.update(|s, _| {
            s.open_draft_in_workspace("w1", None);
            s.attach_paths(std::slice::from_ref(&first));
            s.send_draft();
        });
        settle(&mut rt);
        assert_takes_nothing(&mut rt, DRAFT, "session being made");
    }
}

#[test]
fn private_subagent_and_unknown_sessions_have_no_box() {
    let (mut rt, _) = open("no_box", PHONE, true);
    rt.update(|s, _| {
        for (id, parent) in [("worker", None), ("child", Some(SID_A.to_owned()))] {
            s.overview.store.upsert_session(Session {
                id: id.to_owned(),
                parent_session_id: parent,
                ..Default::default()
            });
        }
        s.open_session_in_preview("worker");
    });
    settle(&mut rt);
    // The control: a session of one's own has the box.
    assert!(rt.presented("attach").is_some());
    assert!(rt.state.can_attach());

    for id in ["child", "unknown"] {
        rt.update(|s, _| s.open_session_in_preview(id));
        settle(&mut rt);
        assert!(rt.presented("attach").is_none(), "{id}");
        assert!(!rt.state.can_attach(), "{id}");
    }
    rt.update(|s, _| s.select("b3"));
    settle(&mut rt);
    assert!(rt.presented("attach").is_none(), "private");
    assert!(!rt.state.can_attach(), "private");
}

#[test]
fn a_lock_closes_the_open_menu() {
    for (lock_name, lock) in LOCKS {
        let (mut rt, _) = open(&format!("closes_{lock_name}"), PHONE, true);
        press(&mut rt, "attach");
        assert!(menu_open(&rt), "{lock_name}");
        rt.update(|s, _| lock(s));
        settle(&mut rt);
        assert_closed(&rt);
    }
}

#[test]
fn a_switch_of_server_closes_the_open_menu() {
    let (mut rt, _) = open("server_switch", PHONE, true);
    rt.update(|s, _| {
        let server = |id: &str| Server {
            id: id.to_owned(),
            name: id.to_owned(),
            base_url: format!("http://{id}.invalid"),
            has_token: false,
            remember_token: false,
            extra: Default::default(),
        };
        s.servers = ServerList {
            selected: Some("a".to_owned()),
            servers: vec![server("a"), server("b")],
            extra: Default::default(),
        };
        s.active_server_id = Some("a".to_owned());
    });
    press(&mut rt, "attach");
    assert!(menu_open(&rt));
    rt.update(|s, _| {
        s.switch_server_anyway("b");
    });
    settle(&mut rt);
    assert_closed(&rt);
}

/// As in the web app, whose file input adds what was picked whether the box is disabled or not.
#[test]
fn what_a_picker_brings_after_a_lock_stays_with_the_box() {
    for (lock_name, lock) in LOCKS {
        for (phone, entry) in [
            (false, None),
            (true, Some("attach-photos")),
            (true, Some("attach-files")),
        ] {
            let what = format!("{lock_name} {entry:?}");
            let name = format!("late_{lock_name}_{}", entry.unwrap_or("computer"));
            let (mut rt, dir) = open(&name, PHONE, phone);
            press(&mut rt, "attach");
            if let Some(entry) = entry {
                press(&mut rt, entry);
            }
            rt.update(|s, _| lock(s));
            settle(&mut rt);
            answer(&mut rt, Some(vec![picture(&dir, "a.png")]));
            assert_eq!(rt.state.attachments_of(SID_A).len(), 1, "{what}");
            assert!(errors(&rt, SID_A).is_empty(), "{what}");
        }
    }
}

/// The first message already holds the draft's files, so a late one cannot join it.
#[test]
fn what_a_picker_brings_while_the_session_is_made_is_refused_aloud() {
    let (mut rt, dir) = open("late_creating", PHONE, true);
    let first = picture(&dir, "first.png");
    rt.update(|s, _| {
        s.open_draft_in_workspace("w1", None);
        s.attach_paths(std::slice::from_ref(&first));
    });
    settle(&mut rt);
    press(&mut rt, "attach");
    press(&mut rt, "attach-files");
    rt.update(|s, _| s.send_draft());
    settle(&mut rt);
    answer(&mut rt, Some(vec![picture(&dir, "late.png")]));
    assert_eq!(rt.state.attachments_of(DRAFT).len(), 1);
    assert_eq!(
        errors(&rt, DRAFT),
        ["Files were not attached: the session is being created."]
    );
    assert!(rt.presented("attachment-errors").is_some());
}
