//! Settings dialog shell and layout parts: side navigation, section header, grouped card of rows,
//! and the sticky save footer. Knows nothing about bots or app state.

use rune::{Color, El, Icon, IntoPressHandler, ScrollSpec, col, el, row, text};

use super::theme::{Tone, radius, size, space};
use super::{Look, Theme, focusable, icon_button, icons, small_button};

/// Below this width the settings dialog becomes a full page: nav list first, then the chosen page
/// with a back button.
pub const SETTINGS_PHONE_BREAK: f32 = 640.0;

/// One navigation entry in [`SettingsShell`].
pub struct NavItem<'a, Id> {
    pub id: Id,
    pub label: &'a str,
    pub icon: &'static Icon,
    pub tone: Tone,
}

/// A titled group of navigation entries.
pub struct NavGroup<'a, Id> {
    pub heading: Option<&'a str>,
    pub items: &'a [NavItem<'a, Id>],
}

/// Configuration for [`settings_shell`].
pub struct SettingsShell<'a, Id> {
    pub key: &'a str,
    pub aria_label: &'a str,
    /// Shown at the top of the left sidebar (and the phone page list).
    pub header: El,
    pub groups: &'a [NavGroup<'a, Id>],
    pub active: Id,
    /// True on phone width (`< SETTINGS_PHONE_BREAK`).
    pub phone: bool,
    /// On phone width, whether the user is looking at the page list instead of a page.
    pub phone_menu: bool,
    pub phone_context: &'a str,
    pub close_disabled: bool,
    /// Optional content inside the right pane below the scroll area (e.g. Cancel / Save footer).
    pub footer: Option<El>,
    pub content: El,
}

fn icon_tile(theme: &Theme, icon: &'static Icon, tone: Tone, side: f32) -> El {
    let shades = theme.shades(tone);
    row()
        .size(side, side)
        .shrink_by(0.0)
        .radius(if side >= 24.0 { radius::S } else { 5.0 })
        .center()
        .fill(shades.pill)
        .border(1.0, shades.pill_border)
        .child(icons::view(icon, side * 0.55, shades.ink))
}

fn nav_list<S: 'static, Id: Copy + Eq + 'static>(
    theme: &Theme,
    key: &str,
    groups: &[NavGroup<'_, Id>],
    active: Id,
    phone: bool,
    on_select: impl Fn(&mut S, Id) + Clone + 'static,
) -> El {
    let mut list = col()
        .key(format!("{key}-nav"))
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .px(if phone { space::L } else { space::S })
        .py(space::S)
        .gap(space::M)
        .scroll(ScrollSpec {
            stick_bottom: false,
        });
    for (gi, group) in groups.iter().enumerate() {
        let mut section = col().w_full().gap(space::HAIR);
        if let Some(heading) = group.heading {
            section = section.child(
                text(heading.to_uppercase())
                    .font(theme.text(size::TINY, 650.0))
                    .color(theme.faint)
                    .px(space::S)
                    .pb(space::XS),
            );
        }
        for (ii, item) in group.items.iter().enumerate() {
            let selected = !phone && item.id == active;
            let id = item.id;
            let select = on_select.clone();
            let mut btn = focusable(row(), theme)
                .key(format!("{key}-nav-{gi}-{ii}"))
                .w_full()
                .h(if phone { 46.0 } else { 36.0 })
                .pl(if phone { space::S } else { space::S + 4.0 })
                .pr(space::S)
                .gap(space::S + 2.0)
                .center_y()
                .radius(radius::M)
                .role("tab")
                .label(item.label.to_owned())
                .on_press(move |s: &mut S| select(s, id));
            if selected {
                // Pin the accent bar on the left edge so the icon and label never shift.
                btn = btn
                    .fill(theme.accent.alpha(if theme.dark { 0.14 } else { 0.10 }))
                    .child(
                        el().pin(Some(3.0), Some(10.0), None, Some(10.0))
                            .w(3.0)
                            .radius(radius::PILL)
                            .fill(theme.accent),
                    );
            } else {
                btn = btn.hover_fill(theme.fg.alpha(0.04));
            }
            btn = btn
                .child(icon_tile(
                    theme,
                    item.icon,
                    item.tone,
                    if phone { 28.0 } else { 24.0 },
                ))
                .child(
                    text(item.label.to_owned())
                        .font(theme.text(size::UI, if selected { 600.0 } else { 500.0 }))
                        .color(if selected { theme.fg } else { theme.muted })
                        .grow(1.0)
                        .min_w(0.0)
                        .truncate(),
                );
            if phone {
                btn = btn.child(icons::view(&icons::CHEVRON_RIGHT, 14.0, theme.faint));
            }
            section = section.child(btn);
        }
        list = list.child(section);
    }
    list
}

fn find_active<'a, Id: Copy + Eq>(
    groups: &'a [NavGroup<'a, Id>],
    active: Id,
) -> Option<(Option<&'a str>, &'a NavItem<'a, Id>)> {
    for group in groups {
        if let Some(item) = group.items.iter().find(|item| item.id == active) {
            return Some((group.heading, item));
        }
    }
    None
}

