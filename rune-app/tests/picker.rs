//! The model picker in the headless runtime, and what a choice does to the next message.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::mpsc::{self, Receiver};

use mahcode_app::model::outbox::SendState;
use mahcode_app::model::overview::api::{Data, Want};
use mahcode_app::model::overview::types::Session;
use mahcode_app::model::overview::worker::Message as Answer;
use mahcode_app::model::socket::Incoming;
use mahcode_app::model::types::{Bot, Model, Page, SwitchPreview};
use mahcode_app::model::wire::Command;
use mahcode_app::ui::{self, Reply, Request, State};
use rune::{App, AppSpec, Env, Ime, Key, KeyEvent, Mods, Runtime};

fn model(id: &str, name: &str, efforts: &[&str]) -> Model {
    Model {
        id: id.into(),
        name: name.into(),
        provider: id.split('/').next().unwrap_or_default().into(),
        reasoning_efforts: efforts.iter().map(|e| (*e).to_owned()).collect(),
        ..Model::default()
    }
}

type Sent = Rc<RefCell<Vec<Command>>>;

fn state() -> (State, Receiver<Request>, Sent) {
    let (send, requests) = mpsc::channel();
    let mut state = State::new("test".into(), send);
    let sent = Sent::default();
    let wire = sent.clone();
    state.link = Some(Box::new(move |c| wire.borrow_mut().push(c)));
    state.apply(Reply::Bots(Ok(vec![Bot {
        id: "b1".into(),
        session_id: "s1".into(),
        name: "Gardener".into(),
        status: "idle".into(),
        selected_model: Some("claude-code/nova#medium".into()),
        ..Bot::default()
    }])));
    state.apply(Reply::Models(Ok(vec![
        model("claude-code/nova", "Nova Large", &["low", "medium", "high"]),
        model("claude-code/comet", "Comet", &["low", "medium", "high"]),
        model("lantern/ember", "Ember", &[]),
    ])));
    state.apply(Reply::Favorites(Ok(Vec::new())));
    state.live(Incoming::Up);
    state.select("b1");
    state.apply(Reply::Messages {
        session_id: "s1".into(),
        before: None,
        page: Ok(Page::default()),
    });
    requests.try_iter().for_each(drop);
    sent.borrow_mut().clear();
    (state, requests, sent)
}

struct Screen {
    rt: Runtime<State>,
    requests: Receiver<Request>,
}

impl Screen {
    fn new(size: (f32, f32)) -> Screen {
        let (state, requests, _) = state();
        let spec = AppSpec::without_init("test", size, ui::view);
        let rt = App::new(spec)
            .init(move || state)
            .headless_runtime(size, Env::new(true, 1.0));
        let mut screen = Screen { rt, requests };
        screen.settle();
        screen.rt.click("model");
        screen.settle();
        screen
    }

    fn settle(&mut self) {
        for _ in 0..60 {
            self.rt.frame(1.0 / 60.0);
        }
    }

    fn key(&mut self, key: Key, shift: bool) {
        self.rt.key(KeyEvent {
            key,
            mods: Mods {
                shift,
                ..Mods::default()
            },
        });
        self.settle();
    }

    fn type_text(&mut self, text: &str) {
        self.rt.ime(Ime::Commit(text.into()));
        self.settle();
    }

    fn model(&self) -> &str {
        self.rt.state.bots[0].selected_model.as_deref().unwrap()
    }

    fn asked(&mut self) -> Vec<Request> {
        self.requests.try_iter().collect()
    }
}

#[test]
fn arrows_and_return_choose_keeping_the_effort_and_the_focus_returns() {
    let mut s = Screen::new((1200.0, 800.0));
    assert_eq!(s.rt.focused_key().as_deref(), Some("picker-search"));
    assert!(s.rt.find("pick:claude-code/comet").is_some());
    s.asked();
    s.key(Key::Down, false);
    s.key(Key::Enter, false);
    assert!(!s.rt.state.picker.open);
    assert_eq!(s.model(), "claude-code/comet#medium");
    assert_eq!(s.rt.focused_key().as_deref(), Some("model"));
    assert!(matches!(
        s.asked().as_slice(),
        [Request::SetModel { model, strategy: None, .. }] if model == "claude-code/comet#medium"
    ));
}

