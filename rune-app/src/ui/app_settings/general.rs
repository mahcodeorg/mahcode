//! General settings page, matching `GeneralSection.tsx`.

use rune::{El, col, text};

use crate::ui::State;
use crate::ui::kit::{self, Segment, Theme, size, space};

fn mod_enter_label() -> &'static str {
    if cfg!(target_os = "macos") {
        "Cmd+Enter"
    } else {
        "Ctrl+Enter"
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

    // First steps ("Set up mahcode") and Status bar toggles are left out until the setup wizard
    // and bottom status bar exist in this app (no dead buttons).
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
}
