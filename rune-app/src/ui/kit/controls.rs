//! Form and settings controls: single-line text field, multi-line text area, interactive switch,
//! checkbox row, and select dropdown. Plain data and callbacks only.

use rune::{
    Color, Cursor, El, IntoPressHandler, Key, KeyEvent, ScrollSpec, Shadow, TextEdit, Tx, col, el,
    row, text, text_input,
};

use super::theme::{radius, size, space};
use super::{Theme, dropdown, focusable, icons, placeholder};

fn glow(spread: f32, blur: f32, color: Color) -> Shadow {
    Shadow {
        x: 0.0,
        y: 0.0,
        blur,
        spread,
        color,
        inset: false,
    }
}

/// Visual state options for [`text_field`] and [`text_area`].
pub struct TextField<'a, S> {
    pub key: &'a str,
    pub label: Option<&'a str>,
    pub value: &'a TextEdit,
    pub placeholder: &'a str,
    pub hint: Option<&'a str>,
    pub error: Option<&'a str>,
    pub max_len: Option<usize>,
    pub mono: bool,
    pub disabled: bool,
    pub edit: fn(&mut S) -> &mut TextEdit,
    pub changed: fn(&mut S, &mut Tx),
}

fn field_shell(
    theme: &Theme,
    focused: bool,
    disabled: bool,
    has_error: bool,
    inner: El,
    height: Option<f32>,
    py: f32,
) -> El {
    let border = if has_error {
        theme.danger.alpha(0.75)
    } else if focused && !disabled {
        theme.accent.alpha(0.65)
    } else {
        theme.border
    };
    let fill = if focused && !disabled {
        theme.fg.alpha(0.06)
    } else {
        theme.fg.alpha(0.04)
    };
    let mut box_el = row()
        .w_full()
        .px(space::M)
        .py(py)
        .radius(radius::L)
        .fill(fill)
        .border(1.0, border)
        .child(inner);
    if let Some(h) = height {
        box_el = box_el.h(h).center_y();
    }
    if focused && !disabled {
        let ring = if has_error {
            theme.danger.alpha(0.18)
        } else {
            theme.accent.alpha(0.16)
        };
        box_el = box_el.box_shadow(glow(2.5, 4.0, ring));
    }
    if disabled {
        box_el = box_el.opacity(0.5).inert();
    }
    box_el
}

fn labelled_wrap(
    theme: &Theme,
    label: Option<&str>,
    control: El,
    hint: Option<&str>,
    error: Option<&str>,
) -> El {
    let mut out = col().w_full().gap(space::XS + 2.0);
    if let Some(label) = label {
        out = out.child(
            text(label.to_owned())
                .font(theme.text(size::UI, 500.0))
                .color(theme.fg)
                .w_full(),
        );
    }
    out = out.child(control);
    if let Some(err) = error {
        out = out.child(
            text(err.to_owned())
                .font(theme.text(size::SMALL - 0.5, 450.0))
                .color(theme.danger)
                .wrap()
                .w_full(),
        );
    } else if let Some(hint) = hint {
        out = out.child(
            text(hint.to_owned())
                .font(theme.text(size::SMALL - 0.5, 400.0))
                .color(theme.muted)
                .wrap()
                .w_full(),
        );
    }
    out
}

/// A single-line text input with optional label, hint and error message.
pub fn text_field<S: 'static>(theme: &Theme, spec: TextField<'_, S>) -> El {
    let style = if spec.mono {
        theme.mono(size::UI)
    } else {
        theme.text(size::UI, 400.0)
    };
    let mut input = text_input(spec.value, style)
        .key(spec.key.to_owned())
        .placeholder(placeholder(spec.placeholder), theme.faint)
        .color(theme.fg)
        .caret_color(theme.accent)
        .label(spec.label.unwrap_or(spec.placeholder).to_owned())
        .single_line()
        .grow(1.0)
        .min_w(0.0);
    if let Some(max) = spec.max_len {
        input = input.max_len(max);
    }
    if !spec.disabled {
        input = input.on_edit(spec.edit).on_input_change(spec.changed);
    }
    let box_el = field_shell(
        theme,
        spec.value.focused,
        spec.disabled,
        spec.error.is_some(),
        input,
        Some(38.0),
        0.0,
    );
    labelled_wrap(theme, spec.label, box_el, spec.hint, spec.error)
}

/// Options for [`text_field_cb`].
pub struct TextFieldCb<'a> {
    pub key: &'a str,
    pub value: &'a TextEdit,
    pub placeholder: &'a str,
    pub label: &'a str,
    pub mono: bool,
    pub disabled: bool,
    pub error: bool,
    pub max_len: Option<usize>,
}

