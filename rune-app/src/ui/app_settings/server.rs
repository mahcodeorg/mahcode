//! Server settings page, matching `ServerSection.tsx`.

use rune::{El, col, el, row, text};

use crate::model::servers;
use crate::ui::State;
use crate::ui::kit::{self, Theme, Tone, icons, radius, size, space};

pub fn view(s: &State, theme: &Theme, phone: bool) -> El {
    let active_server = s
        .active_server_id
        .as_deref()
        .and_then(|id| s.servers.servers.iter().find(|srv| srv.id == id));

    let name = active_server
        .map(|srv| srv.name.clone())
        .unwrap_or_else(|| s.source_name.clone());
    let relayed = active_server.is_some_and(|srv| srv.is_relay());
    let address = active_server
        .map(|srv| match srv.relay_info() {
            Some(info) => servers::relay_display_address(&info.relay_url),
            None => srv.base_url.clone(),
        })
        .unwrap_or_else(|| s.server_address());
    let version = s
        .health
        .as_ref()
        .map(|h| h.version.trim())
        .filter(|v| !v.is_empty())
        .map(|v| format!(" · v{v}"))
        .unwrap_or_default();

    let dot_color = if s.online {
        theme.success
    } else if !s.lost && s.link.is_some() {
        theme.warn
    } else {
        theme.danger
    };
    let kind_label = if relayed { "Relay" } else { "Direct" };
    let kind_shades = theme.shades(if relayed { Tone::Accent } else { Tone::Neutral });

    let badge = row()
        .px(space::XS + 2.0)
        .py(1.0)
        .radius(radius::S)
        .fill(kind_shades.pill)
        .border(1.0, kind_shades.pill_border)
        .shrink_by(0.0)
        .child(
            text(kind_label)
                .font(theme.text(size::TINY, 500.0))
                .color(kind_shades.ink),
        );

    let icon_box = row()
        .size(32.0, 32.0)
        .radius(radius::M)
        .fill(theme.raised)
        .shrink_by(0.0)
        .center()
        .child(icons::view(&icons::CHIP, 16.0, theme.muted));

    let title_line = row()
        .w_full()
        .gap(space::S)
        .center_y()
        .child(
            el().size(8.0, 8.0)
                .radius(radius::PILL)
                .fill(dot_color)
                .shrink_by(0.0),
        )
        .child(
            text(name)
                .font(theme.text(size::CARD, 550.0))
                .color(theme.fg)
                .truncate()
                .min_w(0.0),
        )
        .child(badge);

    let info = col()
        .grow(1.0)
        .min_w(0.0)
        .gap(space::HAIR)
        .child(title_line)
        .child(
            text(format!("{address}{version}"))
                .font(theme.mono(size::TINY))
                .color(theme.muted)
                .truncate()
                .w_full(),
        );

    let left = row()
        .grow(1.0)
        .min_w(0.0)
        .gap(space::M)
        .center_y()
        .child(icon_box)
        .child(info);

    let manage_btn = kit::button(
        theme,
        "app-settings-server-manage",
        "Manage servers",
        State::open_manage_servers,
    );

    let card_body = if phone {
        col()
            .key("app-settings-server-card")
            .w_full()
            .px(space::L)
            .py(space::M + 2.0)
            .gap(space::M)
            .child(row().w_full().child(left))
            .child(row().w_full().items_start().child(manage_btn))
    } else {
        row()
            .key("app-settings-server-card")
            .w_full()
            .px(space::L)
            .py(space::M + 2.0)
            .gap(space::M)
            .center_y()
            .child(left)
            .child(row().shrink_by(0.0).child(manage_btn))
    };

    col()
        .w_full()
        .gap(space::XL)
        .child(kit::section_header_opt(
            theme,
            "Server",
            Some("Inspect the active daemon or switch to another machine."),
            !phone,
        ))
        .child(
            kit::settings_group(theme, "Connected daemon", None, vec![card_body])
                .key("app-settings-server-group"),
        )
}
