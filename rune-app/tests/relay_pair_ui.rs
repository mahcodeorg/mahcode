//! Headless UI tests for the relay pairing dialog (`src/ui/servers/pair.rs`).

#[path = "relay_support/mod.rs"]
mod relay_support;

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver};
use std::time::{Duration, Instant};

use mahcode_app::connection::Updater;
use mahcode_app::loader;
use mahcode_app::model::auth::{AuthState, RELAY_REVOKED_MESSAGE, now_ms};
use mahcode_app::model::relay::PairingLink;
use mahcode_app::model::relay::proto::ids::b64url;
use mahcode_app::model::relay::proto::inner::Inner;
use mahcode_app::model::relay::proto::noise::{Purpose, generate_private_key, public_key};
use mahcode_app::model::servers::{Server, ServerList};
use mahcode_app::model::socket::Incoming;
use mahcode_app::model::source::Source;
use mahcode_app::model::wire::{Event, ServerMessage};
use mahcode_app::ui::servers::{bar, manage, pair};
use mahcode_app::ui::{self, PairStep, Reply, Request, State};
use relay_support::{FakeRelay, default_accept};
use rune::{App, AppSpec, Env, Key, KeyEvent, Mods, Runtime};
use serde_json::{Value, json};

const WIDE: (f32, f32) = (1200.0, 800.0);
const NARROW: (f32, f32) = (390.0, 760.0);
const TEST_MACHINE_ID: &str = "00112233445566778899aabbccddeeff";
const TEST_CODE: &str = "0123456789abcdef";

fn fixtures(name: &str) -> Source {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("relay_pair_ui_{name}"));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let bots = json!([
        {"id": "b1", "session_id": "s1", "name": "Gardener", "description": "Looks after plants",
         "icon": "avatar:201", "status": "idle"}
    ]);
    std::fs::write(dir.join("bots.json"), bots.to_string()).unwrap();
    std::fs::write(dir.join("m_s1.json"), json!([]).to_string()).unwrap();
    Source::Fixtures(dir)
}

fn local_server() -> Server {
    Server {
        id: "s1".into(),
        name: "Local".into(),
        base_url: "http://127.0.0.1:4040".into(),
        has_token: false,
        remember_token: false,
        extra: BTreeMap::new(),
    }
}

fn relay_server() -> Server {
    let mut extra = BTreeMap::new();
    extra.insert("kind".into(), Value::String("relay".into()));
    extra.insert(
        "relay_url".into(),
        Value::String("https://relay.example".into()),
    );
    Server {
        id: "s2".into(),
        name: "Office Mac (via relay)".into(),
        base_url: "https://relay.example/v1/connect/abc".into(),
        has_token: true,
        remember_token: true,
        extra,
    }
}

fn valid_link(name: &str, expires_in_secs: i64) -> String {
    let exp = (now_ms() / 1000) + expires_in_secs;
    let key = b64url(&public_key(&generate_private_key()));
    let encoded_name = url::form_urlencoded::byte_serialize(name.as_bytes()).collect::<String>();
    let relay = url::form_urlencoded::byte_serialize(b"https://relay.example").collect::<String>();
    format!(
        "mahcode://pair?v=1&relay={relay}&machine={TEST_MACHINE_ID}&name={encoded_name}&key={key}&code={TEST_CODE}&exp={exp}"
    )
}

fn sample_link(name: &str) -> PairingLink {
    let raw = valid_link(name, 300);
    mahcode_app::model::relay::parse_pairing_link(&raw, now_ms()).unwrap()
}

struct Harness {
    rt: Runtime<State>,
    requests: Receiver<Request>,
}