/// A single-line text input whose closures capture state (for nested drafts or editors).
pub fn text_field_cb<S: 'static>(
    theme: &Theme,
    spec: TextFieldCb<'_>,
    edit: impl for<'a> Fn(&'a mut S) -> &'a mut TextEdit + 'static,
    changed: impl Fn(&mut S, &mut Tx) + 'static,
) -> El {
    let style = if spec.mono {
        theme.mono(size::UI)
    } else {
        theme.text(size::UI, 400.0)
    };
    let mut input = text_input(spec.value, style)
        .key(spec.key.to_owned())
        .placeholder(placeholder(spec.placeholder), theme.faint)
        .color(theme.fg)
        .caret_color(theme.accent)
        .label(spec.label.to_owned())
        .single_line()
        .grow(1.0)
        .min_w(0.0);
    if let Some(max) = spec.max_len {
        input = input.max_len(max);
    }
    if !spec.disabled {
        input = input.on_edit(edit).on_input_change(changed);
    }
    field_shell(
        theme,
        spec.value.focused,
        spec.disabled,
        spec.error,
        input,
        Some(38.0),
        0.0,
    )
}

/// A multi-line text field with optional label, hint and error message.
pub struct TextArea<'a, S> {
    pub key: &'a str,
    pub label: Option<&'a str>,
    pub value: &'a TextEdit,
    pub placeholder: &'a str,
    pub hint: Option<&'a str>,
    pub error: Option<&'a str>,
    pub min_h: f32,
    pub max_h: f32,
    pub mono: bool,
    pub disabled: bool,
    pub edit: fn(&mut S) -> &mut TextEdit,
    pub changed: fn(&mut S, &mut Tx),
}

pub fn text_area<S: 'static>(theme: &Theme, spec: TextArea<'_, S>) -> El {
    let style = if spec.mono {
        theme.mono(size::SMALL + 0.5)
    } else {
        theme.text(size::UI, 400.0)
    };
    let mut input = text_input(spec.value, style)
        .key(spec.key.to_owned())
        .placeholder(placeholder(spec.placeholder), theme.faint)
        .color(theme.fg)
        .caret_color(theme.accent)
        .label(spec.label.unwrap_or(spec.placeholder).to_owned())
        .w_full()
        .min_h(spec.min_h)
        .max_h(spec.max_h)
        .return_inserts_newline(true)
        .indent_with_tab(false);
    if !spec.disabled {
        input = input.on_edit(spec.edit).on_input_change(spec.changed);
    }
    let box_el = field_shell(
        theme,
        spec.value.focused,
        spec.disabled,
        spec.error.is_some(),
        input,
        None,
        space::S + 2.0,
    );
    labelled_wrap(theme, spec.label, box_el, spec.hint, spec.error)
}

/// A real interactive on/off switch with keyboard support (Enter / Space) and focus ring.
pub fn switch<S: 'static>(
    theme: &Theme,
    key: &str,
    label: &str,
    checked: bool,
    disabled: bool,
    on_toggle: impl Fn(&mut S) + Clone + 'static,
) -> El {
    let knob = el()
        .size(16.0, 16.0)
        .radius(8.0)
        .fill(if checked {
            theme.accent_fg
        } else {
            theme.canvas
        })
        .shadow(0.0, 2.0, Color::BLACK.alpha(0.2));
    let mut track = row()
        .key(key.to_owned())
        .size(36.0, 20.0)
        .shrink_by(0.0)
        .px(2.0)
        .radius(radius::PILL)
        .center_y()
        .role("switch")
        .label(format!("{label}: {}", if checked { "On" } else { "Off" }))
        .fill(if checked {
            theme.accent
        } else {
            theme.fg.alpha(0.18)
        })
        .child(knob);
    track = if checked {
        track.justify_end()
    } else {
        track.justify_start()
    };
    if disabled {
        return track.disabled(true).opacity(0.45);
    }
    let press = on_toggle.clone();
    focusable(track, theme)
        .on_press(move |s: &mut S| press(s))
        .on_key(move |s: &mut S, event: &KeyEvent, _| {
            if matches!(event.key, Key::Enter) || matches!(&event.key, Key::Text(c) if c == " ") {
                on_toggle(s);
                true
            } else {
                false
            }
        })
}

