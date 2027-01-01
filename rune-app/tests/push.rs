//! Push notifications against an invented daemon: registration, removal, taps,
//! the settings page. Nothing reaches Apple, a relay or a real daemon.
//! `RUNE_PUSH_PICTURES=<dir>` writes pictures of the settings page.

mod push_support;

use std::path::Path;
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver};
use std::time::Duration;

use mahcode_app::model::app_prefs::{SettingsSection, filter_groups, filter_nav};
use mahcode_app::model::push::controller::Controller;
use mahcode_app::model::push::worker::Outcome;
use mahcode_app::model::push::{
    OLD_SERVER_MESSAGE, PushKind, PushPermission, PushTarget, parse_tap, profile_environment,
    unavailable_reason,
};
use mahcode_app::model::servers::{MemoryVault, ServerList, Token, TokenVault};
use mahcode_app::ui::{self, State};
use push_support::{FakeNative, SESSION, TOKEN, daemon, server, target};
use rune::render::cpu_boot::{self, Scene, Target};
use rune::{App, AppSpec, Env, Runtime};

fn controller(url: &str) -> (Controller, FakeNative, Arc<MemoryVault>) {
    let native = FakeNative::default();
    let vault = Arc::new(MemoryVault::new());
    let mut controller = Controller::new(Arc::new(native.clone()), vault.clone(), None);
    controller.set_targets(vec![target(server("a", url))]);
    (controller, native, vault)
}

fn enabled(url: &str) -> (Controller, FakeNative, Arc<MemoryVault>) {
    let (mut c, native, vault) = controller(url);
    c.enable("a");
    c.sync();
    c.set_token(Ok(TOKEN.to_owned()));
    assert_eq!(c.sync(), None);
    (c, native, vault)
}