/// A centred large settings dialog with grouped side navigation (or full-page navigation on
/// phones). Put it last among the window root's children.
pub fn settings_shell<S: 'static, Id: Copy + Eq + 'static>(
    theme: &Theme,
    shell: SettingsShell<'_, Id>,
    on_select: impl Fn(&mut S, Id) + Clone + 'static,
    on_phone_back: impl Fn(&mut S) + Clone + 'static,
    on_close: impl Fn(&mut S) + Clone + 'static,
) -> El {
    let active_meta = find_active(shell.groups, shell.active);
    let close_for_modal = on_close.clone();
    let close_disabled = shell.close_disabled;

    if shell.phone {
        let screen = if shell.phone_menu {
            let close = on_close;
            // SettingsShell is `absolute(0, 0)` over the full window, so it uses `insets.top`
            // rather than `strip_top` (which subtracts any native titlebar strip).
            let bar = col()
                .w_full()
                .shrink_by(0.0)
                .pt(theme.insets.top)
                .fill(theme.panel)
                .border_sides([0.0, 0.0, 1.0, 0.0], theme.hairline)
                .child(
                    row()
                        .w_full()
                        .h(56.0)
                        .px(space::L)
                        .gap(space::M)
                        .center_y()
                        .child(col().grow(1.0).min_w(0.0).child(shell.header))
                        .child(
                            icon_button(
                                theme,
                                &format!("{}-close", shell.key),
                                &icons::CLOSE,
                                "Close",
                                move |s: &mut S| close(s),
                            )
                            .disabled(close_disabled),
                        ),
                );
            col().w_full().h_full().min_h(0.0).child(bar).child(
                nav_list(
                    theme,
                    shell.key,
                    shell.groups,
                    shell.active,
                    true,
                    on_select,
                )
                .pb(if theme.insets.keyboard == 0.0 {
                    theme.insets.bottom
                } else {
                    0.0
                }),
            )
        } else {
            let title = active_meta
                .map(|(_, item)| item.label)
                .unwrap_or(shell.aria_label);
            let back = on_phone_back;
            let close = on_close;
            // Full-window overlay starting at y=0, so use `insets.top` (not `strip_top`).
            let bar = col()
                .w_full()
                .shrink_by(0.0)
                .pt(theme.insets.top)
                .fill(theme.panel)
                .border_sides([0.0, 0.0, 1.0, 0.0], theme.hairline)
                .child(
                    row()
                        .w_full()
                        .h(56.0)
                        .px(space::S)
                        .gap(space::S)
                        .center_y()
                        .child(icon_button(
                            theme,
                            &format!("{}-phone-back", shell.key),
                            &icons::BACK,
                            "All settings pages",
                            move |s: &mut S| back(s),
                        ))
                        .child(
                            col()
                                .grow(1.0)
                                .min_w(0.0)
                                .child(
                                    text(shell.phone_context.to_owned())
                                        .font(theme.text(size::TINY, 450.0))
                                        .color(theme.faint)
                                        .truncate(),
                                )
                                .child(
                                    text(title.to_owned())
                                        .font(theme.text(size::BODY, 600.0))
                                        .color(theme.fg)
                                        .truncate(),
                                ),
                        )
                        .child(
                            icon_button(
                                theme,
                                &format!("{}-close", shell.key),
                                &icons::CLOSE,
                                "Close",
                                move |s: &mut S| close(s),
                            )
                            .disabled(close_disabled),
                        ),
                );
            let has_footer = shell.footer.is_some();
            let safe_bottom_pad = if theme.insets.keyboard > 0.0 {
                0.0
            } else {
                theme.insets.bottom
            };
            let scroller = col()
                .key(format!("{}-scroll", shell.key))
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .px(space::L)
                .pt(space::L)
                .pb(space::L + if has_footer { 0.0 } else { safe_bottom_pad })
                .scroll(ScrollSpec {
                    stick_bottom: false,
                })
                .child(shell.content);
            col()
                .w_full()
                .h_full()
                .min_h(0.0)
                .child(bar)
                .child(scroller)
                .children(shell.footer)
                .children(
                    (has_footer && safe_bottom_pad > 0.0)
                        .then(|| rune::el().w_full().h(safe_bottom_pad).shrink_by(0.0)),
                )
        };
        return col()
            .key(shell.key.to_owned())
            .absolute(0.0, 0.0)
            .w_full()
            .h_full()
            .pl(theme.insets.left)
            .pr(theme.insets.right)
            .pb(theme.insets.keyboard)
            .fill(theme.panel)
            .role("dialog")
            .label(shell.aria_label.to_owned())
            .modal(true, move |s: &mut S| {
                if !close_disabled {
                    close_for_modal(s);
                }
            })
            .child(screen);
    }

    let sidebar = col()
        .w(224.0)
        .h_full()
        .min_h(0.0)
        .shrink_by(0.0)
        .fill(theme.fg.alpha(0.02))
        .border_sides([0.0, 1.0, 0.0, 0.0], theme.hairline)
        .child(
            col()
                .w_full()
                .px(space::L)
                .pt(space::L)
                .pb(space::S)
                .child(shell.header),
        )
        .child(nav_list(
            theme,
            shell.key,
            shell.groups,
            shell.active,
            false,
            on_select,
        ));

    let eyebrow = active_meta.map(|(heading, item)| {
        row()
            .gap(space::S)
            .center_y()
            .pb(space::M)
            .child(icon_tile(theme, item.icon, item.tone, 20.0))
            .child(
                text(heading.unwrap_or(item.label).to_uppercase())
                    .font(theme.text(size::TINY, 600.0))
                    .color(theme.faint),
            )
    });
    let close = on_close;
    let right_pane = col()
        .grow(1.0)
        .min_w(0.0)
        .h_full()
        .min_h(0.0)
        .child(
            col()
                .key(format!("{}-scroll", shell.key))
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .px(space::XXL)
                .py(space::XL)
                .scroll(ScrollSpec {
                    stick_bottom: false,
                })
                .child(
                    col()
                        .w_full()
                        .max_w(720.0)
                        .children(eyebrow)
                        .child(shell.content),
                ),
        )
        .children(shell.footer)
        .child(
            row().pin(None, Some(space::L), Some(space::L), None).child(
                icon_button(
                    theme,
                    &format!("{}-close", shell.key),
                    &icons::CLOSE,
                    "Close",
                    move |s: &mut S| close(s),
                )
                .disabled(close_disabled),
            ),
        );

    let surface = row()
        .key(shell.key.to_owned())
        .w_full()
        .max_w(1040.0)
        .h_frac(0.86)
        .max_h(780.0)
        .min_h(0.0)
        .radius(radius::XL)
        .fill(theme.panel)
        .border(1.0, theme.border)
        .shadow(18.0, 48.0, Color::srgb_u8(0, 0, 0).alpha(0.35))
        .role("dialog")
        .label(shell.aria_label.to_owned())
        .modal(true, move |s: &mut S| {
            if !close_disabled {
                close_for_modal(s);
            }
        })
        .child(sidebar)
        .child(right_pane);

    col()
        .key(format!("{}-backdrop", shell.key))
        .absolute(0.0, 0.0)
        .w_full()
        .h_full()
        .center()
        .padding(space::XL)
        .fill(Color::srgb_u8(0, 0, 0).alpha(if theme.dark { 0.6 } else { 0.35 }))
        .child(surface)
}

