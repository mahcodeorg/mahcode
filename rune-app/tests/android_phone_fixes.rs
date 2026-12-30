//! Regression tests for Android/phone fixes: system text scaling, FileHandle attachments
//! and visible picker errors, and first-launch pairing staying visible after local connect failure.

use std::path::PathBuf;
use std::sync::mpsc;

use mahcode_app::app_entry::should_open_pairing_on_start;
use mahcode_app::loader;
use mahcode_app::model::app_prefs::FontSizePref;
use mahcode_app::model::composer_attachments::{AttachmentKind, UploadPhase};
use mahcode_app::model::servers::ServerList;
use mahcode_app::model::source::Source;
use mahcode_app::ui::{self, Reply, State, Theme};
use rune::{App, AppSpec, Env, FileHandle, Runtime};
use serde_json::json;

fn open_chat(name: &str, size: (f32, f32)) -> Runtime<State> {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(name);
    std::fs::create_dir_all(&dir).unwrap();
    let bots = json!([
        {"id": "b1", "session_id": "s1", "name": "Builder", "description": "Writes code",
         "icon": "avatar:201", "status": "idle"}
    ]);
    std::fs::write(dir.join("bots.json"), bots.to_string()).unwrap();
    std::fs::write(dir.join("m_s1.json"), "[]").unwrap();
    let source = Source::Fixtures(dir);
    let (tx, requests) = mpsc::channel();
    let mut state = State::new(source.name(), tx);
    state.retry();
    loader::serve_pending(&mut state, &requests, &source);
    state.select("b1");
    loader::serve_pending(&mut state, &requests, &source);
    let mut spec = AppSpec::without_init("test", size, ui::view);
    spec.poll = Some(ui::poll);
    let mut rt = App::new(spec)
        .init(move || state)
        .headless_runtime(size, Env::new(true, 1.0));
    rt.frame(1.0 / 60.0);
    rt
}

#[test]
fn theme_and_composer_respect_system_text_scale() {
    let base = Theme::with_font_scale(true, FontSizePref::Default, 1.0);
    let scaled = Theme::with_font_scale(true, FontSizePref::Default, 1.3);
    assert!(
        scaled.font_scale > base.font_scale,
        "system text scale must increase Theme::font_scale"
    );
    assert!(
        scaled.kit.ty.body.size > base.kit.ty.body.size,
        "body text must grow with system text scale"
    );
    assert!(
        scaled.text(14.0, 400.0).size > base.text(14.0, 400.0).size,
        "Theme::text must scale with system text scale"
    );
    assert!(
        scaled.mono(12.0).size > base.mono(12.0).size,
        "Theme::mono must scale with system text scale"
    );
    // Invalid or non-positive scales fall back to 1.0.
    assert_eq!(
        Theme::with_font_scale(true, FontSizePref::Default, 0.0).font_scale,
        1.0
    );
    assert_eq!(
        Theme::with_font_scale(true, FontSizePref::Default, f32::NAN).font_scale,
        1.0
    );

    let mut rt = open_chat("android_font_scale", (390.0, 844.0));
    let draft_1x = rt.presented("draft").expect("draft").0;
    rt.set_system_text_scale(1.4);
    rt.frame(1.0 / 60.0);
    let draft_scaled = rt.presented("draft").expect("draft").0;
    assert!(
        draft_scaled[3] > draft_1x[3],
        "composer field height must grow with system_text_scale: {draft_1x:?} -> {draft_scaled:?}"
    );
}

#[test]
fn attach_handles_accepts_bytes_and_rejects_empty_and_surfaces_errors() {
    let mut rt = open_chat("android_attach_handles", (390.0, 844.0));
    let file =
        FileHandle::from_bytes("notes.txt", b"hello android".to_vec()).with_mime("text/plain");
    let empty = FileHandle::from_bytes("empty.txt", Vec::new()).with_mime("text/plain");

    rt.update(|s, _| {
        s.attach_handles(&[file, empty]);
    });
    rt.frame(1.0 / 60.0);

    let items = rt.state.attachments_of("s1");
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].name, "notes.txt");
    assert_eq!(items[0].phase, UploadPhase::Ready);
    assert!(matches!(
        &items[0].kind,
        AttachmentKind::File { path: None, bytes: Some(b), .. } if b.as_ref() == b"hello android"
    ));
    assert!(
        rt.presented("attachment-errors").is_some(),
        "empty handle rejection must appear in attachment-errors banner"
    );

    rt.update(|s, _| {
        s.record_attachment_error("Could not open files: picker unavailable".to_owned());
    });
    rt.frame(1.0 / 60.0);
    let errors = &rt.state.attachments.get("s1").unwrap().errors;
    assert!(
        errors.iter().any(|e| e.contains("picker unavailable")),
        "picker error must be surfaced in composer error banner: {errors:?}"
    );
}

