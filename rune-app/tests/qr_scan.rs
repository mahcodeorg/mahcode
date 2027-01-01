//! Scanning the pairing QR code: the decisions (`src/model/qr_scan.rs`), the button in the
//! pairing window and what a scan does to it. A fake stands in for the camera.

use std::any::Any;
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, mpsc};

use mahcode_app::app_entry::{is_phone_os, should_open_pairing_on_start};
use mahcode_app::connection::Updater;
use mahcode_app::loader;
use mahcode_app::model::auth::now_ms;
use mahcode_app::model::qr_scan::{
    CameraAccess, QrScanner, ScanEvent, ScanProblem, ScanReport, ScanStart, ScannedText, scan_start,
};
use mahcode_app::model::relay::parse_pairing_link;
use mahcode_app::model::relay::proto::ids::b64url;
use mahcode_app::model::relay::proto::noise::{generate_private_key, public_key};
use mahcode_app::model::servers::{Server, ServerList};
use mahcode_app::model::source::Source;
use mahcode_app::ui::servers::{pair, scan};
use mahcode_app::ui::{self, PairStep, State};
use rune::{App, AppSpec, Env, Runtime};
use serde_json::{Value, json};

const PHONE: (f32, f32) = (390.0, 844.0);
const CODE: &str = "0123456789abcdef";
const UNSUPPORTED: &str =
    "QR scanning is not supported on this device. Paste the pairing link instead.";
const DENIED: &str =
    "Camera access is off. Allow it in Settings → mahcode, or paste the pairing link instead.";

#[derive(Default)]
struct FakeCamera {
    reports: Mutex<Vec<Option<ScanReport>>>,
    closed: Arc<AtomicUsize>,
    settings: AtomicUsize,
}

struct Closed(Arc<AtomicUsize>);

impl Drop for Closed {
    fn drop(&mut self) {
        self.0.fetch_add(1, Ordering::SeqCst);
    }
}

impl QrScanner for FakeCamera {
    fn scan(&self, report: ScanReport) -> Box<dyn Any + Send> {
        self.reports.lock().unwrap().push(Some(report));
        Box::new(Closed(Arc::clone(&self.closed)))
    }

    fn open_settings(&self) {
        self.settings.fetch_add(1, Ordering::SeqCst);
    }
}

impl FakeCamera {
    fn opened(&self) -> usize {
        self.reports.lock().unwrap().len()
    }

    fn closed(&self) -> usize {
        self.closed.load(Ordering::SeqCst)
    }

    fn report(&self, scan: usize, event: ScanEvent) {
        let report = self.reports.lock().unwrap()[scan]
            .take()
            .expect("already reported");
        report(event);
    }
}

fn link(name: &str, expires_in_secs: i64) -> String {
    let exp = (now_ms() / 1000) + expires_in_secs;
    let key = b64url(&public_key(&generate_private_key()));
    let relay = url::form_urlencoded::byte_serialize(b"https://relay.example").collect::<String>();
    let name = url::form_urlencoded::byte_serialize(name.as_bytes()).collect::<String>();
    format!(
        "mahcode://pair?v=1&relay={relay}&machine=00112233445566778899aabbccddeeff&name={name}&key={key}&code={CODE}&exp={exp}"
    )
}

fn scanned(text: &str) -> ScanEvent {
    ScanEvent::Scanned(ScannedText::new(text.to_owned()).unwrap())
}

fn server(id: &str, name: &str, base_url: &str) -> Server {
    Server {
        id: id.into(),
        name: name.into(),
        base_url: base_url.into(),
        has_token: false,
        remember_token: false,
        extra: BTreeMap::new(),
    }
}

fn relay_server() -> Server {
    let mut relay = server("s2", "Studio (via relay)", "https://relay.example/v1/c/abc");
    relay.extra.insert("kind".into(), json!("relay"));
    relay.extra.insert(
        "relay_url".into(),
        Value::String("https://relay.example".into()),
    );
    relay
}