/// Page heading and one-line description at the top of a settings page. When `show_title` is
/// false (on phone width where the top bar already shows the page name), only the description is
/// rendered.
pub fn section_header_opt(
    theme: &Theme,
    title: &str,
    description: Option<&str>,
    show_title: bool,
) -> El {
    let mut head = col().w_full().gap(space::XS);
    if show_title {
        head = head.child(
            text(title.to_owned())
                .font(theme.text(21.0, 650.0))
                .color(theme.fg)
                .wrap()
                .w_full(),
        );
    }
    if let Some(desc) = description {
        head = head.child(
            text(desc.to_owned())
                .font(theme.text(size::UI, 400.0))
                .color(theme.muted)
                .wrap()
                .w_full(),
        );
    }
    head
}

/// Page heading and one-line description at the top of a settings page.
pub fn section_header(theme: &Theme, title: &str, description: Option<&str>) -> El {
    section_header_opt(theme, title, description, true)
}

/// Uppercase group heading above a soft rounded card whose children are divided by hairlines.
pub fn settings_group(theme: &Theme, title: &str, aside: Option<El>, items: Vec<El>) -> El {
    let mut header = row()
        .w_full()
        .px(space::XS)
        .center_y()
        .child(
            text(title.to_uppercase())
                .font(theme.text(size::TINY, 650.0))
                .color(theme.muted)
                .grow(1.0)
                .min_w(0.0),
        )
        .children(aside);
    let mut card = col()
        .w_full()
        .radius(radius::XL)
        .fill(theme.fg.alpha(0.028))
        .border(1.0, theme.hairline);
    for (i, item) in items.into_iter().enumerate() {
        if i > 0 {
            card = card.child(el().w_full().h(1.0).fill(theme.hairline));
        }
        card = card.child(item);
    }
    header = header.shrink_by(0.0);
    col().w_full().gap(space::S).child(header).child(card)
}

