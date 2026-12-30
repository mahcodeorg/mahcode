//! General context menu anchored at a window point. Takes plain data and callbacks and knows
//! nothing of app state.
//!
//! Opens at `spec.at`, flips and shifts to stay inside the window, closes on Escape, outside
//! press, outside wheel scroll, and item selection. Supports ArrowUp, ArrowDown, Home, End and
//! Return, and restores focus to where it was when closed.

use std::rc::Rc;

use rune::{Align, Color, Cursor, El, Icon, Key, Shadow, Side, Tx, col, el, row, text};

use super::Theme;
use super::icons;
use super::theme::{radius, size, space};

/// Callback invoked when a menu item is selected.
pub type MenuAction<S> = Box<dyn Fn(&mut S, &mut Tx)>;

/// One action inside a [`menu`].
pub struct MenuItem<S: 'static> {
    pub key: String,
    pub label: String,
    pub icon: Option<&'static Icon>,
    pub lead: Option<Box<El>>,
    pub trail: Option<Box<El>>,
    pub disabled: bool,
    pub danger: bool,
    pub on_select: MenuAction<S>,
}

/// Either an action row, a non-selectable label, or a horizontal separator.
pub enum MenuEntry<S: 'static> {
    Item(MenuItem<S>),
    Label(String),
    Separator,
}

impl<S: 'static> MenuEntry<S> {
    pub fn item(
        key: impl Into<String>,
        label: impl Into<String>,
        icon: Option<&'static Icon>,
        on_select: impl Fn(&mut S, &mut Tx) + 'static,
    ) -> Self {
        MenuEntry::Item(MenuItem {
            key: key.into(),
            label: label.into(),
            icon,
            lead: None,
            trail: None,
            disabled: false,
            danger: false,
            on_select: Box::new(on_select),
        })
    }

    pub fn label(label: impl Into<String>) -> Self {
        MenuEntry::Label(label.into())
    }

    pub fn lead(mut self, lead: El) -> Self {
        if let MenuEntry::Item(item) = &mut self {
            item.lead = Some(Box::new(lead));
        }
        self
    }

    pub fn trail(mut self, trail: El) -> Self {
        if let MenuEntry::Item(item) = &mut self {
            item.trail = Some(Box::new(trail));
        }
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        if let MenuEntry::Item(item) = &mut self {
            item.disabled = disabled;
        }
        self
    }

    pub fn danger(mut self, danger: bool) -> Self {
        if let MenuEntry::Item(item) = &mut self {
            item.danger = danger;
        }
        self
    }
}

/// Where a [`menu`] opens: a window point or a control's key.
#[derive(Clone, Debug, PartialEq)]
pub enum MenuAnchor {
    Point([f32; 2]),
    Key(String),
    /// Under (or over) the keyed control, lined up with its right end.
    KeyEnd(String),
}

/// Position, sizing and accessible label of a [`menu`].
pub struct MenuSpec<'a> {
    pub key: &'a str,
    pub label: &'a str,
    pub anchor: MenuAnchor,
    pub width: f32,
}

fn next_enabled(keys: &[String], current: Option<&str>, delta: isize) -> Option<String> {
    if keys.is_empty() {
        return None;
    }
    let idx = current
        .and_then(|c| keys.iter().position(|k| k == c))
        .map(|i| {
            let len = keys.len() as isize;
            ((i as isize + delta).rem_euclid(len)) as usize
        })
        .unwrap_or(if delta >= 0 { 0 } else { keys.len() - 1 });
    keys.get(idx).cloned()
}

