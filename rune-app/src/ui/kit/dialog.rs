//! A dialog over the window: a dimmed backdrop and a centred card. Focus stays inside it, and
//! Escape or a press on the backdrop closes it. Put it last among the window root's children.

use rune::{Color, El, IntoPressHandler, col, row, text};

use super::theme::{radius, size, space};
use super::{Look, Theme, icon_button, icons, small_button};

/// The surface of a dialog. `key` names it; its close button is `<key>-close`.
pub struct Dialog<'a> {
    pub key: &'a str,
    pub title: &'a str,
    pub subtitle: Option<String>,
    pub width: f32,
    pub body: El,
    pub footer: Option<El>,
}

pub fn dialog<S: 'static>(
    theme: &Theme,
    dialog: Dialog<'_>,
    on_close: impl Fn(&mut S) + Clone + 'static,
) -> El {
    dialog_tx(theme, dialog, move |s: &mut S, _: &mut rune::Tx| {
        on_close(s)
    })
}

pub fn dialog_tx<S: 'static>(
    theme: &Theme,
    dialog: Dialog<'_>,
    on_close: impl Fn(&mut S, &mut rune::Tx) + Clone + 'static,
) -> El {
    let mut names = col().grow(1.0).min_w(0.0).child(
        text(dialog.title.to_owned())
            .font(theme.text(size::BODY, 600.0))
            .color(theme.fg)
            .truncate(),
    );
    if let Some(subtitle) = dialog.subtitle {
        names = names.child(
            text(subtitle)
                .font(theme.text(size::TINY, 450.0))
                .color(theme.faint)
                .wrap()
                .w_full(),
        );
    }
    let close = on_close.clone();
    let header = row()
        .w_full()
        .pl(space::L)
        .pr(space::M)
        .py(space::M)
        .gap(space::M)
        .center_y()
        .child(names)
        .child(icon_button(
            theme,
            &format!("{}-close", dialog.key),
            &icons::CLOSE,
            "Close",
            move |s: &mut S, tx: &mut rune::Tx| close(s, tx),
        ));
    let dismiss = on_close;
    let surface = col()
        .key(dialog.key.to_owned())
        .w_full()
        .max_w(dialog.width)
        .max_h_frac(0.82)
        .min_h(0.0)
        .radius(radius::XL)
        .fill(theme.panel)
        .border(1.0, theme.border)
        .shadow(18.0, 48.0, Color::srgb_u8(0, 0, 0).alpha(0.35))
        .role("dialog")
        .label(dialog.title.to_owned())
        .modal_tx(true, move |s: &mut S, tx: &mut rune::Tx| dismiss(s, tx))
        .child(header)
        .child(dialog.body)
        .children(dialog.footer);
    let top_pad = space::L.max(theme.insets.top + space::S);
    let bottom_pad = space::L.max(theme.insets.bottom_or_keyboard() + space::S);
    let left_pad = space::L.max(theme.insets.left + space::S);
    let right_pad = space::L.max(theme.insets.right + space::S);
    col()
        .key(format!("{}-backdrop", dialog.key))
        .absolute(0.0, 0.0)
        .w_full()
        .h_full()
        .center()
        .pl(left_pad)
        .pr(right_pad)
        .pt(top_pad)
        .pb(bottom_pad)
        .fill(Color::srgb_u8(0, 0, 0).alpha(if theme.dark { 0.6 } else { 0.35 }))
        .child(surface)
}

