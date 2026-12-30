//! The foot of the drawer, as `layout/SidebarFooter.tsx`: on a phone the rail's tiles live here.

use rune::{El, el, row, text};

use crate::ui::State;
use crate::ui::automations::open_automations_page;
use crate::ui::kit::{Theme, focusable, icons, radius, size, space};
use crate::ui::state::ActivePage;

/// A footer button: 44 high, so a finger can hit it.
fn button(
    theme: &Theme,
    key: &'static str,
    icon: &'static rune::Icon,
    label: &'static str,
    word: bool,
    active: bool,
    on_press: fn(&mut State),
) -> El {
    let mut button = focusable(row(), theme)
        .key(key)
        .h(44.0)
        .min_w(44.0)
        .px(space::M)
        .gap(space::S)
        .center()
        .radius(radius::M)
        .role("button")
        .label(label)
        .checked(active)
        .fill(if active {
            theme.fg.alpha(0.10)
        } else {
            theme.fg.alpha(0.0)
        })
        .hover_fill(theme.raised)
        .on_press(on_press)
        .child(icons::view(
            icon,
            16.0,
            if active { theme.fg } else { theme.muted },
        ));
    if word {
        button = button.child(
            text(label)
                .font(theme.text(size::UI, 400.0))
                .color(if active { theme.fg } else { theme.muted }),
        );
    }
    button
}

/// Window width from which the buttons say their names too (`sm:not-sr-only`); below it only
/// the icons show, and the names are the buttons' labels.
pub const WORDS_FROM: f32 = 640.0;

/// Automations and Memories on the left, Settings on the right.
pub fn view(s: &State, theme: &Theme) -> El {
    let words = s.drawer.window_width() >= WORDS_FROM;
    row()
        .key("drawer-footer")
        .w_full()
        .shrink_by(0.0)
        .px(space::S)
        .py(space::XS)
        .gap(space::XS)
        .center_y()
        .border_sides([1.0, 0.0, 0.0, 0.0], theme.hairline)
        .child(button(
            theme,
            "footer-automations",
            &icons::CALENDAR,
            "Automations",
            words,
            s.active_page == ActivePage::Automations,
            open_automations_page,
        ))
        .child(button(
            theme,
            "footer-memories",
            &icons::BRAIN,
            "Memories",
            words,
            s.active_page == ActivePage::Memories,
            State::open_memories_page,
        ))
        .child(el().grow(1.0))
        .child(button(
            theme,
            "footer-settings",
            &icons::SETTINGS,
            "Settings",
            false,
            s.app_settings.open,
            |st: &mut State| st.open_app_settings(None),
        ))
}
