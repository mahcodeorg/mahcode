//! Unit tests for the terminal event loop.
//!
//! Tests live in this sibling file per the project's mandatory test-separation
//! rule: never at the bottom of `event.rs`.

use super::*;

use std::io::IsTerminal;
use std::time::Duration;

use crossterm::event::{KeyCode, KeyEvent, KeyEventKind, KeyEventState, KeyModifiers, MouseButton};
use tokio::time::timeout;

fn press_key(code: KeyCode) -> KeyEvent {
    KeyEvent {
        code,
        modifiers: KeyModifiers::NONE,
        kind: KeyEventKind::Press,
        state: KeyEventState::NONE,
    }
}

#[test]
fn tui_event_variants_construct_and_match() {
    let key = TuiEvent::Key(press_key(KeyCode::Char('q')));
    assert!(matches!(key, TuiEvent::Key(ref k) if k.code == KeyCode::Char('q')));

    let mouse = TuiEvent::Mouse(crossterm::event::MouseEvent {
        kind: crossterm::event::MouseEventKind::Down(MouseButton::Left),
        column: 10,
        row: 3,
        modifiers: KeyModifiers::NONE,
    });
    assert!(matches!(mouse, TuiEvent::Mouse(_)));

    let resize = TuiEvent::Resize(120, 40);
    assert!(matches!(resize, TuiEvent::Resize(120, 40)));

    let tick = TuiEvent::Tick;
    assert!(matches!(tick, TuiEvent::Tick));
}

#[test]
fn crossterm_events_map_to_tui_events() {
    assert!(matches!(
        TuiEvent::from_crossterm(crossterm::event::Event::Key(press_key(KeyCode::Esc))),
        Some(TuiEvent::Key(_))
    ));
    assert!(matches!(
        TuiEvent::from_crossterm(crossterm::event::Event::Resize(80, 24)),
        Some(TuiEvent::Resize(80, 24))
    ));
    assert!(matches!(
        TuiEvent::from_crossterm(crossterm::event::Event::Paste("hello, world".into())),
        Some(TuiEvent::Paste(text)) if text == "hello, world"
    ));

    // Events the TUI does not handle map to None.
    assert_eq!(
        TuiEvent::from_crossterm(crossterm::event::Event::FocusGained),
        None
    );
    assert_eq!(
        TuiEvent::from_crossterm(crossterm::event::Event::FocusLost),
        None
    );

    // Plain mouse movement is dropped to prevent CPU churn and lag.
    let move_mouse = crossterm::event::MouseEvent {
        kind: crossterm::event::MouseEventKind::Moved,
        column: 5,
        row: 5,
        modifiers: KeyModifiers::NONE,
    };
    assert_eq!(
        TuiEvent::from_crossterm(crossterm::event::Event::Mouse(move_mouse)),
        None
    );

    // Clicks, drags, and scrolls are forwarded.
    for kind in [
        crossterm::event::MouseEventKind::Down(MouseButton::Left),
        crossterm::event::MouseEventKind::Up(MouseButton::Left),
        crossterm::event::MouseEventKind::Drag(MouseButton::Left),
        crossterm::event::MouseEventKind::ScrollUp,
        crossterm::event::MouseEventKind::ScrollDown,
    ] {
        let mouse = crossterm::event::MouseEvent {
            kind,
            column: 1,
            row: 1,
            modifiers: KeyModifiers::NONE,
        };
        assert!(matches!(
            TuiEvent::from_crossterm(crossterm::event::Event::Mouse(mouse)),
            Some(TuiEvent::Mouse(_))
        ));
    }
}

#[tokio::test]
async fn event_handler_try_next_and_unget() {
    let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
    let mut handler = EventHandler {
        rx,
        buffered: None,
        _abort: AbortGuard(tokio::spawn(async {}).abort_handle()),
    };

    assert_eq!(handler.try_next().unwrap(), None);

    tx.send(TuiEvent::Tick).unwrap();
    assert_eq!(handler.try_next().unwrap(), Some(TuiEvent::Tick));
    assert_eq!(handler.try_next().unwrap(), None);

    // Unget puts the event into buffer so the next read retrieves it.
    let key = TuiEvent::Key(press_key(KeyCode::Char('x')));
    handler.unget(key.clone());
    assert_eq!(handler.try_next().unwrap(), Some(key.clone()));
    assert_eq!(handler.try_next().unwrap(), None);

    handler.unget(key.clone());
    assert_eq!(handler.next().await.unwrap(), key);
}

#[tokio::test]
async fn tick_event_arrives_after_one_interval() {
    let Ok(mut handler) = EventHandler::new(Duration::from_millis(25)) else {
        // No controlling TTY in this harness; `EventStream` cannot be created.
        return;
    };

    let event = timeout(Duration::from_millis(200), handler.next())
        .await
        .expect("tick should arrive before the timeout")
        .expect("next should not error while the handler is live");

    assert!(matches!(event, TuiEvent::Tick));
}

#[tokio::test]
async fn multiple_ticks_arrive_periodically() {
    let Ok(mut handler) = EventHandler::new(Duration::from_millis(20)) else {
        return;
    };

    for _ in 0..2 {
        let event = timeout(Duration::from_millis(150), handler.next())
            .await
            .expect("tick should arrive before the timeout")
            .expect("next should not error while the handler is live");
        assert!(matches!(event, TuiEvent::Tick));
    }
}

#[tokio::test]
async fn channel_closes_when_handler_is_dropped() {
    let Ok(handler) = EventHandler::new(Duration::from_millis(25)) else {
        return;
    };
    let EventHandler { mut rx, _abort, .. } = handler;
    drop(_abort); // AbortGuard fires → background task aborts → sender drops

    assert!(
        rx.recv().await.is_none(),
        "channel should close on handler drop"
    );
}

#[test]
fn new_errors_without_a_controlling_tty() {
    // Documents the headless behavior: `EventStream::new()` panics without a
    // TTY, and `EventHandler::new` converts that into a `Crossterm` error
    // rather than propagating the panic. When a TTY is present this test is
    // vacuously skipped.
    if std::io::stdin().is_terminal() {
        return;
    }
    let err = match EventHandler::new(Duration::from_millis(25)) {
        Err(e) => e,
        Ok(_) => panic!("expected EventHandler::new to fail without a TTY"),
    };
    assert!(matches!(err, TuiError::Crossterm(_)));
}
