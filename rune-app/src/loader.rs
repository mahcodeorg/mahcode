//! Reads what the view asks for, off the UI thread.

use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::time::{Duration, Instant};

use crate::model::source::Source;
use crate::ui::{Reply, Request, State};

/// How often the bots list is read again (running and unread state, and reconnecting).
const REFRESH: Duration = Duration::from_secs(5);

pub fn fetch(source: &Source, request: Request) -> Reply {
    match request {
        Request::Bots => Reply::Bots(source.bots()),
        Request::Access { bot_id, session_id } => Reply::Access {
            requests: source.access(&bot_id),
            session_id,
        },
        Request::Messages { session_id, before } => {
            let page = source.messages(&session_id, before.as_deref());
            Reply::Messages {
                session_id,
                before,
                page,
            }
        }
    }
}

/// Answers everything asked so far on this thread: for fixtures and tests.
pub fn serve_pending(state: &mut State, requests: &Receiver<Request>, source: &Source) {
    while let Ok(request) = requests.try_recv() {
        state.apply(fetch(source, request));
    }
}

/// Serves requests until the window is gone, refreshing the bots list in between. `deliver`
/// hands a reply to the UI thread.
pub fn run(source: Source, requests: Receiver<Request>, deliver: impl Fn(Reply)) {
    let mut shown = None;
    let mut due = Instant::now() + REFRESH;
    loop {
        let reply = match requests.recv_timeout(due.saturating_duration_since(Instant::now())) {
            Ok(request) => {
                let bots = request == Request::Bots;
                let reply = fetch(&source, request);
                if bots {
                    shown = None;
                }
                reply
            }
            Err(RecvTimeoutError::Disconnected) => return,
            Err(RecvTimeoutError::Timeout) => {
                due = Instant::now() + REFRESH;
                let bots = source.bots();
                // An unchanged answer must not redraw the window.
                if shown.as_ref() == Some(&bots) {
                    continue;
                }
                shown = Some(bots.clone());
                Reply::Bots(bots)
            }
        };
        deliver(reply);
    }
}
