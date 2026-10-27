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

    let _config: WsClientConfig = Default::default();
    let _command: WsCommand = WsCommand::Ping;
    let _message: WsServerMessage = WsServerMessage::Pong;
}

#[test]
fn exported_types_are_send_sync_and_static() {
    fn assert_send_sync_static<T: Send + Sync + 'static>() {}

    assert_send_sync_static::<TuiTheme>();
    assert_send_sync_static::<TuiEvent>();
    assert_send_sync_static::<EventHandler>();
    assert_send_sync_static::<TerminalGuard>();
    assert_send_sync_static::<TuiError>();
    assert_send_sync_static::<MarkdownRenderer>();
    assert_send_sync_static::<WsClientConfig>();
    assert_send_sync_static::<WsCommand>();
    assert_send_sync_static::<WsServerMessage>();
    assert_send_sync_static::<TuiWsSender>();
}

#[test]
fn tui_ws_client_is_send() {
    fn assert_send<T: Send + 'static>() {}

    assert_send::<TuiWsClient>();
}

#[test]
fn markdown_renderer_is_re_exported_and_renders() {
    let renderer = MarkdownRenderer::new();
    let theme = TuiTheme::dark();
    let text = renderer.render("# Hello\n\n*item one*", &theme, 80);

    assert!(!text.lines.is_empty());
    let joined: String = text
        .lines
        .iter()
        .flat_map(|line| line.spans.iter())
        .map(|span| span.content.as_ref())
        .collect();
    assert!(joined.contains("Hello"));
    assert!(joined.contains("item one"));
}