impl Harness {
    fn new(name: &str, size: (f32, f32), setup: impl FnOnce(&mut State)) -> Harness {
        let source = fixtures(name);
        let (send, requests) = mpsc::channel();
        let mut state = State::new(source.name(), send);
        state.servers.servers = vec![local_server(), relay_server()];
        state.servers.selected = Some("s1".into());
        state.active_server_id = Some("s1".into());
        state.online = true;
        state.retry();
        loader::serve_pending(&mut state, &requests, &source);
        setup(&mut state);
        let mut spec = AppSpec::without_init("relay-pair-ui-test", size, ui::view);
        spec.poll = Some(ui::poll);
        let app = App::new(spec);
        state.updater = Some(mahcode_app::connection::Updater::from_handle(app.handle()));
        let rt = app
            .init(move || state)
            .headless_runtime(size, Env::new(true, 1.0));
        let mut h = Harness { rt, requests };
        h.settle();
        h
    }

    fn settle(&mut self) {
        for _ in 0..30 {
            self.rt.frame(1.0 / 60.0);
        }
    }

    fn tree_text(&self) -> String {
        format!("{:?}", self.rt.accessibility_json())
    }

    fn has_key(&self, key: &str) -> bool {
        self.rt.presented(key).is_some()
    }

    fn press(&mut self, key: &str) -> bool {
        let existed = self.rt.presented(key).is_some();
        self.rt.click(key);
        self.settle();
        existed
    }

    fn enter(&mut self) {
        self.rt.key(KeyEvent {
            key: Key::Enter,
            mods: Mods::default(),
        });
        self.settle();
    }

    fn escape(&mut self) {
        self.rt.key(KeyEvent {
            key: Key::Escape,
            mods: Mods::default(),
        });
        self.settle();
    }

    fn assert_inside_window(&self, key: &str, size: (f32, f32)) {
        let Some(p) = self.rt.presented(key) else {
            panic!("missing element key={key}");
        };
        let r = p.0;
        assert!(
            r[0] >= -1.0
                && r[1] >= -1.0
                && r[0] + r[2] <= size.0 + 1.0
                && r[1] + r[3] <= size.1 + 1.0,
            "element {key} rect {r:?} extends outside window {size:?}"
        );
    }
}

#[test]
fn menu_and_manage_open_pairing_and_escape_returns_to_manage() {
    let mut h = Harness::new("triggers", WIDE, |_| {});

    // Server menu entry opens pairing dialog.
    assert!(h.press(bar::BAR_KEY));
    assert!(h.has_key("server-menu-pair"));
    assert!(h.press("server-menu-pair"));
    assert!(h.has_key(pair::DIALOG_KEY));
    assert!(h.rt.state.has_open_dialog());

    // Escape closes it and does not reopen Manage.
    h.escape();
    assert!(!h.has_key(pair::DIALOG_KEY));
    assert!(!h.has_key(manage::MANAGE_KEY));
    assert!(!h.rt.state.has_open_dialog());

    // Manage button opens pairing and closes Manage.
    h.rt.update(|s, _| s.open_manage_servers());
    h.settle();
    assert!(h.has_key(manage::PAIR_KEY));
    assert!(h.press(manage::PAIR_KEY));
    assert!(h.has_key(pair::DIALOG_KEY));
    assert!(!h.has_key(manage::MANAGE_KEY));

    // Closing before success goes back to Manage.
    h.escape();
    assert!(!h.has_key(pair::DIALOG_KEY));
    assert!(h.has_key(manage::MANAGE_KEY));

    // Closing after Success does NOT reopen Manage.
    assert!(h.press(manage::PAIR_KEY));
    h.rt.update(|s, _| {
        s.pairing
            .as_mut()
            .unwrap()
            .set_step_for_test(PairStep::Success {
                name: "Office Mac".into(),
            });
    });
    h.settle();
    assert!(h.press(pair::DONE_KEY));
    assert!(!h.has_key(pair::DIALOG_KEY));
    assert!(!h.has_key(manage::MANAGE_KEY));
}

