//! Terminal event loop: crossterm event multiplexing with a tick stream.
//!
//! [`EventHandler`] runs a background tokio task that selects on
//! [`crossterm::event::EventStream`] (keyboard, mouse, resize) and a
//! [`tokio::time::interval`] tick, coalescing them into a single ordered
//! [`TuiEvent`] stream consumed by the TUI render loop. Dropping the handler
//! aborts the background task and closes the channel for clean shutdown.

use std::time::Duration;

use crate::TuiError;
use crossterm::event::{Event, EventStream, KeyEvent, MouseEvent};
use futures_util::stream::StreamExt;
use tokio::sync::mpsc;
use tokio::time;

/// Terminal events consumed by the TUI event loop.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TuiEvent {
    /// A key press or release from the terminal.
    Key(KeyEvent),
    /// A mouse event: click, scroll, or drag.
    Mouse(MouseEvent),
    /// A terminal resize to `columns` x `rows` cells.
    Resize(u16, u16),
    /// A scheduled tick from the handler's tick-rate interval.
    Tick,
    /// A bracketed-paste payload from the terminal (e.g. Cmd+V or a drag
    /// drop). Enabled by [`EnableBracketedPaste`](crossterm::event::EnableBracketedPaste)
    /// in [`crate::terminal::TerminalGuard`].
    Paste(String),
}

impl TuiEvent {
    /// Converts a crossterm [`Event`] into a [`TuiEvent`], returning `None` for
    /// events the TUI does not handle (focus, unknown sequences, plain mouse move).
    fn from_crossterm(event: Event) -> Option<Self> {
        match event {
            Event::Key(key) => Some(Self::Key(key)),
            Event::Mouse(mouse) => match mouse.kind {
                crossterm::event::MouseEventKind::Down(_)
                | crossterm::event::MouseEventKind::Up(_)
                | crossterm::event::MouseEventKind::Drag(_)
                | crossterm::event::MouseEventKind::ScrollUp
                | crossterm::event::MouseEventKind::ScrollDown => Some(Self::Mouse(mouse)),
                _ => None,
            },
            Event::Resize(columns, rows) => Some(Self::Resize(columns, rows)),
            Event::Paste(text) => Some(Self::Paste(text)),
            _ => None,
        }
    }
}

/// Drives the terminal event loop.
///
/// Constructing an [`EventHandler`] spawns a background task that multiplexes
/// crossterm's [`EventStream`] with a `tokio::time::interval` tick stream into
/// an internal MPSC channel. [`next`](Self::next) awaits the next coalesced
/// event. Dropping the handler aborts the background task, so the channel
/// closes and `next` returns a [`TuiError::Channel`] error — no leaked tasks,
/// no blocked callers.
pub struct EventHandler {
    rx: mpsc::UnboundedReceiver<TuiEvent>,
    buffered: Option<TuiEvent>,
    _abort: AbortGuard,
}

/// Cancels a spawned task when dropped, guaranteeing clean shutdown.
struct AbortGuard(tokio::task::AbortHandle);

impl Drop for AbortGuard {
    fn drop(&mut self) {
        self.0.abort();
    }
}

impl EventHandler {
    /// Starts the event loop with the given tick rate.
    ///
    /// The background task begins immediately; the first tick fires after one
    /// `tick_rate` interval.
    pub fn new(tick_rate: Duration) -> Result<Self, TuiError> {
        let (tx, rx) = mpsc::unbounded_channel();

        // `EventStream::new()` panics without a TTY on Unix, whereas on Windows
        // it may succeed even when stdin is redirected. Guard Windows explicitly
        // before calling `time::interval` (which requires an active runtime).
        #[cfg(windows)]
        if !std::io::IsTerminal::is_terminal(&std::io::stdin()) {
            return Err(TuiError::Crossterm(
                "crossterm event stream requires a controlling TTY".to_string(),
            ));
        }

        // `EventStream::new()` panics when there is no controlling TTY (e.g.
        // headless CI). Convert that into a regular error instead of panicking
        // at the library boundary.
        let mut stream = match std::panic::catch_unwind(EventStream::new) {
            Ok(stream) => stream,
            Err(_) => {
                return Err(TuiError::Crossterm(
                    "crossterm event stream requires a controlling TTY".to_string(),
                ));
            }
        };

        let mut interval = time::interval(tick_rate);

        let handle = tokio::task::spawn(async move {
            loop {
                tokio::select! {
                    maybe = stream.next() => match maybe {
                        Some(Ok(event)) => {
                            if let Some(evt) = TuiEvent::from_crossterm(event) {
                                let _ = tx.send(evt);
                            }
                        }
                        Some(Err(_)) | None => return,
                    },
                    _ = interval.tick() => {
                        let _ = tx.send(TuiEvent::Tick);
                    }
                }
            }
        });

        Ok(Self {
            rx,
            buffered: None,
            _abort: AbortGuard(handle.abort_handle()),
        })
    }

    /// Awaits the next terminal event.
    ///
    /// Returns [`TuiError::Channel`] once the handler has been dropped and the
    /// event channel has closed.
    pub async fn next(&mut self) -> Result<TuiEvent, TuiError> {
        if let Some(event) = self.buffered.take() {
            return Ok(event);
        }
        self.rx
            .recv()
            .await
            .ok_or_else(|| TuiError::Channel("event handler shut down".to_string()))
    }

    /// Attempts to read the next event synchronously without awaiting.
    ///
    /// Returns `Ok(Some(event))` if an event is buffered or waiting on the
    /// channel, `Ok(None)` if no events are pending, or [`TuiError::Channel`]
    /// if the channel has closed.
    pub fn try_next(&mut self) -> Result<Option<TuiEvent>, TuiError> {
        if let Some(event) = self.buffered.take() {
            return Ok(Some(event));
        }
        match self.rx.try_recv() {
            Ok(evt) => Ok(Some(evt)),
            Err(mpsc::error::TryRecvError::Empty) => Ok(None),
            Err(mpsc::error::TryRecvError::Disconnected) => {
                Err(TuiError::Channel("event handler shut down".to_string()))
            }
        }
    }

    /// Pushes an event back onto the front of the queue so the next call to
    /// [`next`](Self::next) or [`try_next`](Self::try_next) returns it.
    pub fn unget(&mut self, event: TuiEvent) {
        self.buffered = Some(event);
    }
}

#[cfg(test)]
#[path = "event_tests.rs"]
mod event_tests;
