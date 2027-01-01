//! Transient toast notification shown at the bottom of the window. Plain data and callback;
//! knows nothing of app state.

use rune::{Color, El, IntoPressHandler, Shadow, row, text};

use super::theme::{radius, size, space};
use super::{Theme, icons};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ToastTone {
    Info,
    Error,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Toast {
    pub id: u64,
    pub message: String,
    pub tone: ToastTone,
}

/// Renders one toast pill matching `frontend/src/components/ui/Toast.tsx`.
pub fn toast<M>(
    theme: &Theme,
    key: &str,
    message: &str,
    tone: ToastTone,
    on_dismiss: impl IntoPressHandler<M>,
) -> El {
    let (fill, border, ink, icon) = match tone {
        ToastTone::Info => (theme.raised, theme.border, theme.fg, &icons::CHECK),
        ToastTone::Error => (
            theme.danger.alpha(if theme.dark { 0.18 } else { 0.10 }),
            theme.danger.alpha(0.45),
            theme.danger,
            &icons::ALERT,
        ),
    };
    let role = match tone {
        ToastTone::Info => "status",
        ToastTone::Error => "alert",
    };
    row()
        .key(key.to_owned())
        .max_w(420.0)
        .min_h(34.0)
        .px(space::M)
        .py(space::XS)
        .gap(space::S)
        .center_y()
        .radius(radius::L)
        .fill(fill)
        .border(1.0, border)
        .box_shadow(Shadow {
            x: 0.0,
            y: 8.0,
            blur: 24.0,
            spread: 0.0,
            color: Color::srgb(0x000000).alpha(if theme.dark { 0.45 } else { 0.14 }),
            inset: false,
        })
        .role(role)
        .label(message.to_owned())
        .on_press(on_dismiss)
        .child(icons::view(icon, 13.0, ink))
        .child(
            text(message.to_owned())
                .font(theme.text(size::SMALL, 500.0))
                .color(ink)
                .wrap()
                .min_w(0.0)
                .shrink(),
        )
}

/// Floating bottom-center overlay holding the active toast. Put last among the window root's
/// children so nothing clips it.
pub fn toast_layer<M>(theme: &Theme, item: &Toast, on_dismiss: impl IntoPressHandler<M>) -> El {
    row()
        .key("toast-layer")
        .pin(
            Some(space::L),
            None,
            Some(space::L),
            Some(space::XL + theme.insets.bottom_or_keyboard()),
        )
        .justify_center()
        .child(toast(
            theme,
            &format!("toast-{}", item.id),
            &item.message,
            item.tone,
            on_dismiss,
        ))
}