#[test]
fn typing_searches_every_provider_and_escape_clears_then_closes() {
    let mut s = Screen::new((1200.0, 800.0));
    s.type_text("ember");
    assert_eq!(s.rt.state.picker.query(), "ember");
    assert!(s.rt.find("pick:lantern/ember").is_some());
    assert!(s.rt.find("pick:claude-code/comet").is_none());
    s.key(Key::Escape, false);
    assert!(s.rt.state.picker.open);
    assert_eq!(s.rt.state.picker.query(), "");
    s.key(Key::Escape, false);
    assert!(!s.rt.state.picker.open);
    assert_eq!(s.model(), "claude-code/nova#medium");
}

#[test]
fn left_moves_to_the_providers_and_shift_arrows_set_the_effort() {
    let mut s = Screen::new((1200.0, 800.0));
    s.key(Key::Right, true);
    assert_eq!(s.model(), "claude-code/nova#high");
    s.key(Key::Left, false);
    s.key(Key::Down, false);
    assert!(
        s.rt.find("pick:lantern/ember").is_some(),
        "the next provider"
    );
    assert!(s.rt.state.picker.open);
}

#[test]
fn a_click_chooses_and_a_star_only_pins() {
    let mut s = Screen::new((1200.0, 800.0));
    s.asked();
    s.rt.click("star:claude-code/comet");
    s.settle();
    assert!(s.rt.state.picker.open);
    assert_eq!(
        s.rt.state.favorites.as_deref(),
        Some(&["claude-code/comet".to_owned()][..])
    );
    assert!(matches!(
        s.asked().as_slice(),
        [Request::SetFavorites { .. }]
    ));
    s.rt.click("pick:claude-code/comet");
    s.settle();
    assert_eq!(s.model(), "claude-code/comet#medium");
}

#[test]
fn a_long_list_opens_at_the_model_in_use() {
    let mut s = Screen::new((1200.0, 800.0));
    s.key(Key::Escape, false);
    let mut many: Vec<Model> = (0..60)
        .map(|i| model(&format!("lantern/m{i:02}"), &format!("Model {i:02}"), &[]))
        .collect();
    many.push(model("lantern/last", "Last", &[]));
    s.rt.update(|state, _| {
        state.apply(Reply::Models(Ok(many)));
        state.bots[0].selected_model = Some("lantern/last".into());
    });
    s.settle();
    s.rt.click("model");
    s.settle();
    s.rt.click("pick:lantern/last");
    s.settle();
    assert!(
        !s.rt.state.picker.open,
        "the row was on screen to be clicked"
    );
}

#[test]
fn a_narrow_window_gets_a_full_width_sheet() {
    let mut s = Screen::new((390.0, 760.0));
    // The bots list comes first on a phone.
    if !s.rt.state.picker.open {
        s.rt.click("model");
        s.settle();
    }
    let (x, _) = s.rt.find("picker").expect("the sheet is up");
    assert!((x - 195.0).abs() < 1.0, "centred on the window: {x}");
}

fn question() -> SwitchPreview {
    SwitchPreview {
        required: true,
        model_label: "Comet".into(),
        summary_available: true,
        ..SwitchPreview::default()
    }
}

/// Sends "Water the ferns." and answers the check with `preview`.
fn send(state: &mut State, requests: &Receiver<Request>, preview: Result<SwitchPreview, String>) {
    state.draft = rune::TextEdit::new("Water the ferns.");
    state.send();
    let id = requests
        .try_iter()
        .find_map(|r| match r {
            Request::Preview { message_id, .. } => Some(message_id),
            _ => None,
        })
        .expect("the switch is checked first");
    state.apply(Reply::Preview {
        session_id: "s1".into(),
        message_id: id,
        preview,
    });
}

