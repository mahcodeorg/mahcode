//! The message box. It takes text; sending arrives with live replies.

use rune::{El, col, icon, row, text, text_input};

use super::{State, Theme, chat, widgets};
use crate::model::types::Bot;

pub fn view(s: &State, bot: &Bot, theme: &Theme, narrow: bool) -> El {
    let field = text_input(&s.draft, theme.text(14.5, 400.0))
        .key("draft")
        .placeholder(format!("Message {}", bot.name), theme.faint)
        .color(theme.fg)
        .label("Message")
        .w_full()
        .min_h(22.0)
        .max_h(160.0)
        .on_edit(|s: &mut State| &mut s.draft);
    let send = row()
        .key("send")
        .size(32.0, 32.0)
        .radius(16.0)
        .center()
        .fill(theme.raised)
        .role("button")
        .label("Send")
        .help("Sending comes with the next version")
        .disabled(true)
        .child(icon(&widgets::SEND, 15.0).color(theme.faint));
    let surface = row()
        .w_full()
        .items_end()
        .gap(10.0)
        .pt(9.0)
        .pb(9.0)
        .pl(16.0)
        .pr(9.0)
        .radius(18.0)
        .fill(theme.panel)
        .border(1.0, theme.border)
        .child(col().grow(1.0).min_w(0.0).py(5.0).child(field))
        .child(send);
    let hint = text("Read-only preview: messages cannot be sent yet")
        .font(theme.text(11.0, 400.0))
        .color(theme.faint)
        .truncate();
    col().w_full().items_center().pb(10.0).child(
        chat::column(narrow)
            .gap(6.0)
            .child(surface)
            .child(row().w_full().justify_center().child(hint)),
    )
}