struct Harness {
    rt: Runtime<State>,
    camera: Arc<FakeCamera>,
}

impl Harness {
    /// The pairing window at phone width, on a platform with a camera scanner.
    fn new(name: &str) -> Harness {
        Harness::build(name, true)
    }

    fn build(name: &str, with_camera: bool) -> Harness {
        let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("qr_scan_{name}"));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("bots.json"),
            json!([{"id": "b1", "session_id": "s1", "name": "Gardener",
                    "description": "Looks after plants", "icon": "avatar:201", "status": "idle"}])
            .to_string(),
        )
        .unwrap();
        std::fs::write(dir.join("m_s1.json"), "[]").unwrap();
        let source = Source::Fixtures(dir);
        let (send, requests) = mpsc::channel();
        let mut state = State::new(source.name(), send);
        state.servers.servers = vec![
            server("s1", "Desk", "http://desk.invalid:9"),
            relay_server(),
        ];
        state.servers.selected = Some("s1".into());
        state.active_server_id = Some("s1".into());
        state.online = true;
        state.retry();
        loader::serve_pending(&mut state, &requests, &source);
        let camera = Arc::new(FakeCamera::default());
        if with_camera {
            state.qr_scanner = Some(camera.clone());
        }
        state.open_pairing(None);
        let mut spec = AppSpec::without_init("qr-scan-test", PHONE, ui::view);
        spec.poll = Some(ui::poll);
        let app = App::new(spec);
        state.updater = Some(Updater::from_handle(app.handle()));
        let rt = app
            .init(move || state)
            .headless_runtime(PHONE, Env::new(true, 1.0));
        let mut harness = Harness { rt, camera };
        harness.settle();
        harness
    }

    fn settle(&mut self) {
        for _ in 0..30 {
            self.rt.frame(1.0 / 60.0);
        }
    }

    fn press(&mut self, key: &str) {
        assert!(self.rt.presented(key).is_some(), "nothing with key {key}");
        self.rt.click(key);
        self.settle();
    }

    fn report(&mut self, scan: usize, event: ScanEvent) {
        self.camera.report(scan, event);
        self.settle();
    }

    fn has(&self, key: &str) -> bool {
        self.rt.presented(key).is_some()
    }

    fn tree(&self) -> String {
        format!("{:?}", self.rt.accessibility_json())
    }

    fn step(&self) -> Option<PairStep> {
        self.rt.state.pairing.as_ref().map(|flow| flow.step.clone())
    }

    fn error(&self) -> Option<String> {
        self.rt.state.pairing.as_ref()?.error.clone()
    }

    fn scanning(&self) -> bool {
        self.rt
            .state
            .pairing
            .as_ref()
            .is_some_and(|flow| flow.is_scanning())
    }

    /// Stops the state from opening real connections when it switches servers.
    fn offline(&mut self) {
        self.rt.update(|s, _| s.updater = None);
        self.settle();
    }
}

#[test]
fn a_device_without_a_camera_never_asks_and_permission_decides_the_rest() {
    for access in [
        CameraAccess::NotAsked,
        CameraAccess::Restricted,
        CameraAccess::Denied,
        CameraAccess::Allowed,
    ] {
        assert_eq!(
            scan_start(false, access),
            ScanStart::Stop(ScanProblem::Unsupported)
        );
    }
    assert_eq!(scan_start(true, CameraAccess::NotAsked), ScanStart::Ask);
    assert_eq!(scan_start(true, CameraAccess::Allowed), ScanStart::Open);
    for access in [CameraAccess::Denied, CameraAccess::Restricted] {
        assert_eq!(
            scan_start(true, access),
            ScanStart::Stop(ScanProblem::Denied)
        );
    }
    // `AVAuthorizationStatus`, and anything newer counts as denied.
    assert_eq!(CameraAccess::from_status(0), CameraAccess::NotAsked);
    assert_eq!(CameraAccess::from_status(1), CameraAccess::Restricted);
    assert_eq!(CameraAccess::from_status(2), CameraAccess::Denied);
    assert_eq!(CameraAccess::from_status(3), CameraAccess::Allowed);
    assert_eq!(CameraAccess::from_status(9), CameraAccess::Denied);
}