/// Label and help text on the left, control on the right.
pub fn setting_row(theme: &Theme, title: &str, hint: Option<&str>, control: Option<El>) -> El {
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
    let mut body = row()
        .w_full()
        .px(space::L)
        .py(space::M + 2.0)
        .gap(space::M)
        .center_y()
        .child(words);
    if let Some(control) = control {
        body = body.child(row().shrink_by(0.0).center_y().child(control));
    }
    body
}

/// Options for [`save_footer`].
pub struct SaveFooter<'a> {
    pub key: &'a str,
    pub done_only: bool,
    pub can_save: bool,
    pub saving: bool,
    pub busy: bool,
    pub save_label: &'a str,
}

/// Sticky tonal footer bar with either Cancel + Save (Save enabled only when `can_save`) or Done.
pub fn save_footer<S: 'static>(
    theme: &Theme,
    spec: SaveFooter<'_>,
    on_cancel: impl IntoPressHandler<S>,
    on_save: impl IntoPressHandler<S>,
) -> El {
    let mut bar = row()
        .key(format!("{}-footer", spec.key))
        .w_full()
        .px(space::XL)
        .py(space::M)
        .gap(space::S)
        .justify_end()
        .center_y()
        .fill(theme.fg.alpha(0.015))
        .border_sides([1.0, 0.0, 0.0, 0.0], theme.hairline);
    if spec.done_only {
        let mut done = small_button(
            theme,
            &format!("{}-done", spec.key),
            None,
            "Done",
            Look::Quiet,
            on_cancel,
        )
        .h(34.0)
        .px(space::L);
        if spec.busy {
            done = done.disabled(true).opacity(0.5);
        }
        return bar.child(done);
    }
    let mut cancel = small_button(
        theme,
        &format!("{}-cancel", spec.key),
        None,
        "Cancel",
        Look::Quiet,
        on_cancel,
    )
    .h(34.0)
    .px(space::L);
    if spec.busy {
        cancel = cancel.disabled(true).opacity(0.5);
    }
    let label = if spec.saving {
        "Saving…"
    } else {
        spec.save_label
    };
    let enabled = spec.can_save && !spec.busy;
    let mut save = focusable(row(), theme)
        .key(format!("{}-save", spec.key))
        .h(34.0)
        .px(space::L)
        .gap(space::XS)
        .shrink_by(0.0)
        .radius(radius::M)
        .center()
        .role("button")
        .label(label.to_owned())
        .fill(if enabled { theme.accent } else { theme.raised })
        .border(1.0, if enabled { theme.accent } else { theme.border })
        .hover(theme.fg.alpha(0.08))
        .on_press(on_save)
        .child(
            text(label.to_owned())
                .font(theme.text(size::SMALL, 600.0))
                .color(if enabled {
                    theme.accent_fg
                } else {
                    theme.muted
                }),
        );
    if !enabled {
        save = save.disabled(true);
    }
    bar = bar.child(cancel).child(save);
    bar
}
