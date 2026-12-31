//! The message box's `+` button (mailbox #395): a menu with Photos and Files on a phone, the file
//! picker at once on a computer. Invented data, no server.

use std::path::PathBuf;
use std::sync::mpsc;

use mahcode_app::loader;
use mahcode_app::model::source::Source;
use mahcode_app::ui::{self, State};
use rune::file_dialog::DialogAnswer;
use rune::{App, AppSpec, Env, Key, KeyEvent, Mods, Runtime, encode_png_rgba8};
use serde_json::json;

pub(crate) const SID_A: &str = "11111111-2222-3333-4444-555555555555";
pub(crate) const SID_B: &str = "22222222-3333-4444-5555-666666666666";
pub(crate) const SID_PRIVATE: &str = "33333333-4444-5555-6666-777777777777";
pub(crate) const PHONE: (f32, f32) = (390.0, 844.0);
pub(crate) const DRAFT: &str = "new:w1";

fn temp_dir(name: &str) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join("attach_menu")
        .join(name);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// A chat with bot Alpha in front, on a phone or a computer.
pub(crate) fn open(name: &str, size: (f32, f32), phone: bool) -> (Runtime<State>, PathBuf) {
    let dir = temp_dir(name);
    let bots = json!([
        {"id": "b1", "session_id": SID_A, "name": "Alpha", "description": "First bot",
         "icon": "avatar:201", "status": "idle"},
        {"id": "b2", "session_id": SID_B, "name": "Beta", "description": "Second bot",
         "icon": "avatar:202", "status": "idle"},
        {"id": "b3", "session_id": SID_PRIVATE, "name": "Gamma", "description": "Private bot",
         "icon": "avatar:203", "status": "idle", "private": true}
    ]);
    std::fs::write(dir.join("bots.json"), bots.to_string()).unwrap();
    for id in [SID_A, SID_B, SID_PRIVATE] {
        std::fs::write(dir.join(format!("m_{id}.json")), "[]").unwrap();
    }
    let source = Source::Fixtures(dir.clone());
    let (tx, requests) = mpsc::channel();
    let mut state = State::new(source.name(), tx);
    state.online = true;
    state.touch_override = Some(phone);
    state.retry();
    loader::serve_pending(&mut state, &requests, &source);
    state.select("b1");
    loader::serve_pending(&mut state, &requests, &source);
    let mut spec = AppSpec::without_init("test", size, ui::view);
    spec.poll = Some(ui::poll);
    let mut rt = App::new(spec)
        .init(move || state)
        .headless_runtime(size, Env::new(true, 1.0));
    settle(&mut rt);
    (rt, dir)
}

/// Long enough for a closing menu to leave the screen.
pub(crate) fn settle(rt: &mut Runtime<State>) {
    rt.frame(1.0 / 60.0);
    rt.frame(1.0);
    rt.frame(1.0);
    rt.frame(1.0 / 60.0);
}

fn press_at(rt: &mut Runtime<State>, x: f32, y: f32) {
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    settle(rt);
}

/// A real press where the element is, so that whatever lies over it takes the press.
pub(crate) fn press(rt: &mut Runtime<State>, key: &str) {
    let r = rt.presented(key).expect(key).0;
    press_at(rt, r[0] + r[2] * 0.5, r[1] + r[3] * 0.5);
}

pub(crate) fn menu_open(rt: &Runtime<State>) -> bool {
    rt.presented("attach-menu").is_some()
}

pub(crate) fn assert_closed(rt: &Runtime<State>) {
    assert!(
        rt.state.attach_menu.is_none(),
        "the menu is still asked for"
    );
    assert!(!menu_open(rt), "the menu is still on screen");
}

pub(crate) fn picture(dir: &std::path::Path, name: &str) -> PathBuf {
    let path = dir.join(name);
    let png = encode_png_rgba8(8, 8, &[80u8; 8 * 8 * 4]).expect("encode png");
    std::fs::write(&path, png).unwrap();
    path
}

pub(crate) fn answer(rt: &mut Runtime<State>, paths: Option<Vec<PathBuf>>) {
    rt.resolve_file_dialog_files(paths).expect("an open picker");
    settle(rt);
}

