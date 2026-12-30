//! General settings page, matching `GeneralSection.tsx`.

use rune::{El, col, row, text};

use crate::model::status_bar::{STATUS_BAR_ITEMS, is_item_visible};
use crate::ui::State;
use crate::ui::kit::{self, Segment, Theme, Tone, size, space};

fn mod_enter_label() -> &'static str {
    if cfg!(target_os = "macos") {
        "Cmd+Enter"
    } else {
        "Ctrl+Enter"
    }
}

fn switch_row(
    theme: &Theme,
    phone: bool,
    key: &str,
    title: &str,
    hint: Option<&str>,
    checked: bool,
    on_press: impl Fn(&mut State) + Clone + 'static,
) -> El {
    let toggle = kit::switch(theme, key, title, checked, false, on_press);
    if phone {
        let mut label_col = col().grow(1.0).min_w(0.0).gap(space::HAIR).child(
            text(title.to_owned())
                .font(theme.text(size::CARD, 500.0))
                .color(theme.fg)
                .wrap()
                .w_full(),
        );
        if let Some(hint) = hint {
            label_col = label_col.child(
                text(hint.to_owned())
                    .font(theme.text(size::SMALL, 400.0))
                    .color(theme.muted)
                    .wrap()
                    .w_full(),
            );
        }
        row()
            .w_full()
            .px(space::L)
            .py(space::M + 2.0)
            .gap(space::M)
            .center_y()
            .child(label_col)
            .child(toggle)
    } else {
        kit::setting_row(theme, title, hint, Some(toggle))
    }
}

/// "Set up mahcode": closes Settings and opens the first-start guide.
fn setup_row(theme: &Theme, phone: bool) -> El {
    const TITLE: &str = "Set up mahcode";
    const HINT: &str = "Choose your AI and the utility models, and make a bot.";
    let open = kit::small_button(
        theme,
        "app-settings-setup-open",
        None,
        "Open",
        kit::Look::Quiet,
        |s: &mut State| {
            s.close_app_settings();
            s.open_setup();
        },
    );
    if phone {
        row()
            .w_full()
            .px(space::L)
            .py(space::M + 2.0)
            .gap(space::M)
            .center_y()
            .child(
                col()
                    .grow(1.0)
                    .min_w(0.0)
                    .gap(space::HAIR)
                    .child(
                        text(TITLE)
                            .font(theme.text(size::CARD, 500.0))
                            .color(theme.fg)
                            .wrap()
                            .w_full(),
                    )
                    .child(
                        text(HINT)
                            .font(theme.text(size::SMALL, 400.0))
                            .color(theme.muted)
                            .wrap()
                            .w_full(),
                    ),
            )
            .child(open)
    } else {
        kit::setting_row(theme, TITLE, Some(HINT), Some(open))
    }
}

pub fn view(s: &State, theme: &Theme, phone: bool) -> El {
    let send_options = [
        Segment::new(true, "Enter"),
        Segment::new(false, mod_enter_label()),
    ];
    let control = kit::segmented(
        theme,
        "app-settings-send-key",
        "Send message",
        &send_options,
        s.app_prefs.send_on_enter,
        State::set_send_on_enter,
    );
    let send_row = if phone {
        col()
            .w_full()
            .px(space::L)
            .py(space::M + 2.0)
            .gap(space::S)
            .child(
                col()
                    .w_full()
                    .gap(space::HAIR)
                    .child(
                        text("Send message")
                            .font(theme.text(size::CARD, 500.0))
                            .color(theme.fg)
                            .wrap()
                            .w_full(),
                    )
                    .child(
                        text("Choose which key sends a message in the chat composer.")
                            .font(theme.text(size::SMALL, 400.0))
                            .color(theme.muted)
                            .wrap()
                            .w_full(),
                    ),
            )
            .child(col().w_full().child(control))
    } else {
        kit::setting_row(
            theme,
            "Send message",
            Some("Choose which key sends a message in the chat composer."),
            Some(col().w(216.0).child(control)),
        )
    };

    let input_box = kit::settings_group(theme, "Input Box", None, vec![send_row]);

    let panels = &s.sidebar.store.ui_state.prefs.panels;
    let mut status_rows = vec![switch_row(
        theme,
        phone,
        "app-settings-status-bar-visible",
        "Show status bar",
        Some("The strip along the bottom with host, quota and git info."),
        panels.status_bar_visible,
        State::toggle_status_bar_visible,
    )];
    if panels.status_bar_visible {
        for item in STATUS_BAR_ITEMS {
            let id = item.id;
            status_rows.push(switch_row(
                theme,
                phone,
                &format!("app-settings-status-bar-item-{id}"),
                item.label,
                None,
                is_item_visible(&panels.status_bar_hidden, id),
                move |st: &mut State| st.toggle_status_bar_item(id),
            ));
        }
    }
    // Before the daemon's UI state has arrived a switch would write to a document that is not
    // there, so, as in the web, there is only a notice.
    let status_bar_group = if s.sidebar.store.ui_state_loaded {
        kit::settings_group(theme, "Status bar", None, status_rows)
    } else {
        kit::notice(
            theme,
            "app-settings-status-bar-notice",
            Tone::Accent,
            "Status bar options are synced from the daemon and appear once connected.",
        )
    };

    let first_steps =
        kit::settings_group(theme, "First steps", None, vec![setup_row(theme, phone)]);

    col()
        .w_full()
        .gap(space::XL)
        .child(kit::section_header_opt(
            theme,
            "General",
            Some("Composer behavior, message delivery and the status bar."),
            !phone,
        ))
        .child(input_box)
        .child(first_steps)
        .child(status_bar_group)
}
