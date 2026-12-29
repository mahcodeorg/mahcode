//! Reusable segmented tab bar with sliding indicator and arrow-key navigation.

use rune::{Anim, Color, El, Key, Spring, Transition, Tx, el, row, text};

use super::theme::{radius, size, space};
use super::{Theme, focusable};

/// One option of [`segmented`].
pub struct Segment<'a, T: Copy + PartialEq + 'static> {
    pub value: T,
    pub label: String,
    pub _marker: std::marker::PhantomData<&'a ()>,
}

impl<T: Copy + PartialEq + 'static> Segment<'_, T> {
    pub fn new(value: T, label: impl Into<String>) -> Self {
        Self {
            value,
            label: label.into(),
            _marker: std::marker::PhantomData,
        }
    }
}

pub fn segmented<S: 'static, T: Copy + PartialEq + 'static>(
    theme: &Theme,
    key: &str,
    aria_label: &str,
    options: &[Segment<'_, T>],
    active: T,
    on_change: impl Fn(&mut S, T) + Clone + 'static,
) -> El {
    segmented_motion(
        theme, key, aria_label, options, active, None, false, on_change,
    )
}

#[allow(clippy::too_many_arguments)]
pub fn segmented_motion<S: 'static, T: Copy + PartialEq + 'static>(
    theme: &Theme,
    key: &str,
    aria_label: &str,
    options: &[Segment<'_, T>],
    active: T,
    track_width: Option<f32>,
    reduced_motion: bool,
    on_change: impl Fn(&mut S, T) + Clone + 'static,
) -> El {
    let count = options.len();
    let active_idx = options.iter().position(|o| o.value == active).unwrap_or(0);
    let values: Vec<T> = options.iter().map(|o| o.value).collect();
    let pad = 3.0_f32;
    let gap = 2.0_f32;
    let anim: Anim = if reduced_motion {
        Anim::INSTANT
    } else {
        Anim::from(Spring::smooth(0.24, 0.0))
    };

    let mut tabs_row = row().w_full().gap(gap);
    for (idx, opt) in options.iter().enumerate() {
        let selected = opt.value == active;
        let val = opt.value;
        let cb = on_change.clone();
        let tab_values = values.clone();
        let cb_key = on_change.clone();
        let base_key = key.to_owned();
        let mut tab = focusable(row(), theme)
            .key(format!("{key}-{idx}"))
            .grow(1.0);
        tab = if track_width.is_some() {
            tab.min_w(0.0)
        } else {
            tab.shrink_by(0.0)
        };
        let mut label = text(opt.label.clone())
            .font(theme.text(size::SMALL, if selected { 600.0 } else { 450.0 }))
            .color(if selected { theme.fg } else { theme.muted });
        if track_width.is_some() {
            label = label.truncate();
        }
        let tab = tab
            .h(30.0)
            .px(space::S)
            .center()
            .radius(radius::S)
            .role("tab")
            .checked(selected)
            .label(opt.label.clone())
            .fill(if track_width.is_some() {
                Color::srgb_u8(0, 0, 0).alpha(0.0)
            } else if selected {
                theme.panel
            } else {
                Color::srgb_u8(0, 0, 0).alpha(0.0)
            })
            .hover_fill(if selected {
                if track_width.is_some() {
                    Color::srgb_u8(0, 0, 0).alpha(0.0)
                } else {
                    theme.panel
                }
            } else {
                theme.hover
            })
            .border(
                1.0,
                if selected && track_width.is_none() {
                    theme.border
                } else {
                    Color::srgb_u8(0, 0, 0).alpha(0.0)
                },
            )
            .transition(if reduced_motion {
                Transition::none()
            } else {
                Transition::opacity()
            })
            .on_key(move |s: &mut S, ev, tx: &mut Tx| {
                let delta: isize = match ev.key {
                    Key::Right | Key::Down => 1,
                    Key::Left | Key::Up => -1,
                    _ => return false,
                };
                if tab_values.is_empty() {
                    return false;
                }
                let len = tab_values.len() as isize;
                let next = ((idx as isize + delta).rem_euclid(len)) as usize;
                cb_key(s, tab_values[next]);
                tx.focus(format!("{base_key}-{next}"), true);
                true
            })
            .on_press(move |s: &mut S| cb(s, val))
            .child(label);
        tabs_row = tabs_row.child(tab);
    }

    let mut bar = row()
        .key(key.to_owned())
        .w_full()
        .padding(pad)
        .radius(radius::M)
        .fill(theme.fg.alpha(if theme.dark { 0.06 } else { 0.05 }))
        .border(1.0, theme.hairline)
        .role("tablist")
        .label(aria_label.to_owned());

    if let Some(w) = track_width
        && count > 0
    {
        let inner_w = (w - 2.0 * pad - 2.0).max(0.0);
        let slot_w = ((inner_w - gap * (count.saturating_sub(1) as f32)) / count as f32).max(0.0);
        let offset_x = active_idx as f32 * (slot_w + gap);
        let marker = row()
            .key(format!("{key}-marker-track"))
            .absolute(pad, pad)
            .h(30.0)
            .child(el().w(0.0).animated_width(offset_x, anim).shrink_by(0.0))
            .child(
                el().key(format!("{key}-marker"))
                    .w(slot_w)
                    .h(30.0)
                    .shrink_by(0.0)
                    .radius(radius::S)
                    .fill(theme.panel)
                    .border(1.0, theme.border),
            );
        bar = bar.child(marker).child(tabs_row);
    } else {
        bar = bar.child(tabs_row);
    }
    bar
}
