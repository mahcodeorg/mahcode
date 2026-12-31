//! The left menu's Projects / Bots / Personal tabs, following `WorkspaceSidebar.tsx`.

use rune::{Color, El, Key, Tx, row, text};

use super::super::State;
use super::Tab;
use super::kit::{self, Theme, focusable, radius, size};
use super::projects::SidebarMaps;

const KEYS: [&str; 3] = [
    "sidebar-tab-projects",
    "sidebar-tab-bots",
    "sidebar-tab-personal",
];
const VALUES: [Tab; 3] = [Tab::Projects, Tab::Bots, Tab::Personal];
const LABELS: [&str; 3] = ["Projects", "Bots", "Personal"];

fn dot_key(tab: Tab) -> &'static str {
    match tab {
        Tab::Personal => "sidebar-tab-personal-dot",
        _ => "sidebar-tab-bots-dot",
    }
}

/// The dot of an inactive tab: attention first, then work under way.
fn indicator(theme: &Theme, s: &State, maps: &SidebarMaps<'_>, tab: Tab) -> Option<Color> {
    let personal = tab == Tab::Personal;
    let mut working = false;
    for bot in s.bots.iter().filter(|b| b.personal() == personal) {
        if bot.attention.is_some() || bot.unread {
            return Some(theme.warn);
        }
        let managed = maps
            .running_by_owner
            .get(bot.session_id.as_str())
            .copied()
            .unwrap_or(0);
        if bot.running() || bot.compacting || bot.summarizing || bot.handing_off || managed > 0 {
            working = true;
        }
    }
    working.then_some(theme.accent)
}

pub fn tabs(s: &State, theme: &Theme, maps: &SidebarMaps<'_>) -> El {
    let active = s.sidebar.tab;
    let transparent = theme.fg.alpha(0.0);
    let mut track = row()
        .key("sidebar-tabs")
        .padding(2.0)
        .radius(8.0)
        .fill(theme.fg.alpha(0.06))
        .role("tablist")
        .label("Sidebar view")
        .center_y();
    for idx in 0..VALUES.len() {
        let value = VALUES[idx];
        let selected = value == active;
        let dot = (value != Tab::Projects && !selected)
            .then(|| indicator(theme, s, maps, value))
            .flatten();
        let mut tab = focusable(row(), theme)
            .key(KEYS[idx])
            .h(22.0)
            .px(10.0)
            .gap(6.0)
            .radius(radius::S)
            .center_y()
            .role("tab")
            .checked(selected)
            .label(LABELS[idx])
            .fill(if selected { theme.panel } else { transparent })
            .hover_fill(if selected { theme.panel } else { theme.hover })
            .border(
                1.0,
                if selected {
                    theme.fg.alpha(0.08)
                } else {
                    transparent
                },
            )
            .on_key(move |st: &mut State, ev, tx: &mut Tx| {
                let delta: isize = match ev.key {
                    Key::Right | Key::Down => 1,
                    Key::Left | Key::Up => -1,
                    _ => return false,
                };
                let len = VALUES.len() as isize;
                let next = ((idx as isize + delta).rem_euclid(len)) as usize;
                st.set_sidebar_tab(VALUES[next]);
                tx.focus(KEYS[next], true);
                true
            })
            .on_press(move |st: &mut State| st.set_sidebar_tab(value))
            .child(
                text(LABELS[idx])
                    .key(format!("{}-label", KEYS[idx]))
                    .font(theme.text(size::TINY, 500.0))
                    .color(if selected { theme.fg } else { theme.muted }),
            );
        if let Some(color) = dot {
            tab = tab.child(kit::dot(color, 6.0).key(dot_key(value)));
        }
        track = track.child(tab);
    }
    let add = match active {
        Tab::Personal => Some(kit::add_button(
            theme,
            "new-personal-bot",
            "New personal bot",
            |st: &mut State| st.open_new_personal_bot_dialog(),
        )),
        Tab::Projects => Some(kit::add_button(
            theme,
            "new-workspace",
            "New workspace",
            |st: &mut State| st.open_new_workspace(None),
        )),
        _ => None,
    };
    row()
        .key("sidebar-tabs-header")
        .w_full()
        .h(40.0)
        .px(8.0)
        .center_y()
        .border_sides([0.0, 0.0, 1.0, 0.0], theme.hairline)
        .child(track)
        .child(row().grow(1.0))
        .children(add)
}