#[test]
fn android_first_launch_keeps_pairing_visible_after_local_connect_failure() {
    let (tx, _rx) = mpsc::channel();
    let mut state = State::new("Local".to_owned(), tx);
    state.servers = ServerList::default();
    state.active_server_id = Some("local".to_owned());

    assert!(should_open_pairing_on_start(true, &state.servers));
    state.open_pairing(None);

    // Simulate connection refused from http://127.0.0.1:4040 on Android.
    state.apply(Reply::Bots(Err("connection refused".to_owned())));
    assert!(!state.bots_loaded);
    assert!(state.pairing.is_some());

    let size = (390.0, 844.0);
    let mut spec = AppSpec::without_init("android_first_launch", size, ui::view);
    spec.poll = Some(ui::poll);
    let mut rt = App::new(spec)
        .init(move || state)
        .headless_runtime(size, Env::new(true, 1.0));
    rt.frame(1.0 / 60.0);

    let dialog = rt
        .presented("pair-dialog")
        .expect("pair-dialog must remain visible after connection refused")
        .0;
    assert!(
        dialog[2] > 0.0 && dialog[3] > 0.0,
        "pair-dialog must have size: {dialog:?}"
    );
    assert!(
        dialog[1] + dialog[3] <= size.1 + 1.0,
        "pair-dialog must fit inside phone viewport: {dialog:?}"
    );
    assert!(
        rt.state.pairing.is_some(),
        "pairing state must remain open after local connect failure"
    );
}

#[test]
fn android_welcome_screen_offers_pair_and_manual_server_without_local_error() {
    let (tx, _rx) = mpsc::channel();
    let mut state = State::new("Local".to_owned(), tx);
    state.servers = ServerList::default();
    state.active_server_id = Some("local".to_owned());
    state.apply(Reply::Bots(Err(
        "io: Connection refused (os error 111)".to_owned()
    )));
    assert!(should_open_pairing_on_start(true, &state.servers));

    let size = (390.0, 844.0);
    let view = |_s: &State, cx: &mut rune::Cx<State>| {
        let theme = Theme::new(cx.env().system_dark);
        rune::col()
            .w_full()
            .h_full()
            .fill(theme.canvas)
            .child(ui::servers::welcome::view(&theme))
    };
    let mut rt = App::new(AppSpec::without_init("android_welcome", size, view))
        .init(move || state)
        .headless_runtime(size, Env::new(true, 1.0));
    rt.frame(1.0 / 60.0);

    assert!(rt.presented("welcome-screen").is_some());
    assert!(rt.presented("pair-prompt-open").is_some());
    assert!(rt.presented("welcome-add-server").is_some());
    let tree = format!("{:?}", rt.accessibility_json());
    assert!(
        !tree.contains("Connection refused"),
        "welcome screen must not show Connection refused"
    );
    assert!(
        !tree.contains("127.0.0.1:4040"),
        "welcome screen must not show 127.0.0.1:4040"
    );

    let click_key = |rt: &mut Runtime<State>, key: &str| {
        let [x, y, w, h] = rt.presented(key).expect(key).0;
        let (cx, cy) = (x + w * 0.5, y + h * 0.5);
        rt.pointer_move(cx, cy);
        rt.pointer_down(cx, cy);
        rt.pointer_up(cx, cy);
        rt.frame(1.0 / 60.0);
    };

    // Pressing Pair opens the pairing dialog.
    click_key(&mut rt, "pair-prompt-open");
    assert!(rt.state.pairing.is_some());
    rt.update(|s, _| s.close_pairing());
    rt.frame(1.0 / 60.0);

    // Pressing Add server manually opens the server form.
    click_key(&mut rt, "welcome-add-server");
    assert!(rt.state.servers_ui.form.is_some());
}
