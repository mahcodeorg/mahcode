//! The message box: a panel that glows while it has the keyboard, a growing text field and a
//! toolbar with what to the left and the action button to the right.

use rune::{
    Color, Cursor, Easing, El, IntoPressHandler, LoopSpec, Shadow, ShadowBeat, ShadowSequence,
    TextEdit, TextStyle, Tx, col, row, text, text_input,
};

use super::theme::{radius, size, space};
use super::{Theme, engine_key, focusable, icons, placeholder, provider_icon};

/// Line height and padding of the message field (web `Composer.tsx`: `px-3 pt-2 pb-1 text-[15px] leading-6`).
const FIELD_SIZE: f32 = 15.0;
const FIELD_LINE_H: f32 = 24.0;
const FIELD_PAD_X: f32 = 12.0;
const FIELD_PAD_TOP: f32 = 8.0;
const FIELD_PAD_BOTTOM: f32 = 4.0;
const FIELD_PAD_Y: f32 = FIELD_PAD_TOP + FIELD_PAD_BOTTOM;
/// Outer padding of the composer box (`p-1.5`).
const BOX_PAD: f32 = 6.0;

/// What the field shows and reports.
pub struct Field<'a, S> {
    pub key: &'a str,
    pub value: &'a TextEdit,
    pub placeholder: &'a str,
    /// The text behind `value`, for typing.
    pub edit: fn(&mut S) -> &mut TextEdit,
    /// Return without Shift; Shift+Return makes a new line.
    pub submit: fn(&mut S, &mut Tx),
    pub changed: fn(&mut S, &mut Tx),
}

/// The multi-line text field of a [`panel`].
pub fn field<S: 'static>(theme: &Theme, field: Field<'_, S>) -> El {
    let scale = theme.font_scale;
    let size = FIELD_SIZE * scale;
    let line_h = (FIELD_LINE_H * scale).round();
    let style = TextStyle::new(size, 400.0).lh(line_h);
    text_input(field.value, style)
        .key(field.key.to_owned())
        .placeholder(placeholder(field.placeholder), theme.faint)
        .color(theme.fg)
        .caret_color(theme.accent)
        .label("Message")
        .w_full()
        .min_w(0.0)
        .wrap_anywhere()
        .px(FIELD_PAD_X)
        .pt(FIELD_PAD_TOP)
        .pb(FIELD_PAD_BOTTOM)
        .min_h(36.0 * scale + FIELD_PAD_Y)
        .max_h(12.0 * line_h + FIELD_PAD_Y)
        .on_edit(field.edit)
        .on_submit(field.submit)
        .on_input_change(field.changed)
}

/// The box around the field and the toolbar. `focused` is whether the keyboard is in it, which
/// `on_focus` reports.
pub fn panel<S: 'static>(
    theme: &Theme,
    focused: bool,
    on_focus: fn(&mut S, bool, &mut Tx),
    field: El,
    leading: Vec<El>,
    action: El,
) -> El {
    let border = if focused {
        theme.accent.alpha(0.7)
    } else {
        theme.border
    };
    let glow = |spread: f32, blur: f32, color: Color| Shadow {
        x: 0.0,
        y: 0.0,
        blur,
        spread,
        color,
        inset: false,
    };
    let toolbar = row()
        .w_full()
        .px(space::XS)
        .pb(space::XS)
        .gap(space::XS)
        .center_y()
        // What the toolbar says gives way, so the button at the right never leaves the box.
        .child(
            row()
                .grow(1.0)
                .min_w(0.0)
                .gap(space::XS)
                .center_y()
                .children(leading),
        )
        .child(action);
    let mut panel = col()
        .w_full()
        .min_w(0.0)
        .padding(BOX_PAD)
        .radius(radius::L)
        .fill(theme.panel)
        .border(1.0, border)
        .on_focus_within_change(on_focus)
        .child(field)
        .child(toolbar);
    if focused {
        panel = panel.box_shadow(glow(3.0, 6.0, theme.accent.alpha(0.16)));
    }
    panel
}

const COMPOSER_BREATHE_SECS: f64 = 2.4;

const COMPOSER_BREATHE_BEATS: &[ShadowBeat] = &[
    ShadowBeat::new(0.0).blur(18.0).spread(-6.0).alpha(0.35),
    ShadowBeat::new(COMPOSER_BREATHE_SECS * 0.5)
        .blur(26.0)
        .spread(2.0)
        .alpha(0.55)
        .easing(Easing::EASE_IN_OUT),
    ShadowBeat::new(COMPOSER_BREATHE_SECS)
        .blur(18.0)
        .spread(-6.0)
        .alpha(0.35)
        .easing(Easing::EASE_IN_OUT),
];

/// Applies the running-turn breathing border and glow (`.composer-running` in `index.css`) to a
/// [`panel`] without changing its layout.
pub fn running_glow(theme: &Theme, panel: El, focused: bool) -> El {
    let border = if focused {
        theme.accent.alpha(0.7)
    } else {
        theme.accent.alpha(0.55)
    };
    let panel = panel.border(1.0, border);
    if theme.avatar_motion {
        panel
            .box_shadow(Shadow {
                x: 0.0,
                y: 0.0,
                blur: 18.0,
                spread: -6.0,
                color: theme.accent,
                inset: false,
            })
            .looping(LoopSpec::shadow(
                ShadowSequence::new(COMPOSER_BREATHE_BEATS).repeating(),
            ))
    } else {
        panel.box_shadow(Shadow {
            x: 0.0,
            y: 0.0,
            blur: 0.0,
            spread: 3.0,
            color: theme.accent.alpha(0.14),
            inset: false,
        })
    }
}

