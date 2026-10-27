//! Unit tests for crate-level `mahcode-tui` exports.
//!
//! Tests live in this sibling file per the project's mandatory test-separation
//! rule: never at the bottom of `lib.rs`.

use super::*;

use ratatui::style::Color;

#[test]
fn root_re_exports_are_usable() {
    let theme: TuiTheme = Default::default();
    assert_eq!(theme, TuiTheme::dark());
    assert_eq!(theme.bg, Color::Rgb(10, 10, 10));

    let _event: TuiEvent = TuiEvent::Tick;
    let _error: TuiError = TuiError::Channel("shutdown".to_string());
}

#[test]
fn exported_types_are_send_sync_and_static() {
    fn assert_send_sync_static<T: Send + Sync + 'static>() {}

    assert_send_sync_static::<TuiTheme>();
    assert_send_sync_static::<TuiEvent>();
    assert_send_sync_static::<EventHandler>();
    assert_send_sync_static::<TerminalGuard>();
    assert_send_sync_static::<TuiError>();
}
