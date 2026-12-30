//! The foot of the left menu, as `layout/SidebarFooter.tsx`: sidebar options on every viewport,
//! plus Automations, Memories and Settings on narrow screens where the left rail is hidden.

use rune::{El, el, row, text};

use crate::model::auth::AuthState;
use crate::ui::State;
use crate::ui::automations::open_automations_page;
use crate::ui::kit::{Theme, focusable, icons, radius, size, space};
use crate::ui::sidebar::options::ANCHOR_KEY as OPTIONS_KEY;
use crate::ui::state::ActivePage;

/// Window width from which the buttons say their names too (`sm:not-sr-only`); below it only
/// the icons show, and the names are the buttons' labels.
pub const WORDS_FROM: f32 = 640.0;

struct NavBtn {
    key: &'static str,
    icon: &'static rune::Icon,
    label: &'static str,
    word: bool,
    active: bool,
    h: f32,
    on_press: fn(&mut State),
}

fn nav_button(theme: &Theme, btn: NavBtn) -> El {
    let mut button = focusable(row(), theme)
        .key(btn.key)
        .h(btn.h)
        .min_w(if btn.h >= 40.0 { 44.0 } else { 28.0 })
        .px(if btn.h >= 40.0 { space::M } else { space::S })
        .gap(space::S)
        .center()
        .radius(radius::M)
        .role("button")
        .label(btn.label)
        .help(btn.label)
        .checked(btn.active)
        .fill(if btn.active {
            theme.fg.alpha(0.10)
        } else {
            theme.fg.alpha(0.0)
        })
        .hover_fill(theme.fg.alpha(0.10))
        .on_press(btn.on_press)
        .child(icons::view(
            btn.icon,
            if btn.h >= 40.0 { 16.0 } else { 13.0 },
            if btn.active { theme.fg } else { theme.muted },
        ));
    if btn.word {
        button = button.child(
            text(btn.label)
                .font(theme.text(size::UI, 400.0))
                .color(if btn.active { theme.fg } else { theme.muted }),
        );
    }
    button
}

fn footer_error(s: &State) -> Option<String> {
    if s.auth != AuthState::Ok {
        return None;
    }
    if let Some(err) = s.bots_error.as_deref() {
        return Some(err.to_owned());
    }
    if let Some(err) = s.sidebar.store.error() {
        return Some(err.to_owned());
    }
    s.overview.store.sessions().error.map(str::to_owned)
}

/// Sidebar footer: options button (wide & narrow) plus rail tiles when `narrow` (in the drawer).
pub fn view(s: &State, theme: &Theme, narrow: bool) -> El {
    let words = narrow && s.drawer.window_width() >= WORDS_FROM;
    let btn_h = if narrow { 44.0 } else { 28.0 };

    let mut bar = row().w_full().gap(space::XS).center_y();
    if narrow {
        bar = bar
            .child(nav_button(
                theme,
                NavBtn {
                    key: "footer-automations",
                    icon: &icons::CALENDAR,
                    label: "Automations",
                    word: words,
                    active: s.active_page == ActivePage::Automations,
                    h: btn_h,
                    on_press: open_automations_page,
                },
            ))
            .child(nav_button(
                theme,
                NavBtn {
                    key: "footer-memories",
                    icon: &icons::BRAIN,
                    label: "Memories",
                    word: words,
                    active: s.active_page == ActivePage::Memories,
                    h: btn_h,
                    on_press: State::open_memories_page,
                },
            ));
    }
    bar = bar.child(el().grow(1.0)).child(nav_button(
        theme,
        NavBtn {
            key: "footer-add-project",
            icon: &icons::FOLDER_PLUS,
            label: "Add project",
            word: false,
            active: false,
            h: btn_h,
            on_press: |st: &mut State| {
                st.reset_drawer();
                st.open_new_project(true);
            },
        },
    ));
    bar = bar.child(nav_button(
        theme,
        NavBtn {
            key: OPTIONS_KEY,
            icon: &icons::LIST_FILTER,
            label: "Sidebar options",
            word: false,
            active: false,
            h: btn_h,
            on_press: State::toggle_sidebar_options,
        },
    ));
    if narrow {
        bar = bar.child(nav_button(
            theme,
            NavBtn {
                key: "footer-settings",
                icon: &icons::SETTINGS,
                label: "Settings",
                word: false,
                active: s.app_settings.open,
                h: btn_h,
                on_press: |st: &mut State| st.open_app_settings(None),
            },
        ));
    }

    let bottom_pad = if narrow {
        if theme.insets.keyboard > 0.0 {
            theme.insets.keyboard + space::XS
        } else {
            theme.insets.bottom.max(space::XS)
        }
    } else {
        6.0
    };
    let mut foot = rune::col()
        .key("sidebar-footer")
        .w_full()
        .shrink_by(0.0)
        .px(space::S)
        .pt(if narrow { space::XS } else { 6.0 })
        .pb(bottom_pad)
        .gap(space::XS)
        .border_sides([1.0, 0.0, 0.0, 0.0], theme.hairline);

    if let Some(err) = footer_error(s) {
        foot = foot.child(
            focusable(row(), theme)
                .key("footer-retry")
                .w_full()
                .px(space::S)
                .py(space::XS)
                .gap(6.0)
                .center_y()
                .radius(radius::S)
                .fill(theme.danger.alpha(0.10))
                .hover_fill(theme.danger.alpha(0.16))
                .role("button")
                .label(format!("{err} — retry"))
                .on_press(State::retry_sidebar)
                .child(icons::view(&icons::REFRESH_CW, 11.0, theme.danger))
                .child(
                    text(format!("{err} — retry"))
                        .font(theme.text(size::TINY, 450.0))
                        .color(theme.danger)
                        .truncate()
                        .grow(1.0)
                        .min_w(0.0),
                ),
        );
    }

    foot.child(bar)
}
