//! Manage servers dialog matching the list in `frontend/src/components/servers/ServersScreen.tsx`.

use rune::{El, ScrollSpec, col, row, text};

use super::super::State;
use super::super::kit::{self, Dialog, Look, Theme, focusable, icons, radius, size, space};
use super::bar;
use crate::model::server_rows::server_rows;
use crate::model::servers;

pub const MANAGE_KEY: &str = "servers-manage-dialog";
pub const ADD_KEY: &str = "servers-manage-add";
pub const PAIR_KEY: &str = "servers-manage-pair";
pub const CONFIRM_REMOVE_KEY: &str = "servers-confirm-remove";

fn address_line(base_url: &str, relay_url: Option<&str>, has_token: bool) -> String {
    if let Some(relay_url) = relay_url {
        return servers::relay_display_address(relay_url);
    }
    if has_token {
        format!("{base_url} · token")
    } else {
        base_url.to_owned()
    }
}

/// Renders the Manage servers dialog when open.
pub fn dialog(s: &State, theme: &Theme, narrow: bool, reduced_motion: bool) -> Option<El> {
    if !s.servers_ui.manage_open {
        return None;
    }
    let rows = server_rows(s);
    let usable_count = s.servers.servers.len();

    let mut cards = col()
        .w_full()
        .px(space::L)
        .pt(if narrow { space::M } else { 0.0 })
        .pb(space::L)
        .gap(space::S + 2.0);
    for server in &s.servers.servers {
        let srv_row = rows.iter().find(|r| r.id == server.id);
        let active = srv_row.is_some_and(|r| r.active);
        let status = srv_row.map_or(crate::model::server_rows::RowStatus::Idle, |r| r.status);
        let status_label = srv_row.map(|r| r.status_text.as_str()).unwrap_or("");
        let is_connecting = s.connecting_to.as_deref() == Some(server.id.as_str());
        let relay_url = server.relay_info().map(|r| r.relay_url);
        let addr_line = address_line(&server.base_url, relay_url.as_deref(), server.has_token);
        let is_relay = server.is_relay();
        let can_delete = usable_count > 1;

        let connect_id = server.id.clone();
        let main_btn = focusable(row(), theme)
            .key(format!("server-card-{}", server.id))
            .min_h(56.0)
            .grow(1.0)
            .min_w(0.0)
            .px(space::L)
            .py(space::S + 2.0)
            .gap(space::S + 2.0)
            .center_y()
            .radius(radius::L)
            .hover_fill(theme.raised.alpha(0.6))
            .role("button")
            .label(format!("Connect to {}", server.name))
            .on_press(move |st: &mut State| {
                if st.active_server_id.as_deref() == Some(connect_id.as_str()) {
                    st.close_manage_servers();
                } else {
                    st.servers_ui.connecting_dialog_id = Some(connect_id.clone());
                    st.connect_to(&connect_id);
                    st.sync_server_error();
                }
            })
            .child(bar::status_dot(
                format!("server-card-dot-{}", server.id),
                status,
                is_connecting,
                theme,
                reduced_motion,
            ))
            .child(
                col()
                    .grow(1.0)
                    .min_w(0.0)
                    .gap(2.0)
                    .child(
                        row()
                            .w_full()
                            .min_w(0.0)
                            .gap(space::S)
                            .center_y()
                            .child(
                                text(server.name.clone())
                                    .font(theme.text(size::CARD, 500.0))
                                    .color(theme.fg)
                                    .truncate()
                                    .min_w(0.0),
                            )
                            .child(bar::kind_badge(theme, is_relay)),
                    )
                    .child(
                        text(addr_line)
                            .font(theme.mono(size::SMALL))
                            .color(theme.muted)
                            .truncate()
                            .w_full(),
                    ),
            );

        let edit_id = server.id.clone();
        let mut actions = row().pr(space::S).gap(2.0).center_y().shrink_by(0.0);
        if active && !status_label.is_empty() {
            actions = actions.child(
                row().pr(space::XS).child(
                    text(status_label.to_owned())
                        .font(theme.text(size::SMALL, 450.0))
                        .color(theme.muted),
                ),
            );
        }
        actions = actions.child(kit::icon_button(
            theme,
            &format!("server-edit-{}", server.id),
            &icons::PENCIL,
            &format!("Edit {}", server.name),
            move |st: &mut State| st.open_edit_server_form(&edit_id, None, true),
        ));
        if can_delete {
            let del_id = server.id.clone();
            let del_name = server.name.clone();
            actions = actions.child(kit::icon_button(
                theme,
                &format!("server-delete-{}", server.id),
                &icons::TRASH,
                &format!("Delete {}", server.name),
                move |st: &mut State| {
                    st.servers_ui.confirm_remove = Some((del_id.clone(), del_name.clone()));
                },
            ));
        }

        let mut card = col()
            .w_full()
            .radius(radius::L)
            .fill(theme.canvas)
            .border(1.0, theme.border)
            .child(row().w_full().center_y().child(main_btn).child(actions));

        if let Some((err_id, err_msg)) = &s.server_error
            && err_id == &server.id
        {
            card = card.child(
                row()
                    .w_full()
                    .px(space::L)
                    .py(space::S)
                    .border_sides([1.0, 0.0, 0.0, 0.0], theme.border)
                    .fill(theme.danger.alpha(0.05))
                    .child(
                        text(err_msg.clone())
                            .font(theme.text(size::SMALL, 450.0))
                            .color(theme.danger)
                            .wrap()
                            .w_full(),
                    ),
            );
        }
        cards = cards.child(card);
    }

    let body = col()
        .w_full()
        .min_h(0.0)
        .shrink_by(1.0)
        .scroll(ScrollSpec {
            stick_bottom: false,
        })
        .child(cards);

    let footer = row()
        .w_full()
        .px(space::L)
        .py(space::M)
        .gap(space::S)
        .justify_start()
        .border_sides([1.0, 0.0, 0.0, 0.0], theme.hairline)
        .child(kit::small_button(
            theme,
            ADD_KEY,
            Some(&icons::PLUS),
            "Add server",
            Look::Quiet,
            |st: &mut State| st.open_add_server_form(true),
        ))
        .child(kit::small_button(
            theme,
            PAIR_KEY,
            Some(&icons::LINK),
            "Pair via relay",
            Look::Quiet,
            |st: &mut State| st.open_pairing_from(None, true),
        ));

    Some(kit::sheet_dialog_tx(
        theme,
        Dialog {
            key: MANAGE_KEY,
            title: "Servers",
            subtitle: None,
            width: 520.0,
            body,
            footer: Some(footer),
        },
        narrow,
        |st: &mut State, _| st.close_manage_servers(),
    ))
}

/// Confirmation dialog before removing a server.
pub fn confirm_remove_dialog(s: &State, theme: &Theme) -> Option<El> {
    let (id, name) = s.servers_ui.confirm_remove.as_ref()?;
    let remove_id = id.clone();
    Some(kit::confirm(
        theme,
        kit::Confirm {
            key: CONFIRM_REMOVE_KEY,
            title: "Remove server?",
            message: format!("Remove server \"{name}\"?"),
            confirm: "Remove",
            busy: false,
            error: None,
        },
        |st: &mut State| st.servers_ui.confirm_remove = None,
        move |st: &mut State| {
            st.servers_ui.confirm_remove = None;
            st.remove_server(&remove_id);
        },
    ))
}
