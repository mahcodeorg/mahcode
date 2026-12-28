//! The message box. It takes text; sending arrives with live replies.

use rune::{El, col, row, text, text_input};

use super::kit::{icons, radius, size, space};
use super::{State, Theme, chat};
use crate::model::types::Bot;

pub fn view(s: &State, bot: &Bot, theme: &Theme, narrow: bool) -> El {
    let field = text_input(&s.draft, theme.text(size::BODY, 400.0))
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
        .radius(radius::PILL)
        .center()
        .fill(theme.raised)
        .role("button")
        .label("Send")
        .help("Sending comes with the next version")
        .disabled(true)
        .child(icons::view(&icons::SEND_UP, 15.0, theme.faint));
    let surface = row()
        .w_full()
        .items_end()
        .gap(space::M)
        .py(space::S)
        .pl(space::L)
        .pr(space::S)
        .radius(radius::XL)
        .fill(theme.panel)
        .border(1.0, theme.border)
        .child(col().grow(1.0).min_w(0.0).py(space::XS).child(field))
        .child(send);
    let hint = text("Read-only preview: messages cannot be sent yet")
        .font(theme.text(size::TINY, 400.0))
        .color(theme.faint)
        .truncate();
    col().w_full().items_center().pb(space::M).child(
        chat::column(narrow)
            .gap(space::S)
            .child(surface)
            .child(row().w_full().justify_center().child(hint)),
    )
}
