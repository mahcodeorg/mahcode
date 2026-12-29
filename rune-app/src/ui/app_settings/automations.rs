//! Automations settings page, matching `AutomationsSection.tsx`.

use rune::{El, col, text};

use crate::ui::State;
use crate::ui::automations::open_automations_page;
use crate::ui::kit::{self, Look, Theme, icons, size, space};

pub fn view(_s: &State, theme: &Theme, phone: bool) -> El {
    let open_btn = kit::small_button(
        theme,
        "app-settings-automations-open",
        Some(&icons::CALENDAR),
        "Open automations",
        Look::Quiet,
        |st: &mut State| {
            st.close_app_settings();
            open_automations_page(st);
        },
    )
    .h(34.0)
    .px(space::L);

    let manage_row = if phone {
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
                        text("Scheduled automations")
                            .font(theme.text(size::CARD, 500.0))
                            .color(theme.fg)
                            .wrap()
                            .w_full(),
                    )
                    .child(
                        text("Create, edit and review runs of recurring prompts.")
                            .font(theme.text(size::SMALL, 400.0))
                            .color(theme.muted)
                            .wrap()
                            .w_full(),
                    ),
            )
            .child(col().w_full().items_start().child(open_btn))
    } else {
        kit::setting_row(
            theme,
            "Scheduled automations",
            Some("Create, edit and review runs of recurring prompts."),
            Some(open_btn),
        )
    };

    let group = kit::settings_group(theme, "Manage", None, vec![manage_row])
        .key("app-settings-automations-manage");

    col()
        .w_full()
        .gap(space::XL)
        .child(kit::section_header_opt(
            theme,
            "Automations",
            Some("Scheduled prompts that run on their own."),
            !phone,
        ))
        .child(group)
}