/// Like [`dialog_tx`], but on narrow windows (`sheet == true`) rises from the bottom full width
/// like `Sheet.tsx`, with top-only rounded corners and a grabber bar.
pub fn sheet_dialog_tx<S: 'static>(
    theme: &Theme,
    dialog: Dialog<'_>,
    sheet: bool,
    on_close: impl Fn(&mut S, &mut rune::Tx) + Clone + 'static,
) -> El {
    if !sheet {
        return dialog_tx(theme, dialog, on_close);
    }
    let mut names = col().grow(1.0).min_w(0.0).child(
        text(dialog.title.to_owned())
            .font(theme.text(size::BODY, 600.0))
            .color(theme.fg)
            .truncate(),
    );
    if let Some(subtitle) = dialog.subtitle {
        names = names.child(
            text(subtitle)
                .font(theme.text(size::TINY, 450.0))
                .color(theme.faint)
                .wrap()
                .w_full(),
        );
    }
    let close = on_close.clone();
    let grabber = row().w_full().pt(space::S).pb(space::XS).center().child(
        rune::el()
            .w(36.0)
            .h(4.0)
            .radius(radius::PILL)
            .fill(theme.fg.alpha(0.2)),
    );
    let header = row()
        .w_full()
        .pl(space::L)
        .pr(space::S)
        .py(space::S)
        .gap(space::M)
        .center_y()
        .border_sides([0.0, 0.0, 1.0, 0.0], theme.hairline)
        .child(names)
        .child(icon_button(
            theme,
            &format!("{}-close", dialog.key),
            &icons::CLOSE,
            "Close",
            move |s: &mut S, tx: &mut rune::Tx| close(s, tx),
        ));
    let kb = theme.insets.keyboard;
    let safe_bottom_pad = if kb > 0.0 { 0.0 } else { theme.insets.bottom };
    let dismiss = on_close;
    let mut surface = col()
        .key(dialog.key.to_owned())
        .w_full()
        .max_h_frac(if kb > 0.0 { 0.92 } else { 0.90 })
        .min_h(0.0)
        .fill(theme.panel)
        .border(1.0, theme.border)
        .shadow(18.0, 48.0, Color::srgb_u8(0, 0, 0).alpha(0.35))
        .role("dialog")
        .label(dialog.title.to_owned())
        .modal_tx(true, move |s: &mut S, tx: &mut rune::Tx| dismiss(s, tx))
        .child(grabber)
        .child(header)
        .child(dialog.body)
        .children(dialog.footer)
        .children(
            (safe_bottom_pad > 0.0).then(|| rune::el().w_full().h(safe_bottom_pad).shrink_by(0.0)),
        );
    surface.vis.set_radii([radius::L, radius::L, 0.0, 0.0]);
    col()
        .key(format!("{}-backdrop", dialog.key))
        .absolute(0.0, 0.0)
        .w_full()
        .h_full()
        .pt(theme.insets.top)
        .pb(kb)
        .pl(theme.insets.left)
        .pr(theme.insets.right)
        .justify_end()
        .fill(Color::srgb_u8(0, 0, 0).alpha(if theme.dark { 0.6 } else { 0.35 }))
        .child(surface)
}

/// A question before something that cannot be taken back.
pub struct Confirm<'a> {
    pub key: &'a str,
    pub title: &'a str,
    pub message: String,
    pub confirm: &'a str,
    pub busy: bool,
    pub error: Option<String>,
}

/// The buttons are `<key>-cancel`, which has the focus, and `<key>-confirm`.
pub fn confirm<S: 'static, M>(
    theme: &Theme,
    ask: Confirm<'_>,
    on_cancel: impl Fn(&mut S) + Clone + 'static,
    on_confirm: impl IntoPressHandler<M>,
) -> El {
    let mut body = col()
        .w_full()
        .px(space::L)
        .pb(space::M)
        .gap(space::S)
        .child(
            text(ask.message)
                .font(theme.text(size::CARD, 400.0))
                .color(theme.muted)
                .wrap()
                .w_full(),
        );
    if let Some(error) = ask.error {
        body = body.child(super::note(theme, &error, theme.danger));
    }
    let cancel = on_cancel.clone();
    let mut confirm = small_button(
        theme,
        &format!("{}-confirm", ask.key),
        None,
        ask.confirm,
        Look::Danger,
        on_confirm,
    );
    if ask.busy {
        confirm = confirm.disabled(true).opacity(0.5);
    }
    let footer = row()
        .w_full()
        .px(space::L)
        .pb(space::L)
        .gap(space::S)
        .justify_end()
        .child(
            small_button(
                theme,
                &format!("{}-cancel", ask.key),
                None,
                "Cancel",
                Look::Quiet,
                move |s: &mut S| cancel(s),
            )
            .autofocus(),
        )
        .child(confirm);
    dialog(
        theme,
        Dialog {
            key: ask.key,
            title: ask.title,
            subtitle: None,
            width: 420.0,
            body,
            footer: Some(footer),
        },
        on_cancel,
    )
}