#[test]
fn a_message_goes_at_once_when_nothing_has_to_be_asked() {
    for preview in [Ok(SwitchPreview::default()), Err("offline".to_owned())] {
        let (mut state, requests, sent) = state();
        send(&mut state, &requests, preview);
        assert!(matches!(
            sent.borrow().as_slice(),
            [Command::SendMessage { .. }]
        ));
    }
}

#[test]
fn a_long_chat_asks_first_and_sends_after_the_answer() {
    let (mut state, requests, sent) = state();
    send(&mut state, &requests, Ok(question()));
    assert!(sent.borrow().is_empty());
    assert_eq!(state.outbox.items[0].state, SendState::Held);
    let confirm = |state: &mut State| {
        state.pick_strategy(false);
        let chat = state.chats.get_mut("s1").unwrap();
        chat.switch.as_mut().unwrap().submitting = true;
    };
    confirm(&mut state);
    state.apply(Reply::ModelSet {
        session_id: "s1".into(),
        model: "claude-code/nova#medium".into(),
        previous: None,
        strategy: Some("as_is"),
        result: Ok(()),
    });
    assert!(matches!(
        sent.borrow().as_slice(),
        [Command::SendMessage { .. }]
    ));
    assert!(state.chats["s1"].switch.is_none());
}

#[test]
fn cancelling_the_question_puts_the_message_back() {
    let (mut state, requests, sent) = state();
    send(&mut state, &requests, Ok(question()));
    state.cancel_switch();
    assert_eq!(state.draft.text, "Water the ferns.");
    assert!(state.outbox.items.is_empty());
    assert!(sent.borrow().is_empty());
}

#[test]
fn a_refused_choice_goes_back_and_says_so() {
    let (mut state, requests, _) = state();
    state.change_model("lantern/ember".into());
    let previous = match requests.try_iter().next() {
        Some(Request::SetModel { previous, .. }) => previous,
        other => panic!("{other:?}"),
    };
    state.apply(Reply::ModelSet {
        session_id: "s1".into(),
        model: "lantern/ember".into(),
        previous,
        strategy: None,
        result: Err("no".into()),
    });
    assert_eq!(
        state.bots[0].selected_model.as_deref(),
        Some("claude-code/nova#medium")
    );
    assert!(state.chats["s1"].failure.is_some());
}

#[test]
fn it_hangs_from_the_message_box_and_stays_inside_the_window() {
    // Wide with the overview beside the chat, medium, and low.
    for size in [(1440.0, 900.0), (1000.0, 800.0), (900.0, 420.0)] {
        let s = Screen::new(size);
        let rect = |key: &str| s.rt.presented(key).expect(key).0;
        let (picker, composer) = (rect("picker"), rect("composer-box"));
        assert!(
            (picker[0] - composer[0]).abs() < 1.0 && (picker[2] - composer[2]).abs() < 1.0,
            "{size:?}: {picker:?} {composer:?}"
        );
        assert!(
            picker[1] >= 0.0 && picker[1] + picker[3] <= composer[1],
            "{size:?}: {picker:?}"
        );
    }
}

#[test]
fn a_managed_session_changes_its_own_model_and_never_the_bots() {
    let (mut state, requests, _) = state();
    let session = Session {
        id: "m1".into(),
        owner_session_id: Some("s1".into()),
        ..Session::default()
    };
    state.apply_overview(Answer::Fetched(
        Want::Sessions,
        Ok(Data::Sessions(vec![session])),
    ));
    state.picker.open = true;
    state.open_managed("m1");
    assert!(!state.picker.open, "it closes with the chat");
    requests.try_iter().for_each(drop);
    state.change_model("lantern/ember".into());
    assert!(requests.try_iter().any(|r| matches!(
        r,
        Request::SetModel {
            ref session_id,
            ref model,
            ..
        } if session_id == "m1" && model == "lantern/ember"
    )));
    assert_eq!(
        state
            .overview
            .store
            .session("m1")
            .and_then(|s| s.selected_model.as_deref()),
        Some("lantern/ember")
    );
    assert_eq!(
        state.bots[0].selected_model.as_deref(),
        Some("claude-code/nova#medium")
    );
}