#[test]
fn messages_are_the_web_ones_and_only_denial_leads_to_settings() {
    assert_eq!(ScanProblem::Unsupported.message(), UNSUPPORTED);
    assert_eq!(ScanProblem::Denied.message(), DENIED);
    assert_eq!(
        ScanProblem::Failed("the camera could not be opened").message(),
        "Could not scan: the camera could not be opened"
    );
    assert!(ScanProblem::needs_settings(DENIED));
    assert!(!ScanProblem::needs_settings(UNSUPPORTED));
}

#[test]
fn scanned_text_is_never_shown_by_debug() {
    let text = link("Studio", 300);
    let shown = format!("{:?}", scanned(&text));
    assert!(!shown.contains(CODE), "{shown}");
    assert!(!shown.contains("mahcode://"), "{shown}");
    assert!(ScannedText::new("  ".into()).is_none());
}

#[test]
fn the_button_and_the_words_about_scanning_exist_only_with_a_scanner() {
    let without = Harness::build("without", false);
    assert!(without.has(pair::DIALOG_KEY));
    assert!(!without.has(scan::SCAN_KEY));
    assert!(!without.tree().contains("Scan QR code"));
    assert!(!without.tree().contains("scan"), "{}", without.tree());
    assert!(without.tree().contains("shows."), "{}", without.tree());

    let with = Harness::new("with");
    assert!(with.has(scan::SCAN_KEY));
    assert!(with.tree().contains("Scan QR code"));
    assert!(with.tree().contains("scan"), "{}", with.tree());
    assert!(!with.tree().contains("shows."), "{}", with.tree());
    let button = with.rt.presented(scan::SCAN_KEY).unwrap().0;
    assert!(
        button[0] >= 0.0 && button[0] + button[2] <= PHONE.0 && button[2] > 200.0,
        "{button:?}"
    );
    // A platform where `State` starts without a scanner shows none.
    let (send, _requests) = mpsc::channel();
    assert!(State::new("Local".to_owned(), send).qr_scanner.is_none());
}

#[test]
fn a_scanned_link_opens_the_confirmation_and_pairs_only_on_pair() {
    let mut h = Harness::new("valid");
    h.press(scan::SCAN_KEY);
    assert_eq!(h.camera.opened(), 1);
    assert!(h.scanning());
    // One scanner at a time.
    h.press(scan::SCAN_KEY);
    assert_eq!(h.camera.opened(), 1);

    h.report(0, scanned(&link("Studio computer", 300)));
    assert!(matches!(h.step(), Some(PairStep::Confirm(ref l)) if l.name == "Studio computer"));
    assert!(h.has(pair::START_KEY));
    assert!(h.tree().contains("Studio computer"));
    assert!(!h.scanning());
    assert_eq!(h.camera.closed(), 1);
    let debug = format!("{:?}", h.rt.state.pairing);
    assert!(!debug.contains(CODE), "{debug}");
}

#[test]
fn an_expired_or_foreign_code_shows_the_message_of_the_link_step() {
    for (name, text) in [
        ("expired", link("Studio", -10)),
        ("foreign", "https://example.invalid/menu".to_owned()),
    ] {
        let expected = parse_pairing_link(&text, now_ms()).unwrap_err().message;
        let mut h = Harness::new(name);
        h.press(scan::SCAN_KEY);
        h.report(0, scanned(&text));
        assert_eq!(h.step(), Some(PairStep::Enter), "{name}");
        assert_eq!(h.error(), Some(expected), "{name}");
        assert!(h.has("pair-error"));
        assert!(!h.has(scan::SETTINGS_KEY));
        assert!(!h.scanning());
        // The next scan starts clean.
        h.press(scan::SCAN_KEY);
        assert_eq!(h.error(), None);
    }
}