/// The round button at the right of the toolbar.
fn round<M>(theme: &Theme, key: &str, label: &str, on_press: impl IntoPressHandler<M>) -> El {
    focusable(row(), theme)
        .key(key.to_owned())
        .size(32.0, 32.0)
        .shrink_by(0.0)
        .radius(radius::PILL)
        .center()
        .role("button")
        .label(label.to_owned())
        .help(label.to_owned())
        .on_press(on_press)
}

/// Sends; dimmed and inert while there is nothing to send.
pub fn send_button<M>(theme: &Theme, ready: bool, on_press: impl IntoPressHandler<M>) -> El {
    let (fill, ink) = if ready {
        (theme.accent, theme.accent_fg)
    } else {
        (theme.raised, theme.faint)
    };
    round(theme, "send", "Send", on_press)
        .fill(fill)
        .disabled(!ready)
        .child(icons::view(&icons::SEND_UP, 15.0, ink))
}

/// Stops the running work; inert once pressed.
pub fn stop_button<M>(theme: &Theme, stopping: bool, on_press: impl IntoPressHandler<M>) -> El {
    round(theme, "stop", "Stop", on_press)
        .fill(if stopping { theme.raised } else { theme.fg })
        .disabled(stopping)
        .child(row().size(11.0, 11.0).radius(2.5).fill(if stopping {
            theme.faint
        } else {
            theme.canvas
        }))
}

/// Which model answers and how hard it thinks. Without `on_press` it only says so.
pub fn model_label<M>(
    theme: &Theme,
    model_id: Option<&str>,
    name: &str,
    effort: Option<&str>,
    on_press: Option<impl IntoPressHandler<M>>,
) -> El {
    let icon = match model_id.and_then(engine_key) {
        Some(engine) => provider_icon(theme, engine, 15.0)
            .unwrap_or_else(|| {
                icons::view(&icons::CHIP, 15.0, theme.muted)
                    .role("img")
                    .label("Native model")
            })
            .key(format!("model-icon-{engine}")),
        None => icons::view(&icons::CHIP, 15.0, theme.muted)
            .role("img")
            .label("Native model")
            .key("model-icon-native"),
    };
    let mut words = row().min_w(0.0).shrink().center_y().child(
        text(name.to_owned())
            .key("model-name")
            .font(theme.text(size::UI, 500.0))
            .color(theme.fg)
            .truncate()
            .min_w(0.0),
    );
    if let Some(effort) = effort {
        // The gap is part of the words, so that it goes with them.
        words = words.child(
            text(format!("\u{a0}\u{a0}· {effort}"))
                .key("model-effort")
                .font(theme.text(size::UI, 400.0))
                .color(theme.faint)
                // In a narrow box the effort goes first, so that the name keeps the room.
                .truncate()
                .min_w(0.0)
                .shrink_by(1000.0),
        );
    }
    let chip = row()
        .key("model")
        .h(32.0)
        .min_w(0.0)
        .px(space::S)
        .gap(space::S)
        .radius(radius::M)
        .center_y()
        .child(icon)
        .child(words);
    let Some(on_press) = on_press else {
        return chip;
    };
    focusable(chip, theme)
        .role("button")
        .label(format!("Model: {name}"))
        .hover_fill(theme.raised)
        .on_press(on_press)
        .child(
            icons::view(&icons::CHEVRON_DOWN, 13.0, theme.muted)
                .key("model-chevron")
                .shrink_by(0.0),
        )
}

/// The git branch the chat works on; a press opens the list of branches.
pub fn branch_button<S: 'static>(
    theme: &Theme,
    name: &str,
    worktree: bool,
    hint: &str,
    disabled: bool,
    on_press: impl Fn(&mut S) + 'static,
) -> El {
    let (icon, color) = if worktree {
        (&icons::GIT_FORK, theme.accent)
    } else {
        (&icons::BRANCH, theme.muted)
    };
    let button = focusable(row(), theme)
        .key("branch")
        .h(32.0)
        .min_w(0.0)
        .px(space::S)
        .gap(space::XS)
        .center_y()
        .radius(radius::S)
        .role("button")
        .label(format!("Branch {name}"))
        .help(hint.to_owned())
        .child(icons::view(icon, 14.0, color))
        .child(
            text(name.to_owned())
                .font(theme.mono(size::SMALL))
                .color(color)
                .truncate()
                .min_w(0.0),
        )
        .child(icons::view(&icons::CHEVRON_DOWN, 12.0, theme.muted).shrink_by(0.0));
    if disabled {
        button.disabled(true).opacity(0.5)
    } else {
        button
            .cursor(Cursor::Pointer)
            .hover_fill(theme.raised)
            .on_press(on_press)
    }
}