#[test]
fn bad_link_shows_error_good_paste_goes_to_confirm_back_and_empty_name() {
    let mut h = Harness::new("flow", WIDE, |s| s.open_pairing(None));
    assert!(h.has_key(pair::DIALOG_KEY));

    // Bad link submitted shows error alert.
    h.rt.update(|s, _| {
        s.pairing.as_mut().unwrap().link_input.text = "not-a-link".into();
    });
    h.settle();
    assert!(h.press(pair::CONTINUE_KEY));
    let tree = h.tree_text();
    assert!(h.has_key("pair-error"), "{tree}");
    assert!(tree.contains("alert"), "{tree}");

    // Good link pasted goes straight to Confirm with name, relay and timer.
    let good = valid_link("Office Mac", 300);
    h.rt.click(pair::LINK_KEY);
    h.rt.update(move |s, _| {
        s.pairing.as_mut().unwrap().link_input.text = good;
        s.review_pairing_link();
    });
    h.settle();
    let confirm_tree = h.tree_text();
    assert!(confirm_tree.contains("Office Mac"), "{confirm_tree}");
    assert!(confirm_tree.contains("via relay.example"), "{confirm_tree}");
    assert!(confirm_tree.contains("Link expires in "), "{confirm_tree}");

    // Empty name cannot start pairing.
    h.rt.update(|s, _| {
        s.pairing.as_mut().unwrap().device_name.text.clear();
    });
    h.settle();
    assert!(h.press(pair::START_KEY));
    assert!(matches!(
        h.rt.state.pairing.as_ref().map(|f| &f.step),
        Some(PairStep::Confirm(_))
    ));

    // Back returns to Enter and clears the link.
    assert!(h.press(pair::BACK_KEY));
    assert!(matches!(
        h.rt.state.pairing.as_ref().map(|f| &f.step),
        Some(PairStep::Enter)
    ));
    assert!(
        h.rt.state
            .pairing
            .as_ref()
            .unwrap()
            .link_input
            .text
            .is_empty()
    );
}

#[test]
fn enter_in_the_fields_goes_on() {
    let mut h = Harness::new("enter", WIDE, |s| s.open_pairing(None));
    h.rt.click(pair::LINK_KEY);
    h.rt.update(|s, _| s.pairing.as_mut().unwrap().link_input.text = "not-a-link".into());
    h.enter();
    assert!(h.has_key("pair-error"), "{}", h.tree_text());

    // An expired link, so that nothing connects: Enter in the name field must reach the start.
    h.rt.update(|s, _| {
        let mut link = sample_link("Office Mac");
        link.expires_at = 0;
        let flow = s.pairing.as_mut().unwrap();
        flow.set_step_for_test(PairStep::Confirm(link));
        flow.device_name.text = "Linux computer".into();
    });
    h.settle();
    h.rt.click(pair::NAME_KEY);
    h.enter();
    assert!(matches!(
        h.rt.state.pairing.as_ref().map(|f| &f.step),
        Some(PairStep::Failed { .. })
    ));
}

#[test]
fn all_steps_fit_wide_and_narrow_and_have_no_layer_effects() {
    let long_name = "W".repeat(64);
    for (label, size, machine_name) in [
        ("wide", WIDE, "Office Mac"),
        ("narrow", NARROW, "Office Mac"),
        ("narrow_long", NARROW, long_name.as_str()),
    ] {
        let mut h = Harness::new(&format!("steps_{label}"), size, |s| s.open_pairing(None));
        let link = sample_link(machine_name);

        let steps = vec![
            ("enter", PairStep::Enter, "mahcode relay pair"),
            (
                "confirm",
                PairStep::Confirm(link.clone()),
                "Only continue if you started this pairing yourself on that computer.",
            ),
            (
                "connecting",
                PairStep::Connecting(link.clone()),
                "Connecting securely to ",
            ),
            (
                "approve",
                PairStep::Approve {
                    link: link.clone(),
                    sas: "123456".into(),
                    fingerprint: "ABCD-1234-EF56".into(),
                },
                "Code 1 2 3 4 5 6",
            ),
            (
                "success",
                PairStep::Success {
                    name: machine_name.to_owned(),
                },
                "Paired with ",
            ),
            (
                "failed",
                PairStep::Failed {
                    message: "Pairing was rejected on your computer.".into(),
                },
                "Use another link",
            ),
        ];

        let mut layer_failures = Vec::new();
        for (step_name, step, needle) in steps {
            let is_approve = matches!(step, PairStep::Approve { .. });
            h.rt.update(|s, _| {
                s.pairing.as_mut().unwrap().set_step_for_test(step);
            });
            h.settle();
            h.assert_inside_window(pair::DIALOG_KEY, size);
            let tree = h.tree_text();
            assert!(
                tree.contains(needle),
                "{label}/{step_name}: missing {needle:?} in {tree}"
            );
            if is_approve {
                h.assert_inside_window("pair-sas-code", size);
                assert!(tree.contains("Code 1 2 3 4 5 6"), "{tree}");
            }
            if h.rt.has_layer_effects_in_chunks() {
                layer_failures.push(format!("{label}/{step_name}"));
            }
        }
        assert!(
            layer_failures.is_empty(),
            "unexpected layer effects in chunks: {layer_failures:?}"
        );
    }
}

