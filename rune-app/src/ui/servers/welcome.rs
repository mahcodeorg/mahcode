//! Welcome screen shown on a fresh phone or tablet install before any remote server is configured.

use rune::{Align, El, col, el, row, text};

use super::super::State;
use super::super::kit::{self, Theme, Tone, icons, radius, size, space};

/// Centered welcome card with primary relay pairing and secondary manual server entry.
pub fn view(theme: &Theme) -> El {
    let shades = theme.shades(Tone::Accent);
    let mark = row()
        .size(56.0, 56.0)
        .radius(radius::XL)
        .fill(shades.pill)
        .border(1.0, shades.pill_border)
        .center()
        .child(icons::view(&icons::LINK, 24.0, theme.accent));

    let pair_button = kit::focusable(row(), theme)
        .key("pair-prompt-open")
        .w_full()
        .h(44.0)
        .px(space::L)
        .gap(space::S)
        .radius(radius::L)
        .center()
        .role("button")
        .label("Pair with a computer")
        .fill(theme.accent)
        .hover_fill(theme.accent.alpha(0.88))
        .on_press(|st: &mut State| st.open_pairing(None))
        .child(icons::view(&icons::SHIELD, 16.0, theme.accent_fg))
        .child(
            text("Pair with a computer")
                .font(theme.text(size::CARD, 600.0))
                .color(theme.accent_fg),
        );

    let manual_button = kit::focusable(row(), theme)
        .key("welcome-add-server")
        .w_full()
        .h(40.0)
        .px(space::L)
        .radius(radius::L)
        .center()
        .role("button")
        .label("Add server manually")
        .fill(theme.raised)
        .border(1.0, theme.border)
        .hover_fill(theme.border)
        .on_press(|st: &mut State| st.open_add_server_form(false))
        .child(
            text("Add server manually")
                .font(theme.text(size::UI, 500.0))
                .color(theme.fg),
        );

    let card = col()
        .w_full()
        .max_w(360.0)
        .padding(space::XL)
        .gap(space::M)
        .radius(radius::XL)
        .fill(theme.panel)
        .border(1.0, theme.border)
        .items_center()
        .child(mark)
        .child(
            text("Welcome to mahcode")
                .font(theme.text(20.0, 650.0))
                .color(theme.fg)
                .align(Align::Center)
                .wrap()
                .w_full(),
        )
        .child(
            text("Connect your phone to a computer running mahcode to access your bots, sessions, and live work.")
                .font(theme.text(size::CARD, 400.0))
                .color(theme.muted)
                .align(Align::Center)
                .wrap()
                .w_full(),
        )
        .child(el().h(space::XS))
        .child(
            col()
                .w_full()
                .gap(space::S)
                .child(pair_button)
                .child(manual_button),
        );

    col()
        .key("welcome-screen")
        .w_full()
        .h_full()
        .center()
        .padding(space::L)
        .child(card)
}
