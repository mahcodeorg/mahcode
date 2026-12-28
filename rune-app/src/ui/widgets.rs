//! Small shared pieces: icons, buttons and the full-pane notes.

use rune::{Color, Cursor, El, Icon, col, el, icon, row, text};

use super::{State, Theme};

pub static SEND: Icon = Icon {
    name: "app-send",
    view: 16.0,
    body: r#"<path d="M8 13V3.5M4 7.5L8 3.5L12 7.5" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round" fill="none"/>"#,
};
pub static RIGHT: Icon = Icon {
    name: "app-right",
    view: 16.0,
    body: r#"<path d="M6 4L10 8L6 12" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round" fill="none"/>"#,
};
pub static DOWN: Icon = Icon {
    name: "app-down",
    view: 16.0,
    body: r#"<path d="M4 6L8 10L12 6" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round" fill="none"/>"#,
};
pub static BACK: Icon = Icon {
    name: "app-back",
    view: 16.0,
    body: r#"<path d="M10 3L5 8L10 13" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round" fill="none"/>"#,
};

pub fn chevron(open: bool, color: Color) -> El {
    icon(if open { &DOWN } else { &RIGHT }, 12.0).color(color)
}

pub fn dot(color: Color, size: f32) -> El {
    el().size(size, size).radius(size / 2.0).fill(color)
}

pub fn button(theme: &Theme, key: &str, label: &str, action: fn(&mut State)) -> El {
    row()
        .key(key.to_owned())
        .h(32.0)
        .px(16.0)
        .radius(8.0)
        .center()
        .fill(theme.raised)
        .border(1.0, theme.border)
        .hover_fill(theme.border)
        .cursor(Cursor::Pointer)
        .focusable(true)
        .on_press(action)
        .child(
            text(label.to_owned())
                .font(theme.text(13.0, 500.0))
                .color(theme.fg),
        )
}

pub fn centered_note(theme: &Theme, title: &str, hint: &str) -> El {
    let note = col()
        .w_full()
        .h_full()
        .center()
        .gap(6.0)
        .padding(24.0)
        .child(
            text(title.to_owned())
                .font(theme.text(16.0, 600.0))
                .color(theme.fg),
        );
    if hint.is_empty() {
        return note;
    }
    note.child(
        text(hint.to_owned())
            .font(theme.text(13.5, 400.0))
            .color(theme.faint)
            .wrap()
            .max_w(380.0)
            .align(rune::Align::Center),
    )
}

/// The daemon did not answer; the loader keeps trying.
pub fn unreachable(theme: &Theme, source: &str, error: &str) -> El {
    let line = |s: String, size: f32, color: Color| {
        text(s)
            .font(theme.text(size, 400.0))
            .color(color)
            .wrap()
            .w_full()
            .max_w(440.0)
            .align(rune::Align::Center)
    };
    col()
        .key("unreachable")
        .w_full()
        .h_full()
        .center()
        .gap(10.0)
        .padding(24.0)
        .child(
            row()
                .size(44.0, 44.0)
                .radius(22.0)
                .center()
                .fill(theme.raised)
                .child(dot(theme.danger, 10.0)),
        )
        .child(
            text("Cannot reach mahcode")
                .font(theme.text(17.0, 600.0))
                .color(theme.fg),
        )
        .child(line(
            format!("Nothing answered at {source}. Trying again every few seconds."),
            13.5,
            theme.muted,
        ))
        .child(line(error.to_owned(), 12.0, theme.faint))
        .child(el().h(4.0))
        .child(button(theme, "retry", "Try now", State::retry))
}