#[test]
fn clock_ticks_during_pairing_and_stops_after_close() {
    let mut h = Harness::new("clock", WIDE, |s| {
        s.open_pairing(Some(valid_link("Office Mac", 300)));
    });
    assert!(h.rt.state.has_running_clock());
    let before = h.rt.state.clock_tick;
    // Advance past one 1-second timer tick.
    for _ in 0..70 {
        h.rt.frame(1.0 / 60.0);
    }
    assert!(
        h.rt.state.clock_tick > before,
        "expected shared 1 s clock to advance while countdown is visible"
    );

    h.escape();
    assert!(!h.rt.state.has_running_clock());
}

#[test]
fn revoked_relay_notice_shows_pair_again_link() {
    let mut h = Harness::new("revoked", WIDE, |s| {
        s.select("b1");
        s.active_server_id = Some("s2".into());
        s.auth = AuthState::TokenRejected;
    });
    let tree = h.tree_text();
    assert!(tree.contains(RELAY_REVOKED_MESSAGE), "{tree}");
    assert!(h.has_key("auth-pair-again"));
    assert!(h.press("auth-pair-again"));
    assert!(h.has_key(pair::DIALOG_KEY));
}

#[test]
fn pairing_url_can_arrive_before_the_first_frame_or_while_connected() {
    let mut h = Harness::new("incoming-start", NARROW, |s| {
        s.bots_loaded = false;
        assert!(s.open_pairing_url(&valid_link("Studio computer", 300)));
    });
    assert!(h.has_key(pair::DIALOG_KEY));
    assert!(h.tree_text().contains("Studio computer"));
    h.rt.update(|s, _| {
        assert_eq!(s.active_server_id.as_deref(), Some("s1"));
        assert_eq!(s.servers.servers.len(), 2);
        s.bots_loaded = true;
        s.focused = false;
        s.open_manage_servers();
        let url = valid_link("Second computer", 300);
        assert!(s.open_pairing_url(&url));
        s.pairing.as_mut().unwrap().device_name.text = "My phone".into();
        assert!(s.open_pairing_url(&url));
        assert_eq!(s.pairing.as_ref().unwrap().device_name.text, "My phone");
        assert!(s.online);
    });
    h.settle();
    assert!(h.tree_text().contains("Second computer"));
    assert!(!h.tree_text().contains("Studio computer"));
    assert!(!format!("{:?}", h.rt.state.pairing).contains(TEST_CODE));

    h.escape();
    assert!(h.rt.state.servers_ui.manage_open);
    h.rt.update(|s, _| {
        s.servers_ui.manage_open = false;
        s.open_memories_page();
        s.onboarding.open = true;
        assert!(s.open_pairing_url(&valid_link("Third computer", 300)));
    });
    h.settle();
    assert!(h.tree_text().contains("Third computer"));
    h.escape();
    assert!(h.rt.state.onboarding.open);
    assert_eq!(h.rt.state.active_page, ui::ActivePage::Memories);
}

