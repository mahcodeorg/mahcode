use std::sync::mpsc::{self, Receiver};

use mahcode_app::model::actions::{Command, Outcome};
use mahcode_app::model::handoff::{HandoffPreference, StreamEvent};
use mahcode_app::model::overview::api::{Data, Want};
use mahcode_app::model::overview::types::Session;
use mahcode_app::model::overview::worker::Message as Answer;
use mahcode_app::model::socket::Incoming;
use mahcode_app::model::types::{Bot, Model, Page};
use mahcode_app::model::wire::{Event, ServerMessage};
use mahcode_app::ui::{self, Reply, Request, State};
use rune::{App, AppSpec, Env, Runtime};

pub const NATIVE: &str = "lantern/ember";
pub const OTHER: &str = "lantern/comet";
pub const CLI: &str = "claude-code/sonnet";

pub struct Desk {
    pub state: State,
    pub requests: Receiver<Request>,
    pub commands: Receiver<Command>,
}

pub fn session(id: &str, title: &str) -> Session {
    Session {
        id: id.into(),
        owner_session_id: Some("s1".into()),
        title: Some(title.into()),
        status: "idle".into(),
        selected_model: Some(NATIVE.into()),
        ..Session::default()
    }
}

pub fn listed(state: &mut State, sessions: Vec<Session>) {
    state.apply_overview(Answer::Fetched(
        Want::Sessions,
        Ok(Data::Sessions(sessions)),
    ));
}

/// Two bots and a managed session, the first bot's chat open and online.
pub fn desk() -> Desk {
    let (send, requests) = mpsc::channel();
    let mut state = State::new("test".into(), send);
    state.link = Some(Box::new(|_| {}));
    let bot = |id: &str, session: &str, name: &str| Bot {
        id: id.into(),
        session_id: session.into(),
        name: name.into(),
        status: "idle".into(),
        selected_model: Some(CLI.into()),
        ..Bot::default()
    };
    state.apply(Reply::Bots(Ok(vec![
        bot("b1", "s1", "Gardener"),
        bot("b2", "s2", "Waterer"),
    ])));
    state.apply(Reply::Models(Ok([CLI, NATIVE, OTHER]
        .into_iter()
        .map(|id| Model {
            id: id.into(),
            name: id.into(),
            provider: id.split('/').next().unwrap().into(),
            ..Model::default()
        })
        .collect())));
    listed(&mut state, vec![session("m1", "Worker")]);
    state.live(Incoming::Up);
    state.select("b1");
    state.apply(Reply::Messages {
        session_id: "s1".into(),
        before: None,
        page: Ok(Page::default()),
    });
    let (tx, commands) = mpsc::channel();
    state.connect_actions(tx);
    requests.try_iter().for_each(drop);
    Desk {
        state,
        requests,
        commands,
    }
}

/// The ticket of the dialog's question about the utility model.
pub fn ticket(requests: &Receiver<Request>) -> u64 {
    requests
        .try_iter()
        .filter_map(|r| match r {
            Request::HandoffModel { ticket, .. } => Some(ticket),
            _ => None,
        })
        .last()
        .expect("the dialog asks which utility model the chat uses")
}

pub fn preference(state: &mut State, ticket: u64, model: Option<&str>, section: Option<&str>) {
    state.apply(Reply::HandoffModel {
        ticket,
        result: Ok(HandoffPreference {
            model: model.map(str::to_owned),
            section: section.map(str::to_owned),
        }),
    });
}

/// Opens the dialog, answers it and confirms; the run's number.
pub fn start(desk: &mut Desk, override_current: bool) -> u64 {
    desk.state.open_handoff();
    let ticket = ticket(&desk.requests);
    preference(&mut desk.state, ticket, None, None);
    if override_current {
        desk.state.toggle_handoff_override();
    }
    desk.state.confirm_handoff();
    seq_of(desk.commands.try_recv().expect("the run is started"))
}

pub fn stream(state: &mut State, seq: u64, event: StreamEvent) {
    state.apply_action(Outcome::Handoff {
        session_id: "s1".into(),
        seq,
        event,
    });
}

pub fn done(state: &mut State, seq: u64, id: &str) {
    stream(
        state,
        seq,
        StreamEvent::Done {
            session: Box::new(session(id, "Handoff: Gardener")),
        },
    );
}

pub fn emit(state: &mut State, event: Event) {
    state.live(Incoming::Messages(vec![ServerMessage::Event(event)]));
}

pub fn elsewhere(session: &str, override_current: bool) -> Event {
    Event::SessionHandoffStarted {
        session_id: session.into(),
        model: OTHER.into(),
        override_current,
    }
}

/// The whole app, drawn.
pub struct Screen {
    pub rt: Runtime<State>,
    pub requests: Receiver<Request>,
    pub commands: Receiver<Command>,
}

impl Screen {
    pub fn new(size: (f32, f32)) -> Screen {
        let Desk {
            state,
            requests,
            commands,
        } = desk();
        let mut spec = AppSpec::without_init("test", size, ui::view);
        spec.poll = Some(ui::poll);
        let rt = App::new(spec)
            .init(move || state)
            .headless_runtime(size, Env::new(true, 1.0));
        let mut screen = Screen {
            rt,
            requests,
            commands,
        };
        screen.settle();
        screen
    }

    pub fn settle(&mut self) {
        for _ in 0..60 {
            self.rt.frame(1.0 / 60.0);
        }
    }

    pub fn update(&mut self, f: impl FnOnce(&mut State)) {
        self.rt.update(|s, _| f(s));
        self.settle();
    }

    pub fn click(&mut self, key: &str) {
        self.rt.click(key);
        self.settle();
    }

    pub fn shows(&self, key: &str) -> bool {
        self.rt.presented(key).is_some_and(|(r, _)| r[3] > 0.0)
    }

    pub fn words(&self) -> String {
        self.rt
            .elements()
            .iter()
            .flat_map(|e| [e.text.clone(), e.label.clone()])
            .flatten()
            .collect::<Vec<_>>()
            .join("\n")
    }

    /// Types `/handoff` in the box and sends it.
    pub fn command(&mut self) {
        self.rt.update(|s, tx| {
            s.draft = rune::TextEdit::new("/handoff");
            s.send_and_follow(tx);
        });
        self.settle();
    }
}

pub fn seq_of(command: Command) -> u64 {
    let Command::Handoff { seq, .. } = command else {
        panic!("not a handoff: {command:?}");
    };
    seq
}