/// A clickable checkbox row with title and help text (matches the web's Behavior rows).
pub fn checkbox_row<M>(
    theme: &Theme,
    key: &str,
    title: &str,
    hint: Option<&str>,
    checked: bool,
    disabled: bool,
    on_toggle: impl IntoPressHandler<M>,
) -> El {
    let box_mark = row()
        .size(16.0, 16.0)
        .shrink_by(0.0)
        .mt(2.0)
        .radius(4.0)
        .center()
        .fill(if checked {
            theme.accent
        } else {
            theme.fg.alpha(0.05)
        })
        .border(1.0, if checked { theme.accent } else { theme.border })
        .children(checked.then(|| icons::view(&icons::TICK, 11.0, theme.accent_fg)));
    let mut words = col().grow(1.0).min_w(0.0).gap(space::HAIR).child(
        text(title.to_owned())
            .font(theme.text(size::CARD, 500.0))
            .color(theme.fg)
            .wrap()
            .w_full(),
    );
    if let Some(hint) = hint {
        words = words.child(
            text(hint.to_owned())
                .font(theme.text(size::SMALL, 400.0))
                .color(theme.muted)
                .wrap()
                .w_full(),
        );
    }
    let body = row()
        .key(key.to_owned())
        .w_full()
        .px(space::L)
        .py(space::M)
        .gap(space::M)
        .items_start()
        .role("checkbox")
        .label(format!("{title}: {}", if checked { "On" } else { "Off" }))
        .child(box_mark)
        .child(words);
    if disabled {
        return body.disabled(true).opacity(0.5);
    }
    focusable(body, theme)
        .hover_fill(theme.fg.alpha(0.025))
        .on_press(on_toggle)
}

/// One option for [`select`].
pub struct SelectOption<'a> {
    pub value: &'a str,
    pub label: &'a str,
}

/// Options for [`select`].
pub struct Select<'a> {
    pub key: &'a str,
    pub label: &'a str,
    pub options: &'a [SelectOption<'a>],
    pub current: &'a str,
    pub open: bool,
    pub disabled: bool,
    pub error: bool,
}

/// The closed control of a choice from a list; [`select_menu`] is the open list.
pub fn select<S: 'static>(
    theme: &Theme,
    spec: Select<'_>,
    on_toggle: impl Fn(&mut S) + 'static,
) -> El {
    let selected_label = spec
        .options
        .iter()
        .find(|o| o.value == spec.current)
        .map(|o| o.label)
        .unwrap_or(spec.current);
    let border = if spec.error {
        theme.danger.alpha(0.75)
    } else if spec.open && !spec.disabled {
        theme.accent.alpha(0.65)
    } else {
        theme.border
    };
    let trigger = row()
        .key(spec.key.to_owned())
        .h(36.0)
        .min_w(110.0)
        .px(space::M)
        .gap(space::S)
        .center_y()
        .radius(radius::L)
        .fill(theme.fg.alpha(0.045))
        .border(1.0, border)
        .role("combobox")
        .label(format!("{}: {selected_label}", spec.label))
        .child(
            text(selected_label.to_owned())
                .font(theme.text(size::UI, 450.0))
                .color(theme.fg)
                .grow(1.0)
                .min_w(0.0)
                .truncate(),
        )
        .child(icons::view(
            if spec.open {
                &icons::CHEVRON_UP
            } else {
                &icons::CHEVRON_DOWN
            },
            13.0,
            theme.muted,
        ));
    if spec.disabled {
        trigger.disabled(true).opacity(0.5)
    } else {
        focusable(trigger, theme)
            .cursor(Cursor::Pointer)
            .hover_fill(theme.fg.alpha(0.07))
            .on_press(on_toggle)
    }
}

/// The options of an open [`select`], floating under it. Put it last in the window's root.
pub fn select_menu<S: 'static>(
    theme: &Theme,
    key: &str,
    options: &[SelectOption<'_>],
    current: &str,
    width: f32,
    on_pick: impl Fn(&mut S, usize) + Clone + 'static,
    dismiss: impl Fn(&mut S) + 'static,
) -> El {
    let mut list = col()
        .key(format!("{key}-list"))
        .w_full()
        .padding(space::XS)
        .gap(space::HAIR)
        .max_h(264.0)
        .min_h(0.0)
        .shrink_by(1.0)
        .scroll(ScrollSpec {
            stick_bottom: false,
        });
    for (i, option) in options.iter().enumerate() {
        let active = option.value == current;
        let pick = on_pick.clone();
        let mut item = focusable(row(), theme)
            .key(format!("{key}-opt-{i}"))
            .w_full()
            .h(32.0)
            .shrink_by(0.0)
            .px(space::S)
            .gap(space::S)
            .center_y()
            .radius(radius::S)
            .role("option")
            .label(option.label.to_owned())
            .on_press(move |s: &mut S| pick(s, i))
            .child(
                text(option.label.to_owned())
                    .font(theme.text(size::UI, if active { 600.0 } else { 400.0 }))
                    .color(if active { theme.fg } else { theme.muted })
                    .grow(1.0)
                    .min_w(0.0)
                    .truncate(),
            );
        if active {
            item = item
                .autofocus()
                .fill(theme.accent.alpha(0.12))
                .child(icons::view(&icons::TICK, 12.0, theme.accent));
        } else {
            item = item.hover_fill(theme.fg.alpha(0.05));
        }
        list = list.child(item);
    }
    dropdown(theme, &format!("{key}-menu"), key, width, dismiss, list)
}
