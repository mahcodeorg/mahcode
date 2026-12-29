//! MCP servers settings page, matching `McpSection.tsx`.

use rune::{El, col, el, row, text};

use crate::model::overview::types::McpServer;
use crate::ui::State;
use crate::ui::kit::{self, Theme, Tone, focusable, icons, radius, size, space};

fn refresh_button(theme: &Theme, loading: bool) -> El {
    let ink = if loading {
        theme.fg.alpha(0.35)
    } else {
        theme.fg
    };
    let border = if loading {
        theme.border.alpha(0.35)
    } else {
        theme.border
    };
    let icon = if loading {
        kit::spinner_ring(theme, 13.0, theme.muted, !theme.avatar_motion)
    } else {
        icons::view(&icons::REFRESH, 13.0, ink)
    };
    let btn = focusable(row(), theme)
        .key("app-settings-mcp-refresh")
        .h(32.0)
        .px(space::M + 2.0)
        .gap(space::S)
        .shrink_by(0.0)
        .radius(radius::S)
        .center()
        .role("button")
        .label("Refresh (connects to servers)")
        .fill(theme.canvas)
        .border(1.0, border)
        .child(icon)
        .child(
            text("Refresh (connects to servers)")
                .font(theme.text(size::SMALL, 550.0))
                .color(ink),
        );
    if loading {
        btn.disabled(true)
    } else {
        btn.hover(theme.fg.alpha(0.06))
            .on_press(State::refresh_mcp_servers)
    }
}

fn server_row(theme: &Theme, server: &McpServer, phone: bool, idx: usize) -> El {
    let mut info = col()
        .min_w(0.0)
        .gap(space::HAIR)
        .child(
            text(server.name.clone())
                .font(theme.text(size::CARD, 500.0))
                .color(theme.fg)
                .truncate()
                .w_full(),
        )
        .child(
            text(server.source.clone())
                .font(theme.text(size::TINY, 400.0))
                .color(theme.muted)
                .truncate()
                .w_full(),
        );
    let status = kit::chip(theme, &server.status).help(server.status.clone());

    if phone {
        info = info.w_full();
        col()
            .key(format!("app-settings-mcp-row-{idx}"))
            .w_full()
            .px(space::L)
            .py(space::M)
            .gap(space::XS + 2.0)
            .child(info)
            .child(row().w_full().items_start().child(status))
    } else {
        info = info.grow(1.0);
        row()
            .key(format!("app-settings-mcp-row-{idx}"))
            .w_full()
            .px(space::L)
            .py(space::M)
            .gap(space::M)
            .center_y()
            .child(info)
            .child(row().shrink_by(0.0).child(status))
    }
}

pub fn view(s: &State, theme: &Theme, phone: bool) -> El {
    let page = col()
        .w_full()
        .gap(space::XL)
        .child(kit::section_header_opt(
            theme,
            "MCP servers",
            Some("Servers configured for the open session's workspace (mcp.json / opencode.json). Read-only here; edit the config files to change them."),
            !phone,
        ));

    if s.chat_id().is_none() {
        return page.child(kit::notice(
            theme,
            "app-settings-mcp-no-session",
            Tone::Neutral,
            "Open a session to see its MCP servers; they are resolved per workspace.",
        ));
    }

    let mut body = col().w_full().gap(space::M).child(
        row()
            .w_full()
            .items_start()
            .child(refresh_button(theme, s.app_settings.mcp_loading)),
    );

    if let Some(err) = s.app_settings.mcp_error.as_deref() {
        body = body.child(kit::notice(
            theme,
            "app-settings-mcp-error",
            Tone::Danger,
            err.to_owned(),
        ));
    }

    if s.app_settings.mcp_loaded && s.app_settings.mcp_servers.is_empty() {
        body = body.child(kit::notice(
            theme,
            "app-settings-mcp-empty",
            Tone::Neutral,
            "No MCP servers configured for this workspace.",
        ));
    } else if !s.app_settings.mcp_servers.is_empty() {
        let mut card = col()
            .key("app-settings-mcp-list")
            .w_full()
            .radius(radius::XL)
            .fill(theme.fg.alpha(0.028))
            .border(1.0, theme.hairline);
        for (i, srv) in s.app_settings.mcp_servers.iter().enumerate() {
            if i > 0 {
                card = card.child(el().w_full().h(1.0).fill(theme.hairline));
            }
            card = card.child(server_row(theme, srv, phone, i));
        }
        body = body.child(card);
    }

    page.child(body)
}
