//! Unit tests for crate-level `mahcode-tui` exports.
//!
//! Tests live in this sibling file per the project's mandatory test-separation
//! rule: never at the bottom of `lib.rs`.

use super::*;

use ratatui::buffer::{Buffer, Cell};
use ratatui::layout::Rect;
use ratatui::style::Color;
use ratatui::widgets::Widget;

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

#[test]
fn widget_types_are_re_exported_at_crate_root() {
    let _thinking: ThinkingState = Default::default();
    let _tool: ToolCardState = ToolCardState::bash("echo x".to_string());
    let _item: TranscriptItem = TranscriptItem::User("hi".to_string());
    let _state: TranscriptState = Default::default();
    let _input: InputState = Default::default();
}

#[test]
fn widget_types_are_send_sync_and_static() {
    fn assert_send_sync_static<T: Send + Sync + 'static>() {}

    assert_send_sync_static::<ThinkingState>();
    assert_send_sync_static::<ThinkingWidget<'_>>();
    assert_send_sync_static::<ToolCardState>();
    assert_send_sync_static::<ToolCardWidget<'_>>();
    assert_send_sync_static::<TranscriptItem>();
    assert_send_sync_static::<TranscriptState>();
    assert_send_sync_static::<TranscriptWidget<'_>>();
    assert_send_sync_static::<InputState>();
    assert_send_sync_static::<InputWidget<'_>>();
}

#[test]
fn widgets_render_without_panicking() {
    let theme = TuiTheme::dark();
    let renderer = MarkdownRenderer::new();
    let area = Rect::new(0, 0, 40, 8);
    let mut buf = Buffer::filled(area, Cell::from(' '));

    let thinking = ThinkingState::new("hello".to_string());
    Widget::render(
        ThinkingWidget {
            state: &thinking,
            theme: &theme,
            renderer: &renderer,
        },
        area,
        &mut buf,
    );

    let mut transcript = TranscriptState::new();
    transcript.push(TranscriptItem::User("hi".to_string()));
    Widget::render(
        TranscriptWidget {
            state: &mut transcript,
            theme: &theme,
            renderer: &renderer,
            width: 40,
            agent_label: "Code",
            model_label: "main",
        },
        area,
        &mut buf,
    );

    let input = InputState::default();
    Widget::render(
        InputWidget {
            state: &input,
            theme: &theme,
            view_only: false,
        },
        area,
        &mut buf,
    );
}

#[test]
fn app_modal_and_layout_types_are_re_exported_at_crate_root() {
    let _app: App = App::new();
    let _modal: TuiModal = TuiModal::Help;
    let _question: QuestionState = Default::default();
    let _side_panel: SidePanelMode = Default::default();
    let _abort: AbortState = Default::default();

    let _areas: LayoutAreas = layout(Rect::new(0, 0, 80, 24), None);
    let _popup: Rect = modal_rect(Rect::new(0, 0, 80, 24), 80, 65, 40, 80, 10, 24);
    assert_eq!(_popup.x, 8);
    assert_eq!(_popup.y, 4);
    assert_eq!(_popup.width, 64);
    assert_eq!(_popup.height, 15);
}

#[test]
fn app_modal_and_layout_types_are_send_sync_and_static() {
    fn assert_send_sync_static<T: Send + Sync + 'static>() {}

    assert_send_sync_static::<App>();
    assert_send_sync_static::<TuiModal>();
    assert_send_sync_static::<QuestionState>();
    assert_send_sync_static::<SidePanelMode>();
    assert_send_sync_static::<AbortState>();
    assert_send_sync_static::<LayoutAreas>();
    assert_send_sync_static::<SubagentInfo>();
    assert_send_sync_static::<OverseerRunInfo>();

    fn modal_widget_is_send_sync_static<'a: 'static>() {
        assert_send_sync_static::<ModalWidget<'a>>();
    }
    modal_widget_is_send_sync_static();
}