/// Renders a floating context menu at `spec.at`. Put it last among the window root's children.
pub fn menu<S: 'static>(
    theme: &Theme,
    spec: MenuSpec<'_>,
    entries: Vec<MenuEntry<S>>,
    on_close: impl Fn(&mut S, &mut Tx) + 'static,
) -> El {
    let enabled_keys: Rc<Vec<String>> = Rc::new(
        entries
            .iter()
            .filter_map(|entry| match entry {
                MenuEntry::Item(item) if !item.disabled => Some(item.key.clone()),
                _ => None,
            })
            .collect(),
    );

    let mut surface = col()
        .key(spec.key.to_owned())
        .w(spec.width)
        .py(space::XS)
        .px(space::XS)
        .gap(1.0)
        .radius(radius::L)
        .fill(theme.panel)
        .border(1.0, theme.border)
        .box_shadow(Shadow {
            x: 0.0,
            y: 10.0,
            blur: 28.0,
            spread: 0.0,
            color: Color::srgb(0x000000).alpha(if theme.dark { 0.55 } else { 0.18 }),
            inset: false,
        })
        .role("menu")
        .label(spec.label.to_owned());
    surface = match spec.anchor {
        MenuAnchor::Point([x, y]) => {
            surface.anchored_rect_fit([x, y, 1.0, 1.0], Side::Bottom, Align::Start, 0.0)
        }
        MenuAnchor::Key(key) => surface.anchored_fit(key, Side::Bottom, Align::Start, 2.0),
        MenuAnchor::KeyEnd(key) => surface.anchored_fit(key, Side::Bottom, Align::End, 2.0),
    }
    .anchored_flip(true)
    .anchored_shift(true)
    .anchored_margin(8.0)
    .modal_tx(true, on_close)
    .modal_wheel_outside(true);

    let nav_keys = Rc::clone(&enabled_keys);
    surface = surface.key_layer(move |_s: &mut S, ev, tx| {
        let current = tx.focused();
        let target = match ev.key {
            Key::Down => next_enabled(&nav_keys, current, 1),
            Key::Up => next_enabled(&nav_keys, current, -1),
            Key::Home => nav_keys.first().cloned(),
            Key::End => nav_keys.last().cloned(),
            _ => return false,
        };
        if let Some(key) = target {
            tx.focus(key, true);
        }
        true
    });

    let mut focused_first = false;
    for (idx, entry) in entries.into_iter().enumerate() {
        match entry {
            MenuEntry::Label(title) => {
                surface = surface.child(
                    row()
                        .key(format!("{}-lbl-{idx}", spec.key))
                        .w_full()
                        .px(space::S)
                        .pt(space::XS + 2.0)
                        .pb(space::XS)
                        .child(
                            text(title)
                                .font(theme.text(size::TINY, 600.0))
                                .color(theme.faint),
                        ),
                );
            }
            MenuEntry::Separator => {
                surface = surface.child(
                    el().key(format!("{}-sep-{idx}", spec.key))
                        .w_full()
                        .h(1.0)
                        .my(space::XS)
                        .fill(theme.border.alpha(0.75)),
                );
            }
            MenuEntry::Item(item) => {
                let ink = if item.disabled {
                    theme.faint
                } else if item.danger {
                    theme.danger
                } else {
                    theme.fg
                };
                let icon_ink = if item.disabled {
                    theme.faint
                } else if item.danger {
                    theme.danger
                } else {
                    theme.muted
                };
                let hover_fill = if item.danger {
                    theme.danger.alpha(0.12)
                } else {
                    theme.hover
                };
                let mut row_el = row()
                    .key(item.key)
                    .w_full()
                    .min_h(30.0 * theme.font_scale)
                    .px(space::S)
                    .py(5.0)
                    .gap(space::S)
                    .center_y()
                    .radius(radius::S)
                    .role("menuitem")
                    .label(item.label.clone());
                if let Some(lead) = item.lead {
                    row_el = row_el.child(*lead);
                } else if let Some(icon) = item.icon {
                    row_el = row_el.child(icons::view(icon, 14.0, icon_ink));
                }
                row_el = row_el.child(
                    text(item.label)
                        .font(theme.text(size::UI, 450.0))
                        .color(ink)
                        .truncate()
                        .grow(1.0)
                        .min_w(0.0),
                );
                if let Some(trail) = item.trail {
                    row_el = row_el.child(*trail);
                }
                if item.disabled {
                    row_el = row_el.disabled(true).opacity(0.5);
                } else {
                    let select = item.on_select;
                    row_el = row_el
                        .focusable(true)
                        .press_on_return()
                        .focus_ring(2.0, -1.0, theme.accent)
                        .cursor(Cursor::Pointer)
                        .hover_fill(hover_fill)
                        .on_press(move |s: &mut S, tx: &mut Tx| select(s, tx));
                    if !focused_first {
                        row_el = row_el.autofocus();
                        focused_first = true;
                    }
                }
                surface = surface.child(row_el);
            }
        }
    }
    surface
}

/// Static preview of a menu card (no modal trap), for the component gallery.
pub fn menu_preview<S: 'static>(
    theme: &Theme,
    spec_key: &str,
    width: f32,
    entries: Vec<MenuEntry<S>>,
) -> El {
    let mut card = col()
        .key(spec_key.to_owned())
        .w(width)
        .py(space::XS)
        .px(space::XS)
        .gap(1.0)
        .radius(radius::L)
        .fill(theme.panel)
        .border(1.0, theme.border)
        .box_shadow(Shadow {
            x: 0.0,
            y: 8.0,
            blur: 20.0,
            spread: 0.0,
            color: Color::srgb(0x000000).alpha(if theme.dark { 0.45 } else { 0.14 }),
            inset: false,
        });
    for (idx, entry) in entries.into_iter().enumerate() {
        match entry {
            MenuEntry::Label(title) => {
                card = card.child(
                    row()
                        .key(format!("{spec_key}-lbl-{idx}"))
                        .w_full()
                        .px(space::S)
                        .pt(space::XS + 2.0)
                        .pb(space::XS)
                        .child(
                            text(title)
                                .font(theme.text(size::TINY, 600.0))
                                .color(theme.faint),
                        ),
                );
            }
            MenuEntry::Separator => {
                card = card.child(
                    el().key(format!("{spec_key}-sep-{idx}"))
                        .w_full()
                        .h(1.0)
                        .my(space::XS)
                        .fill(theme.border.alpha(0.75)),
                );
            }
            MenuEntry::Item(item) => {
                let ink = if item.disabled {
                    theme.faint
                } else if item.danger {
                    theme.danger
                } else {
                    theme.fg
                };
                let icon_ink = if item.disabled {
                    theme.faint
                } else if item.danger {
                    theme.danger
                } else {
                    theme.muted
                };
                let mut r = row()
                    .key(item.key)
                    .w_full()
                    .min_h(30.0 * theme.font_scale)
                    .px(space::S)
                    .py(5.0)
                    .gap(space::S)
                    .center_y()
                    .radius(radius::S);
                if let Some(lead) = item.lead {
                    r = r.child(*lead);
                } else if let Some(icon) = item.icon {
                    r = r.child(icons::view(icon, 14.0, icon_ink));
                }
                r = r.child(
                    text(item.label)
                        .font(theme.text(size::UI, 450.0))
                        .color(ink)
                        .truncate()
                        .grow(1.0)
                        .min_w(0.0),
                );
                if let Some(trail) = item.trail {
                    r = r.child(*trail);
                }
                if item.disabled {
                    r = r.opacity(0.5);
                }
                card = card.child(r);
            }
        }
    }
    card
}
