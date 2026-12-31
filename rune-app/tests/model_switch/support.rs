use std::cell::RefCell;
use std::rc::Rc;
use std::sync::mpsc::{self, Receiver};

use mahcode_app::model::overview::api::{Data, Want};
use mahcode_app::model::overview::types::Session;
use mahcode_app::model::overview::worker::Message as Answer;
use mahcode_app::model::socket::Incoming;
use mahcode_app::model::types::{Bot, Model, Page, SwitchPreview};
use mahcode_app::model::wire::{Command, Event, ServerMessage};
use mahcode_app::ui::{self, Reply, Request, State};
use rune::{App, AppSpec, Env, Key, KeyEvent, Mods, Runtime};

pub const MODEL: &str = "lantern/ember";
pub const TEXT: &str = "Water the ferns.";

pub type Sent = Rc<RefCell<Vec<Command>>>;

pub fn bot(id: &str, session: &str, name: &str) -> Bot {
    Bot {
        id: id.into(),
        session_id: session.into(),
        name: name.into(),
        status: "idle".into(),
        selected_model: Some(MODEL.into()),
        ..Bot::default()
    }
}

/// Two bots and one managed session, the first bot's chat open.
pub fn state() -> (State, Receiver<Request>, Sent) {
    let (send, requests) = mpsc::channel();
    let mut state = State::new("test".into(), send);
    let sent = Sent::default();
    let wire = sent.clone();
    state.link = Some(Box::new(move |c| wire.borrow_mut().push(c)));
    state.apply(Reply::Bots(Ok(vec![
        bot("b1", "s1", "Gardener"),
        bot("b2", "s2", "Waterer"),
    ])));
    state.apply(Reply::Models(Ok(["lantern/ember", "lantern/comet"]
        .into_iter()
        .map(|id| Model {
            id: id.into(),
            name: id.into(),
            provider: "lantern".into(),
            ..Model::default()
        })
        .collect())));
    state.apply(Reply::Favorites(Ok(Vec::new())));
    state.apply_overview(Answer::Fetched(
        Want::Sessions,
        Ok(Data::Sessions(vec![Session {
            id: "m1".into(),
            owner_session_id: Some("s1".into()),
            title: Some("Worker".into()),
            status: "idle".into(),
            selected_model: Some(MODEL.into()),
            ..Session::default()
        }])),
    ));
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

pub fn question() -> SwitchPreview {
    SwitchPreview {
        required: true,
        model_label: "Comet (lantern/comet)".into(),
        messages: 420,
        carried: 180,
        omitted: 240,
        summary_available: true,
    }
}

/// The id of the message the app is asking the daemon about.
pub fn asked(requests: &Receiver<Request>) -> String {
    requests
        .try_iter()
        .find_map(|r| match r {
            Request::Preview { message_id, .. } => Some(message_id),
            _ => None,
        })
        .expect("the switch is checked first")
}

pub fn answer(state: &mut State, id: String, preview: Result<SwitchPreview, String>) {
    state.apply(Reply::Preview {
        session_id: "s1".into(),
        message_id: id,
        preview,
    });
}

/// Sends [`TEXT`] in the open chat and answers the check with `preview`.
pub fn send(state: &mut State, requests: &Receiver<Request>, preview: SwitchPreview) {
    state.draft = rune::TextEdit::new(TEXT);
    state.send();
    let id = asked(requests);
    answer(state, id, Ok(preview));
}

pub fn saved(state: &mut State, result: Result<(), String>) {
    state.apply(Reply::ModelSet {
        session_id: "s1".into(),
        model: MODEL.into(),
        previous: None,
        strategy: Some("summarize"),
        result,
    });
}

pub fn emit(state: &mut State, event: Event) {
    state.live(Incoming::Messages(vec![ServerMessage::Event(event)]));
}

pub fn started(session: &str) -> Event {
    Event::SessionMigrationStarted {
        session_id: session.into(),
        headline: Some("Summarizing the earlier conversation…".into()),
    }
}

pub fn messages_sent(sent: &Sent) -> usize {
    sent.borrow()
        .iter()
        .filter(|c| matches!(c, Command::SendMessage { .. } | Command::Steer { .. }))
        .count()
}

pub struct Screen {
    pub rt: Runtime<State>,
    pub requests: Receiver<Request>,
    pub sent: std::sync::Arc<std::sync::Mutex<Vec<Command>>>,
}

impl Screen {
    pub fn new(size: (f32, f32)) -> Screen {
        let (mut state, requests, _) = state();
        let sent = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let wire = sent.clone();
        state.link = Some(Box::new(move |c| wire.lock().unwrap().push(c)));
        let mut spec = AppSpec::without_init("test", size, ui::view);
        spec.poll = Some(ui::poll);
        let rt = App::new(spec)
            .init(move || state)
            .headless_runtime(size, Env::new(true, 1.0));
        let mut screen = Screen { rt, requests, sent };
        screen.settle();
        screen
    }

    pub fn settle(&mut self) {
        for _ in 0..60 {
            self.rt.frame(1.0 / 60.0);
        }
    }

    pub fn ask(&mut self, preview: SwitchPreview) {
        let requests = &self.requests;
        self.rt.update(|s, _| send(s, requests, preview));
        self.settle();
    }

    pub fn update(&mut self, f: impl FnOnce(&mut State)) {
        self.rt.update(|s, _| f(s));
        self.settle();
    }

    pub fn key(&mut self, key: Key) {
        self.rt.key(KeyEvent {
            key,
            mods: Mods::default(),
        });
        self.settle();
    }

    pub fn click(&mut self, key: &str) {
        self.rt.click(key);
        self.settle();
    }

    pub fn focused(&self) -> String {
        self.rt.focused_key().unwrap_or_default().to_owned()
    }

    pub fn shows(&self, key: &str) -> bool {
        self.rt.presented(key).is_some_and(|(r, _)| r[3] > 0.0)
    }

    /// Every word and label on screen.
    pub fn words(&self) -> String {
        self.rt
            .elements()
            .iter()
            .flat_map(|e| [e.text.clone(), e.label.clone()])
            .flatten()
            .collect::<Vec<_>>()
            .join("\n")
    }

    /// The strategies asked of the daemon so far.
    pub fn strategies(&self) -> Vec<&'static str> {
        self.requests
            .try_iter()
            .filter_map(|r| match r {
                Request::SetModel { strategy, .. } => strategy,
                _ => None,
            })
            .collect()
    }
}