#[test]
fn pairing_url_preserves_parser_messages_and_ignores_other_destinations() {
    let mut h = Harness::new("incoming-errors", NARROW, |_| {});
    h.rt.update(|s, _| {
        for url in [
            "https://pair?relay=x",
            "mahcode://other",
            "mahcode://pairing",
            "mahcode://pair#other",
        ] {
            assert!(!s.open_pairing_url(url));
        }
        assert!(s.pairing.is_none());
        assert!(s.open_pairing_url(" MAHCODE://PAIR/ "));
        let flow = s.pairing.as_ref().unwrap();
        assert!(matches!(flow.step, PairStep::Enter));
        assert_eq!(
            flow.error.as_deref(),
            Some("Not a mahcode pairing link (mahcode://pair?…).")
        );

        assert!(s.open_pairing_url(&valid_link("Expired", -5)));
        let flow = s.pairing.as_ref().unwrap();
        assert!(matches!(flow.step, PairStep::Enter));
        assert_eq!(
            flow.error.as_deref(),
            Some("This pairing link has expired. Start a new pairing on your computer.")
        );
    });
    h.settle();
    assert!(h.tree_text().contains("This pairing link has expired"));
}

/// A relay that approves every pairing request as a computer called `machine_name`.
fn approving_relay(machine_name: &'static str) -> FakeRelay {
    FakeRelay::start(
        Purpose::Pair,
        TEST_MACHINE_ID,
        default_accept(),
        None,
        Arc::new(move |msg, peer| {
            if let Inner::PairRequest { .. } = msg {
                let _ = peer.send(&Inner::PairStatus {
                    status: "waiting_approval".into(),
                });
                let _ = peer.send(&Inner::PairResult {
                    status: "approved".into(),
                    device_id: Some("dev-123".into()),
                    client_token: Some("tok-123".into()),
                    machine_id: Some(TEST_MACHINE_ID.into()),
                    machine_name: Some(machine_name.into()),
                });
            }
        }),
    )
}

/// A relay that takes the request and never answers.
fn silent_relay() -> FakeRelay {
    FakeRelay::start(
        Purpose::Pair,
        TEST_MACHINE_ID,
        default_accept(),
        None,
        Arc::new(|_, _| {}),
    )
}

fn link_to(relay: &FakeRelay, name: &str) -> String {
    let exp = (now_ms() / 1000) + 300;
    let key = b64url(&relay.daemon_public);
    let encode = |s: &str| url::form_urlencoded::byte_serialize(s.as_bytes()).collect::<String>();
    format!(
        "mahcode://pair?v=1&relay={}&machine={TEST_MACHINE_ID}&name={}&key={key}&code={TEST_CODE}&exp={exp}",
        encode(&relay.url),
        encode(name)
    )
}

fn step(h: &Harness) -> Option<&PairStep> {
    h.rt.state.pairing.as_ref().map(|flow| &flow.step)
}

#[test]
fn pairing_url_on_first_start_confirms_and_closing_returns_to_the_first_screen() {
    let mut h = Harness::new("first-start", NARROW, |s| {
        s.servers = ServerList::default();
        s.active_server_id = s.servers.selected.clone();
        s.bots.clear();
        s.bots_loaded = false;
        s.online = false;
        s.apply(Reply::Bots(Err("connection refused".to_owned())));
        // A phone opens the blank pairing screen by itself on first start.
        s.open_pairing(None);
    });
    h.rt.update(|s, _| {
        assert!(s.open_pairing_url(&valid_link("Studio computer", 300)));
    });
    h.settle();
    assert!(h.has_key(pair::DIALOG_KEY));
    assert!(matches!(step(&h), Some(PairStep::Confirm(_))));
    assert!(h.tree_text().contains("Studio computer"));

    assert!(h.press(pair::BACK_KEY));
    assert!(matches!(step(&h), Some(PairStep::Enter)));
    h.escape();
    assert!(h.rt.state.pairing.is_none());
    assert!(!h.has_key(pair::DIALOG_KEY));
    assert!(h.has_key("unreachable"), "{}", h.tree_text());
    assert_eq!(h.rt.state.servers.servers.len(), 1);
}