pub(crate) fn errors(rt: &Runtime<State>, id: &str) -> Vec<String> {
    rt.state
        .attachments
        .get(id)
        .map_or_else(Vec::new, |a| a.errors.clone())
}

pub(crate) fn assert_photo_picker(rt: &mut Runtime<State>) {
    let asked = rt.file_dialog_json().expect("a picker");
    for (key, want) in [
        ("kind", "photos"),
        ("filter", "images"),
        ("representation", "compatible"),
    ] {
        assert_eq!(asked.get(key).and_then(|v| v.as_str()), Some(want), "{key}");
    }
    assert!(asked.get("multiple").is_some(), "more than one picture");
    assert!(asked.get("selectionLimit").is_none(), "no limit");
    assert!(rt.take_file_dialog().is_none(), "not the file picker");
}

pub(crate) fn assert_file_picker(rt: &mut Runtime<State>) {
    let (_, _, multiple, options) = rt.take_file_dialog().expect("the file picker");
    assert!(multiple);
    assert_eq!(options.title, "Attach files");
}

#[test]
fn a_computer_goes_straight_to_the_file_picker() {
    // A narrow window on a computer is not a phone.
    for (name, size) in [("wide", (1200.0, 800.0)), ("narrow", PHONE)] {
        let (mut rt, dir) = open(name, size, false);
        press(&mut rt, "attach");
        assert_closed(&rt);
        assert_file_picker(&mut rt);
        answer(&mut rt, Some(vec![picture(&dir, "a.png")]));
        assert_eq!(rt.state.attachments_of(SID_A).len(), 1);
    }
}

#[test]
fn a_test_build_on_a_computer_is_not_touch_primary() {
    let (mut rt, _) = open("default", PHONE, false);
    rt.state.touch_override = None;
    assert!(!rt.state.touch_primary());
}

#[test]
fn a_phone_gets_a_menu_above_the_button() {
    for (name, size) in [("menu_phone", PHONE), ("menu_tablet", (1200.0, 800.0))] {
        let (mut rt, _) = open(name, size, true);
        press(&mut rt, "attach");
        assert!(menu_open(&rt));
        assert!(rt.file_dialog_json().is_none(), "nothing is picked yet");
        let button = rt.presented("attach").expect("button").0;
        let menu = rt.presented("attach-menu").expect("menu").0;
        let photos = rt.presented("attach-photos").expect("Photos").0;
        let files = rt.presented("attach-files").expect("Files").0;
        assert!((menu[2] - 200.0).abs() < 0.5, "{menu:?}");
        assert!(menu[1] + menu[3] <= button[1] + 0.5, "{menu:?} {button:?}");
        assert!((menu[0] - button[0]).abs() < 0.5, "{menu:?} {button:?}");
        assert!(photos[1] < files[1], "Photos comes first");
    }
}

#[test]
fn photos_attaches_what_the_library_gives() {
    let (mut rt, dir) = open("photos", PHONE, true);
    press(&mut rt, "attach");
    press(&mut rt, "attach-photos");
    assert_closed(&rt);
    assert_photo_picker(&mut rt);
    answer(
        &mut rt,
        Some(vec![picture(&dir, "a.png"), picture(&dir, "b.png")]),
    );
    assert_eq!(rt.state.attachments_of(SID_A).len(), 2);
    assert!(errors(&rt, SID_A).is_empty());
}

#[test]
fn files_opens_the_file_picker() {
    let (mut rt, dir) = open("files", PHONE, true);
    press(&mut rt, "attach");
    press(&mut rt, "attach-files");
    assert_closed(&rt);
    assert_file_picker(&mut rt);
    answer(&mut rt, Some(vec![picture(&dir, "a.png")]));
    assert_eq!(rt.state.attachments_of(SID_A).len(), 1);
}

#[test]
fn a_cancelled_picker_changes_nothing() {
    let (mut rt, _) = open("cancel", PHONE, true);
    for entry in ["attach-photos", "attach-files"] {
        press(&mut rt, "attach");
        press(&mut rt, entry);
        answer(&mut rt, None);
        assert!(rt.state.attachments_of(SID_A).is_empty(), "{entry}");
        assert!(errors(&rt, SID_A).is_empty(), "{entry}");
    }
}