#[test]
fn closing_the_scanner_is_not_an_error() {
    let mut h = Harness::new("close");
    h.press(scan::SCAN_KEY);
    h.report(0, ScanEvent::Closed);
    assert_eq!(h.step(), Some(PairStep::Enter));
    assert_eq!(h.error(), None);
    assert!(!h.scanning());
    h.press(scan::SCAN_KEY);
    assert_eq!(h.camera.opened(), 2);
}

#[test]
fn denied_access_offers_the_settings_and_a_missing_camera_does_not() {
    let mut h = Harness::new("denied");
    h.press(scan::SCAN_KEY);
    h.report(0, ScanEvent::Problem(ScanProblem::Denied));
    assert_eq!(h.error().as_deref(), Some(DENIED));
    h.press(scan::SETTINGS_KEY);
    assert_eq!(h.camera.settings.load(Ordering::SeqCst), 1);

    h.press(scan::SCAN_KEY);
    assert!(!h.has(scan::SETTINGS_KEY));
    h.report(1, ScanEvent::Problem(ScanProblem::Unsupported));
    assert_eq!(h.error().as_deref(), Some(UNSUPPORTED));
    assert!(!h.has(scan::SETTINGS_KEY));
    assert!(!h.scanning());
}

#[test]
fn a_late_result_does_nothing_once_the_window_is_closed() {
    let mut h = Harness::new("late");
    h.press(scan::SCAN_KEY);
    h.rt.update(|s, _| s.close_pairing());
    h.settle();
    assert_eq!(h.camera.closed(), 1);
    h.report(0, scanned(&link("Late", 300)));
    assert!(h.rt.state.pairing.is_none());

    // Nor in a window opened after it.
    h.rt.update(|s, _| s.open_pairing(None));
    h.settle();
    h.press(scan::SCAN_KEY);
    h.rt.update(|s, _| {
        s.close_pairing();
        s.open_pairing(None);
    });
    h.settle();
    h.report(1, scanned(&link("Later", 300)));
    assert_eq!(h.step(), Some(PairStep::Enter));
    assert_eq!(h.error(), None);
}

#[test]
fn a_link_opened_by_the_system_closes_the_scanner() {
    let mut h = Harness::new("url");
    h.press(scan::SCAN_KEY);
    let opened = link("From the camera app", 300);
    h.rt.update(move |s, _| assert!(s.open_pairing_url(&opened)));
    h.settle();
    assert_eq!(h.camera.closed(), 1);
    h.report(0, scanned(&link("Scanned", 300)));
    assert!(matches!(h.step(), Some(PairStep::Confirm(ref l)) if l.name == "From the camera app"));
}

#[test]
fn switching_the_server_closes_the_scanner_and_a_reconnect_does_not() {
    let mut h = Harness::new("switch");
    h.press(scan::SCAN_KEY);
    // The report keeps the updater it was made with.
    h.offline();
    h.rt.update(|s, _| assert!(s.reconnect()));
    h.settle();
    assert!(h.scanning());
    assert_eq!(h.camera.closed(), 0);

    h.rt.update(|s, _| {
        s.switch_server("s2");
    });
    h.settle();
    assert_eq!(h.rt.state.active_server_id.as_deref(), Some("s2"));
    assert!(!h.scanning());
    assert_eq!(h.camera.closed(), 1);
    h.report(0, scanned(&link("For the old server", 300)));
    assert_eq!(h.step(), Some(PairStep::Enter));
    assert_eq!(h.error(), None);
}

#[test]
fn a_phone_without_a_saved_server_gets_the_welcome_screen() {
    assert!(is_phone_os("ios"));
    assert!(is_phone_os("android"));
    for computer in ["macos", "linux", "windows"] {
        assert!(!is_phone_os(computer));
    }
    let mut list = ServerList::default();
    assert!(should_open_pairing_on_start(is_phone_os("ios"), &list));
    assert!(!should_open_pairing_on_start(is_phone_os("macos"), &list));
    list.servers.push(relay_server());
    assert!(!should_open_pairing_on_start(is_phone_os("ios"), &list));
}