#[test]
fn pairing_url_alone_starts_nothing_until_pair_is_pressed() {
    let relay = silent_relay();
    let mut h = Harness::new("url-alone", WIDE, |_| {});
    let url = link_to(&relay, "Studio computer");
    h.rt.update(move |s, _| assert!(s.open_pairing_url(&url)));
    h.settle();
    // An attempt would have reached the local relay well within this time.
    std::thread::sleep(Duration::from_millis(500));
    h.settle();
    assert!(matches!(step(&h), Some(PairStep::Confirm(_))));
    assert_eq!(relay.connection_count(), 0);
    assert!(h.requests.try_iter().next().is_none());

    assert!(h.press(pair::START_KEY));
    assert!(matches!(step(&h), Some(PairStep::Connecting(_))));
    let deadline = Instant::now() + Duration::from_secs(5);
    while relay.connection_count() == 0 && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(relay.connection_count(), 1);
}

#[test]
fn nothing_under_the_pairing_dialog_is_marked_read_until_it_closes() {
    let mut h = Harness::new("unread", WIDE, |_| {});
    h.rt.update(|s, _| {
        s.select("b1");
    });
    h.settle();
    let _ = h.requests.try_iter().count();
    h.rt.update(|s, _| {
        s.marks_read = true;
        s.focused = true;
        assert!(s.open_pairing_url(&valid_link("Studio computer", 300)));
        s.bots[0].unread = true;
        s.live(Incoming::Messages(vec![ServerMessage::Event(
            Event::MessageAdded {
                session_id: "s1".into(),
                message_id: "msg-1".into(),
                role: "assistant".into(),
                content: "hi".into(),
            },
        )]));
        s.set_focused(true);
    });
    h.settle();
    assert!(h.rt.state.bots[0].unread);
    assert!(
        !h.requests
            .try_iter()
            .any(|r| matches!(r, Request::MarkRead { .. }))
    );

    h.escape();
    assert!(h.rt.state.pairing.is_none());
    assert!(!h.rt.state.bots[0].unread);
    assert!(
        h.requests
            .try_iter()
            .any(|r| matches!(r, Request::MarkRead { .. }))
    );
}

#[test]
fn late_answers_of_a_replaced_attempt_change_neither_the_dialog_nor_the_servers() {
    const PATIENCE: Duration = Duration::from_secs(5);
    let first = approving_relay("First computer");
    let second = silent_relay();

    for replace in [false, true] {
        let mut h = Harness::new(&format!("late-{replace}"), WIDE, |_| {});
        // Hold what the pairing thread reports, to deliver it at a chosen moment.
        let (send, answers) = mpsc::channel();
        let url = link_to(&first, "First computer");
        h.rt.update(move |s, _| {
            s.updater = Some(Updater::from_fn(move |update| {
                let _ = send.send(update);
            }));
            assert!(s.open_pairing_url(&url));
            s.begin_pairing();
        });
        let waiting = answers.recv_timeout(PATIENCE).expect("waiting approval");
        let approved = answers.recv_timeout(PATIENCE).expect("approval");

        if !replace {
            // Control: the same two answers do pair when nothing replaced the attempt.
            h.rt.update(|s, tx| {
                waiting(s, Some(&mut *tx));
                approved(s, Some(tx));
            });
            assert!(matches!(step(&h), Some(PairStep::Success { .. })));
            assert_eq!(h.rt.state.servers.servers.len(), 3);
            continue;
        }

        let url = link_to(&second, "Second computer");
        h.rt.update(move |s, tx| {
            assert!(s.open_pairing_url(&url));
            waiting(s, Some(tx));
        });
        assert!(
            matches!(step(&h), Some(PairStep::Confirm(link)) if link.name == "Second computer")
        );

        h.rt.update(|s, tx| {
            s.begin_pairing();
            approved(s, Some(tx));
        });
        assert!(
            matches!(step(&h), Some(PairStep::Connecting(link)) if link.name == "Second computer")
        );
        assert_eq!(h.rt.state.servers.servers.len(), 2);
        assert!(h.rt.state.session_tokens.is_empty());
        assert_eq!(h.rt.state.active_server_id.as_deref(), Some("s1"));
    }
}