#[test]
fn a_failed_picker_says_why() {
    let (mut rt, _) = open("failed", PHONE, true);
    press(&mut rt, "attach");
    press(&mut rt, "attach-photos");
    rt.refuse_file_dialog("no room");
    settle(&mut rt);
    assert_eq!(errors(&rt, SID_A), ["Could not open files: no room"]);
    assert!(rt.presented("attachment-errors").is_some());

    press(&mut rt, "attach");
    press(&mut rt, "attach-files");
    rt.refuse_file_dialog("disk gone");
    settle(&mut rt);
    assert!(
        errors(&rt, SID_A).contains(&"Could not open files: disk gone".to_owned()),
        "{:?}",
        errors(&rt, SID_A)
    );
}

#[test]
fn a_phone_without_a_photo_library_says_so() {
    let (mut rt, _) = open("unsupported", PHONE, true);
    press(&mut rt, "attach");
    press(&mut rt, "attach-photos");
    // The first picker of a fresh runtime has id 1.
    rt.answer_file_dialog(1, Ok(DialogAnswer::Unsupported));
    settle(&mut rt);
    assert_eq!(
        errors(&rt, SID_A),
        ["Could not open files: photo library picker is not supported on this platform"]
    );
}

#[test]
fn the_menu_closes_on_escape_outside_press_and_a_second_press() {
    let (mut rt, _) = open("closing", PHONE, true);

    press(&mut rt, "attach");
    rt.key(KeyEvent {
        key: Key::Escape,
        mods: Mods::default(),
    });
    settle(&mut rt);
    assert_closed(&rt);

    press(&mut rt, "attach");
    press_at(&mut rt, 300.0, 200.0);
    assert_closed(&rt);

    press(&mut rt, "attach");
    press(&mut rt, "attach");
    assert_closed(&rt);
    assert!(rt.file_dialog_json().is_none(), "closing picks nothing");
}

#[test]
fn a_switch_of_chat_or_page_closes_the_menu() {
    let (mut rt, _) = open("switching", PHONE, true);

    press(&mut rt, "attach");
    rt.update(|s, _| s.select("b2"));
    settle(&mut rt);
    assert_closed(&rt);
    rt.update(|s, _| s.select("b1"));
    settle(&mut rt);
    assert_closed(&rt);

    press(&mut rt, "attach");
    rt.update(|s, _| s.open_draft_in_workspace("w1", None));
    settle(&mut rt);
    assert_closed(&rt);
}

#[test]
fn a_private_chat_has_no_menu() {
    let (mut rt, _) = open("private", PHONE, true);
    rt.update(|s, _| s.select("b3"));
    settle(&mut rt);
    assert!(rt.presented("attach").is_none(), "no message box");
    assert!(rt.presented("draft").is_none(), "no message box");
}

#[test]
fn a_new_session_has_the_menu_and_loses_it_offline() {
    let (mut rt, dir) = open("draft", PHONE, true);
    rt.update(|s, _| s.open_draft_in_workspace("w1", None));
    settle(&mut rt);

    press(&mut rt, "attach");
    press(&mut rt, "attach-photos");
    assert_photo_picker(&mut rt);
    answer(&mut rt, Some(vec![picture(&dir, "a.png")]));
    assert_eq!(rt.state.attachments_of(DRAFT).len(), 1);

    press(&mut rt, "attach");
    assert!(menu_open(&rt));
    rt.update(|s, _| s.lost = true);
    settle(&mut rt);
    assert_closed(&rt);
    press(&mut rt, "attach");
    assert_closed(&rt);
    rt.update(|s, _| s.lost = false);
    settle(&mut rt);
    assert_closed(&rt);
}

/// As with the file picker before the menu: the answer goes to the chat in front when it comes.
#[test]
fn a_late_answer_goes_to_the_chat_in_front() {
    for entry in ["attach-photos", "attach-files"] {
        let (mut rt, dir) = open(&format!("late_{entry}"), PHONE, true);
        press(&mut rt, "attach");
        press(&mut rt, entry);
        rt.update(|s, _| s.select("b2"));
        settle(&mut rt);
        answer(&mut rt, Some(vec![picture(&dir, "a.png")]));
        assert!(rt.state.attachments_of(SID_A).is_empty(), "{entry}");
        assert_eq!(rt.state.attachments_of(SID_B).len(), 1, "{entry}");
    }
}