#[test]
fn nothing_is_asked_until_the_switch_and_then_the_device_is_registered() {
    let (url, daemon) = daemon();
    let (mut c, native, _) = controller(&url);
    c.sync();
    assert_eq!(native.0.lock().unwrap().asked, 0);
    assert_eq!(native.0.lock().unwrap().registered, 0);
    assert!(daemon.lock().unwrap().requests.is_empty());

    c.enable("a");
    c.sync();
    assert_eq!(native.0.lock().unwrap().asked, 1);
    assert!(native.0.lock().unwrap().registered > 0);

    c.set_token(Ok(TOKEN.to_owned()));
    assert_eq!(c.sync(), None);
    {
        let daemon = daemon.lock().unwrap();
        let (_, body) = daemon
            .requests
            .iter()
            .find(|(l, _)| l == "POST /api/push/devices")
            .expect("registered");
        let body: serde_json::Value = serde_json::from_str(body).unwrap();
        assert_eq!(body["platform"], "apns");
        assert_eq!(body["token"], TOKEN);
        assert_eq!(body["app_id"], "dev.mahcode.app");
        assert_eq!(body["environment"], "production");
        assert_eq!(body["include_title"], false);
        assert_eq!(
            body["kinds"],
            serde_json::json!(["turn_finished", "needs_input", "permission"])
        );
    }
    // The token stays out of what is remembered.
    let remembered = serde_json::to_string(c.store()).unwrap();
    assert!(!remembered.contains(TOKEN));
    assert_eq!(
        c.store().servers["a"].machine_id.as_deref(),
        Some("machine-1")
    );

    // Nothing changed: nothing is sent again.
    let before = daemon.lock().unwrap().requests.len();
    c.sync();
    assert_eq!(daemon.lock().unwrap().requests.len(), before);

    c.configure("a", vec![PushKind::NeedsInput], true);
    c.sync();
    let daemon_now = daemon.lock().unwrap();
    let body = &daemon_now.requests.last().unwrap().1;
    assert!(body.contains(r#""include_title":true"#));
    assert!(body.contains(r#""kinds":["needs_input"]"#));
    drop(daemon_now);

    c.test("a");
    assert_eq!(
        c.view().notice,
        Some(("a".to_owned(), "Test notification sent.".to_owned(), false))
    );
}

#[test]
fn turning_off_deletes_the_row_and_drops_the_token() {
    let (url, daemon) = daemon();
    let (mut c, native, _) = enabled(&url);
    c.disable("a");
    assert_eq!(c.sync(), None);
    assert!(daemon.lock().unwrap().devices.is_empty());
    assert!(
        daemon
            .lock()
            .unwrap()
            .lines()
            .contains(&"DELETE /api/push/devices/row-1")
    );
    assert_eq!(native.0.lock().unwrap().unregistered, 1);
    assert!(c.store().removals.is_empty());
}

#[test]
fn removing_a_server_deletes_the_device_with_a_copy_of_its_token() {
    let (url, daemon) = daemon();
    let (mut c, _, vault) = controller(&url);
    let mut secured = server("a", &url);
    secured.has_token = true;
    secured.remember_token = true;
    vault.write("a", &Token::new("invented-token")).unwrap();
    c.set_targets(vec![target(secured.clone())]);
    c.enable("a");
    c.set_token(Ok(TOKEN.to_owned()));
    c.sync();

    c.forget(&target(secured), true).unwrap();
    assert!(vault.read("a").unwrap().is_none());
    assert!(vault.read("push.a").unwrap().is_some());
    c.sync();
    assert!(daemon.lock().unwrap().devices.is_empty());
    assert!(vault.read("push.a").unwrap().is_none());
    assert!(c.store().servers.is_empty());
}

#[test]
fn an_old_daemon_is_named_and_not_retried() {
    let (url, daemon) = daemon();
    daemon.lock().unwrap().old = true;
    let (mut c, _, _) = controller(&url);
    c.enable("a");
    c.set_token(Ok(TOKEN.to_owned()));
    assert_eq!(c.sync(), None);
    assert_eq!(c.view().errors["a"], OLD_SERVER_MESSAGE);
    c.read_status("a");
    assert_eq!(unavailable_reason(&c.view(), "a"), Some(OLD_SERVER_MESSAGE));
}

#[test]
fn an_unreachable_daemon_is_tried_again_later() {
    let (mut c, _, _) = controller("http://127.0.0.1:1");
    c.enable("a");
    c.set_token(Ok(TOKEN.to_owned()));
    assert_eq!(c.sync(), Some(Duration::from_secs(30)));
    assert_eq!(c.retry(), Some(Duration::from_secs(120)));
}

#[test]
fn a_tap_finds_the_server_by_its_machine_and_ignores_the_unknown() {
    let (url, _daemon) = daemon();
    let (c, _, _) = enabled(&url);
    let tap = |session: &str, machine: &str| PushTarget {
        session_id: session.to_owned(),
        machine_id: machine.to_owned(),
    };
    let (server_id, session) = c.resolve(&tap(SESSION, "machine-1")).expect("known");
    assert_eq!(server_id, "a");
    assert_eq!(session.unwrap().id, SESSION);
    assert!(c.resolve(&tap(SESSION, "another-machine")).is_none());
    let gone = "99999999-2222-3333-4444-555555555555";
    assert!(c.resolve(&tap(gone, "machine-1")).is_none());
}

#[test]
fn the_fields_of_a_notification_and_of_a_profile() {
    let fields = |kind: &str, session: &str| {
        vec![
            ("kind".to_owned(), kind.to_owned()),
            ("session_id".to_owned(), session.to_owned()),
            ("machine_id".to_owned(), "m".to_owned()),
        ]
    };
    assert!(parse_tap(&fields("turn_finished", SESSION)).is_some());
    // A test push only opens the app.
    assert!(parse_tap(&fields("test", "")).is_none());
    assert!(parse_tap(&fields("needs_input", "../../x")).is_none());

    let ios = b"\x30\x80<?xml version=\"1.0\"?><plist><dict><key>aps-environment</key>\n\t<string>development</string></dict></plist>\x00";
    assert_eq!(profile_environment(ios), Some("sandbox"));
    let mac = b"<?xml?><plist><dict><key>com.apple.developer.aps-environment</key><string>production</string></dict></plist>";
    assert_eq!(profile_environment(mac), Some("production"));
    assert_eq!(
        profile_environment(b"<?xml?><plist><dict></dict></plist>"),
        None
    );
}

#[test]
fn the_section_is_listed_only_where_push_works() {
    let has = |groups: Vec<mahcode_app::model::app_prefs::NavGroupMeta>| {
        groups
            .iter()
            .flat_map(|g| &g.sections)
            .any(|s| s.id == SettingsSection::Notifications)
    };
    assert!(!has(filter_groups("")));
    assert!(has(filter_nav("", true)));
    assert!(has(filter_nav("banner", true)));
}

struct Page {
    rt: Runtime<State>,
    outcomes: Receiver<Outcome>,
    native: FakeNative,
}

impl Page {
    fn new(url: &str, size: (f32, f32), dark: bool) -> Self {
        let (send, _requests) = mpsc::channel();
        let mut state = State::new("Invented server".into(), send);
        state.dark = Some(dark);
        state.servers = ServerList {
            servers: vec![server("a", url)],
            selected: Some("a".to_owned()),
            ..Default::default()
        };
        state.active_server_id = Some("a".to_owned());
        state.online = true;
        state.bots_loaded = true;
        let native = FakeNative::default();
        let (out, outcomes) = mpsc::channel();
        state.connect_push(
            Arc::new(native.clone()),
            Arc::new(MemoryVault::new()),
            None,
            move |o| {
                let _ = out.send(o);
            },
        );
        state.open_app_settings(Some(SettingsSection::Notifications));
        let mut spec = AppSpec::without_init("test", size, ui::view);
        spec.poll = Some(ui::poll);
        let rt = App::new(spec)
            .init(move || state)
            .headless_runtime(size, Env::new(dark, 1.0));
        let mut page = Self {
            rt,
            outcomes,
            native,
        };
        page.serve();
        page
    }

    fn settle(&mut self) {
        for _ in 0..6 {
            self.rt.frame(1.0 / 60.0);
        }
    }

    /// Frames and the worker's answers, until both are quiet.
    fn serve(&mut self) {
        self.settle();
        while let Ok(outcome) = self.outcomes.recv_timeout(Duration::from_millis(600)) {
            self.rt.update(|state, _| state.apply_push(outcome));
            self.settle();
        }
    }

    fn texts(&self) -> String {
        self.rt
            .elements()
            .into_iter()
            .filter_map(|e| e.text.or(e.label))
            .collect::<Vec<_>>()
            .join("\n")
    }

    fn turn_on(&mut self) {
        self.rt.click("app-settings-push-enabled");
        self.serve();
        self.rt
            .update(|state, _| state.push_token(Ok(vec![0xab; 32])));
        self.serve();
    }

    fn write_picture(&self, (w, h): (u32, u32), path: &Path) {
        let mut px = vec![0; (w * h * 4) as usize];
        let rt = &self.rt;
        let scene = Scene::new(
            rt.instances(),
            &rt.text.atlas,
            &rt.images,
            (w, h),
            rt.clear_color(),
        )
        .srgb_blend(rt.srgb_blend())
        .spatial_nodes(rt.spatial_nodes());
        cpu_boot::paint(&scene, &mut Target::new(&mut px, w, h), 1).unwrap();
        for bgra in px.as_chunks_mut::<4>().0 {
            bgra.swap(0, 2);
        }
        rune::render::write_png(path, w, h, &px).unwrap();
    }
}

#[test]
fn the_settings_page_turns_notifications_on() {
    let (url, daemon) = daemon();
    let mut page = Page::new(&url, (1200.0, 900.0), true);
    let texts = page.texts();
    assert!(
        texts.contains("Alerts on this phone when a session on Studio Mac finishes or needs you.")
    );
    assert!(!texts.contains("Notify about"));
    assert_eq!(page.native.0.lock().unwrap().asked, 0);

    page.turn_on();
    assert_eq!(page.native.0.lock().unwrap().asked, 1);
    let texts = page.texts();
    for words in [
        "NOTIFY ABOUT",
        "Permission requests",
        "Show the session title",
        "The title then passes through the relay and Apple or Google. Message text is never sent.",
        "Send a test",
    ] {
        assert!(texts.contains(words), "missing {words}: {texts}");
    }
    assert_eq!(daemon.lock().unwrap().devices, ["row-1"]);

    page.rt.click("app-settings-push-test");
    page.serve();
    assert!(page.texts().contains("Test notification sent."));
    assert!(!page.rt.has_layer_effects_in_chunks());

    page.rt.click("app-settings-push-enabled");
    page.serve();
    assert!(daemon.lock().unwrap().devices.is_empty());
}

#[test]
fn a_refused_permission_is_said_and_the_switch_locks() {
    let (url, _daemon) = daemon();
    let mut page = Page::new(&url, (390.0, 844.0), false);
    page.native.0.lock().unwrap().permission = PushPermission::Denied;
    page.rt.update(|state, _| state.set_focused(true));
    page.serve();
    assert!(
        page.texts()
            .contains("Notifications for mahcode are turned off in the system settings.")
    );
}

#[test]
fn a_tap_opens_the_session_and_it_gets_no_banner() {
    let (url, _daemon) = daemon();
    let mut page = Page::new(&url, (1200.0, 900.0), true);
    page.turn_on();
    // Settings are in front: the session behind them is not looked at.
    page.rt.update(|state, _| state.set_focused(true));
    page.serve();
    assert_eq!(page.native.0.lock().unwrap().open_session, None);

    page.rt.update(|state, _| {
        state.push_tap(&[
            ("kind".to_owned(), "needs_input".to_owned()),
            ("session_id".to_owned(), SESSION.to_owned()),
            ("machine_id".to_owned(), "machine-1".to_owned()),
        ]);
    });
    page.serve();
    assert!(!page.rt.state.app_settings.open);
    assert_eq!(page.rt.state.chat_id().as_deref(), Some(SESSION));
    assert_eq!(
        page.native.0.lock().unwrap().open_session.as_deref(),
        Some(SESSION)
    );
}

#[test]
fn export_push_pictures() {
    let Some(dir) = std::env::var_os("RUNE_PUSH_PICTURES") else {
        return;
    };
    let dir = Path::new(&dir);
    std::fs::create_dir_all(dir).unwrap();
    for (layout, size) in [("wide", (1120, 900)), ("phone", (390, 844))] {
        for (mode, dark) in [("dark", true), ("light", false)] {
            let (url, _daemon) = daemon();
            let logical = (size.0 as f32, size.1 as f32);
            let mut page = Page::new(&url, logical, dark);
            page.write_picture(size, &dir.join(format!("push-off-{layout}-{mode}.png")));
            page.turn_on();
            page.write_picture(size, &dir.join(format!("push-on-{layout}-{mode}.png")));
        }
    }
}
