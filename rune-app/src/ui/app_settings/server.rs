//! Server settings page, matching `ServerSection.tsx`.

use rune::{El, col, row, text};

use crate::model::server_rows::{RowStatus, server_rows};
use crate::model::servers;
use crate::ui::State;
use crate::ui::kit::{self, Theme, icons, radius, size, space};
use crate::ui::servers::bar;

pub fn view(s: &State, theme: &Theme, phone: bool) -> El {
    let rows = server_rows(s);
    let active_row = rows.iter().find(|r| r.active).or_else(|| rows.first());

    let active_server = s
        .active_server_id
        .as_deref()
        .and_then(|id| s.servers.servers.iter().find(|srv| srv.id == id));

    let name = active_server
        .map(|srv| srv.name.clone())
        .or_else(|| active_row.map(|r| r.name.clone()))
        .unwrap_or_else(|| s.source_name.clone());
    let relayed = active_row.map_or_else(
        || active_server.is_some_and(|srv| srv.is_relay()),
        |r| r.relay,
    );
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

    let status = active_row.map_or_else(
        || {
            if s.online {
                RowStatus::Connected
            } else if !s.lost && s.link.is_some() {
                RowStatus::Connecting
            } else {
                RowStatus::Error
            }
        },
        |r| r.status,
    );
    let connecting = s.connecting_to.is_some();

    let icon_box = row()
        .size(32.0, 32.0)
        .radius(radius::M)
        .fill(theme.raised)
        .shrink_by(0.0)
        .center()
        .child(icons::view(&icons::SERVER, 16.0, theme.muted));

    let title_line = row()
        .w_full()
        .gap(space::S)
        .center_y()
        .child(bar::status_dot(
            "app-settings-server-dot",
            status,
            connecting,
            theme,
            !theme.avatar_motion,
        ))
        .child(
            text(name)
                .font(theme.text(size::CARD, 550.0))
                .color(theme.fg)
                .truncate()
                .min_w(0.0),
        )
        .child(bar::kind_badge(theme, relayed));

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
