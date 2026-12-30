//! The far-left rail of a wide window, as `LeftNavRail.tsx` on main: 49 px wide, icons only (name
//! in the tooltip), Automations and Memories at the top, Settings at the bottom in its own strip.
//! The active page gets an accent wash and a bar at the edge, so colour is not the only cue.

use rune::{El, Icon, col, el, row};

use crate::ui::State;
use crate::ui::automations::open_automations_page;
use crate::ui::kit::{Theme, focusable, icons, radius};
use crate::ui::state::ActivePage;

/// Width of the rail (`w-[49px]`).
pub const WIDTH: f32 = 49.0;
/// The hit area of a button (`h-10 w-10`); its surface is [`SURFACE`].
const BUTTON: f32 = 40.0;
const SURFACE: f32 = 32.0;
/// Height of the strip with the Settings button (`h-[41px]`).
const STRIP: f32 = 41.0;

/// A button of the rail.
fn button(
    theme: &Theme,
    key: &'static str,
    icon: &'static Icon,
    label: &'static str,
    active: bool,
    on_press: fn(&mut State),
) -> El {
    let ink = if active { theme.accent } else { theme.muted };
    let mut surface = focusable(row(), theme)
        .key(key)
        .size(SURFACE, SURFACE)
        .shrink_by(0.0)
        .radius(radius::S)
        .center()
        .role("button")
        .label(label)
        .help(label)
        .checked(active)
        .on_press(on_press)
        .child(icons::view(icon, 18.0, ink));
    surface = if active {
        surface.fill(theme.accent.alpha(0.14))
    } else {
        surface.hover_fill(theme.fg.alpha(0.08))
    };
    let mut slot = row().size(BUTTON, BUTTON).shrink_by(0.0).center();
    if active {
        // The bar at the edge: it sits against the rail's left edge, 4 px outside the slot.
        slot = slot.child(
            el().key(format!("{key}-bar"))
                .pin(Some(-4.0), Some(10.0), None, None)
                .w(3.0)
                .h(20.0)
                .radius(1.5)
                .fill(theme.accent),
        );
    }
    slot.child(surface)
}

/// The rail, full height. `lights_room` is room kept above it for a Mac's window buttons.
pub fn view(s: &State, theme: &Theme, lights_room: f32) -> El {
    let top = col()
        .gap(4.0)
        .items_center()
        .child(button(
            theme,
            "rail-automations",
            &icons::CALENDAR,
            "Automations",
            s.active_page == ActivePage::Automations,
            open_automations_page,
        ))
        .child(button(
            theme,
            "rail-memories",
            &icons::BRAIN,
            "Memories",
            s.active_page == ActivePage::Memories,
            State::open_memories_page,
        ));
    let bottom = row()
        .w_full()
        .h(STRIP)
        .shrink_by(0.0)
        .center()
        .border_sides([1.0, 0.0, 0.0, 0.0], theme.hairline)
        .child(button(
            theme,
            "rail-settings",
            &icons::SETTINGS,
            "Settings",
            s.app_settings.open,
            |st: &mut State| st.open_app_settings(None),
        ));
    col()
        .key("rail")
        .w(WIDTH)
        .h_full()
        .shrink_by(0.0)
        .items_center()
        .fill(theme.panel)
        .border_sides([0.0, 0.0, 1.0, 0.0], theme.hairline)
        .role("navigation")
        .label("Primary navigation")
        .children((lights_room > 0.0).then(|| {
            row()
                .key("rail-titlebar")
                .w_full()
                .h(lights_room)
                .shrink_by(0.0)
                .window_drag()
        }))
        .child(el().h(7.0).shrink_by(0.0))
        .child(top)
        .child(el().grow(1.0))
        .child(bottom)
}
