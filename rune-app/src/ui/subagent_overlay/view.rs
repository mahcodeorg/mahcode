//! Read-only child-session / attached-session overlay drawer view (`SubagentOverlay.tsx`).

use std::rc::Rc;

use rune::{Color, El, Tx, col, el, row, text};

use super::state::elapsed_ms;
use crate::ui::kit::{self, Look, Theme, icons, radius, size, space};
use crate::ui::state::ChildKind;
use crate::ui::{State, chat};

/// Renders the top of `s.child_stack` as a right-side drawer on wide windows
/// (`min(760, 92%)`) or full-screen on phones (`narrow`).
pub fn view(
    s: &State,
    theme: &Rc<Theme>,
    width: f32,
    height: f32,
    narrow: bool,
    reduced_motion: bool,
) -> Option<El> {
    let depth = s.child_stack.len().checked_sub(1)?;
    let top = &s.child_stack[depth];
    let overlay = s.child_overlay.as_ref()?;
    let attached = top.kind == ChildKind::Attached;
    let status = overlay.status(top.status);
    let now_ms = chrono::Utc::now().timestamp_millis();
    let elapsed = elapsed_ms(overlay.record.as_ref(), status, now_ms);

    let agent = top
        .agent
        .clone()
        .or_else(|| overlay.record.as_ref().and_then(|r| r.title.clone()))
        .or_else(|| {
            overlay
                .record
                .as_ref()
                .map(|r| r.agent.clone())
                .filter(|a| !a.is_empty())
        })
        .unwrap_or_else(|| {
            if attached {
                "Session".to_owned()
            } else {
                "Subagent".to_owned()
            }
        });

    let owner_title = attached.then(|| s.active_chat_title()).flatten();
    let panel_w = if narrow {
        width
    } else {
        760.0_f32.min(width * 0.92)
    };

    let mut head = row()
        .key("subagent-overlay-header")
        .w_full()
        .pt(theme.insets.top)
        .pl(space::S)
        .pr(space::XS)
        .gap(space::S)
        .center_y()
        .fill(theme.panel)
        .border_sides([0.0, 0.0, 1.0, 0.0], theme.border);

    if depth > 0 {
        head = head.child(kit::icon_button(
            theme,
            "subagent-overlay-back",
            &icons::ARROW_LEFT,
            "Back to parent subagent",
            |s: &mut State, tx: &mut Tx| s.pop_child_overlay(tx),
        ));
    } else {
        head = head.child(el().w(4.0));
    }

    let kind_icon = if attached {
        &icons::MESSAGES_SQUARE
    } else {
        &icons::BOT
    };
    head = head.child(icons::view(kind_icon, 16.0, theme.muted));

    let status_icon = crate::ui::transcript::subagent_row::glyph(theme, status, reduced_motion);
    let mut status_row = row().gap(6.0).center_y().child(status_icon).child(
        text(status.label().to_owned())
            .font(theme.text(size::TINY, 400.0))
            .color(theme.muted),
    );
    if let Some(ms) = elapsed {
        status_row = status_row.child(
            text(format!("· {}", kit::format_duration(ms)))
                .font(theme.text(size::TINY, 400.0))
                .font_features([(*b"tnum", 1)])
                .color(theme.muted),
        );
    }
    if let Some(rec_title) = overlay
        .record
        .as_ref()
        .and_then(|r| r.title.as_deref())
        .filter(|t| *t != agent)
        && !narrow
    {
        status_row = status_row.child(
            text(format!("· {rec_title}"))
                .font(theme.text(size::TINY, 400.0))
                .color(theme.muted)
                .truncate()
                .min_w(0.0),
        );
    }

    let mut titles = col()
        .grow(1.0)
        .min_w(0.0)
        .py(space::S)
        .gap(2.0)
        .child(
            text(agent)
                .font(theme.text(size::BODY, 600.0))
                .color(theme.fg)
                .truncate(),
        )
        .child(status_row);
    if let Some(owner) = owner_title {
        titles = titles.child(
            text(format!("Attached to {owner}"))
                .font(theme.text(size::TINY, 400.0))
                .color(theme.faint)
                .truncate(),
        );
    }
    head = head.child(titles);

    if attached {
        let open_id = top.session_id.clone();
        head = head.child(kit::small_button(
            theme,
            "subagent-overlay-open-session",
            Some(&icons::OPEN),
            "Open session",
            Look::Quiet,
            move |s: &mut State| s.open_attached_session(&open_id),
        ));
    }

    if !narrow {
        head = head.child(
            row()
                .px(8.0)
                .py(2.0)
                .gap(4.0)
                .center_y()
                .radius(radius::PILL)
                .fill(theme.raised)
                .shrink_by(0.0)
                .child(icons::view(&icons::EYE, 12.0, theme.muted))
                .child(
                    text("View only")
                        .font(theme.text(size::TINY, 500.0))
                        .color(theme.muted),
                ),
        );
    }

    head = head.child(kit::icon_button(
        theme,
        "subagent-overlay-close",
        &icons::CLOSE,
        "Close",
        |s: &mut State, tx: &mut Tx| s.pop_child_overlay(tx),
    ));

    let error_banner = overlay.load_error.as_ref().map(|err| {
        let prefix = if attached {
            "Failed to load session"
        } else {
            "Failed to load subagent"
        };
        row()
            .key("subagent-overlay-error")
            .w_full()
            .px(space::M)
            .py(space::S)
            .gap(space::S)
            .center_y()
            .justify_center()
            .fill(theme.danger.alpha(0.08))
            .border_sides([0.0, 0.0, 1.0, 0.0], theme.danger.alpha(0.3))
            .child(
                text(format!("{prefix}: {err}"))
                    .font(theme.text(size::TINY, 400.0))
                    .color(theme.danger)
                    .min_w(0.0)
                    .shrink()
                    .wrap(),
            )
            .child(kit::small_button(
                theme,
                "subagent-overlay-retry",
                None,
                "Retry",
                Look::Quiet,
                |s: &mut State| s.retry_child_overlay(),
            ))
    });

    let footer_text = if attached {
        "Sessions are view-only here. Open the session to type."
    } else {
        "Subagent sessions are view-only. Input goes to the parent conversation."
    };
    let footer = row()
        .key("subagent-overlay-footer")
        .w_full()
        .pt(space::S)
        .pb(space::S.max(theme.insets.bottom))
        .px(space::L)
        .gap(6.0)
        .center_y()
        .justify_center()
        .border_sides([1.0, 0.0, 0.0, 0.0], theme.border)
        .child(icons::view(&icons::EYE, 14.0, theme.muted))
        .child(
            text(footer_text)
                .font(theme.text(size::TINY, 400.0))
                .color(theme.muted)
                .min_w(0.0)
                .max_w((panel_w - 2.0 * space::L - 24.0).max(0.0))
                .shrink()
                .wrap(),
        );

    let body = chat::overlay_body(s, &top.session_id, theme, narrow, reduced_motion);

    let mut panel =
        col()
            .key("subagent-overlay-panel")
            .focusable(true)
            .size(panel_w, height)
            .fill(theme.canvas)
            .child(head)
            .children(error_banner)
            .child(col().w_full().h(0.0).grow(1.0).min_h(0.0).child(body))
            .children(
                overlay.chat.retrying.as_deref().map(|message| {
                    kit::banner(theme, "subagent-retrying", kit::Tone::Warn, message)
                }),
            )
            .child(footer);
    if !narrow {
        panel = panel.border_sides([0.0, 0.0, 0.0, 1.0], theme.border);
    }

    let backdrop_label = if attached {
        "Close session view"
    } else {
        "Close subagent view"
    };
    let backdrop = el()
        .key("subagent-overlay-backdrop")
        .grow(1.0)
        .h(height)
        .fill(Color::srgb_u8(0, 0, 0).alpha(0.4))
        .role("button")
        .label(backdrop_label)
        .on_press(|s: &mut State, tx: &mut Tx| s.close_all_child_overlays(Some(tx)));

    let mut root = row().key("subagent-overlay-root").size(width, height).pin(
        Some(0.0),
        Some(0.0),
        Some(0.0),
        Some(0.0),
    );
    if narrow {
        root = root.child(panel);
    } else {
        root = root.child(backdrop).child(panel);
    }
    Some(root)
}
