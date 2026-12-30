//! Permission prompt card, matching `PermissionPrompt` in `Prompts.tsx`.

use rune::{El, ScrollSpec, col, el, row, text};

use crate::ui::kit::{self, Theme, Tone, icons, radius, size, space};
use crate::ui::state::{PendingPermission, State};
use crate::model::wire::{PermissionCapability, PermissionDecision};

pub(super) fn card(prompt: &PendingPermission, theme: &Theme, narrow: bool) -> El {
    let shades = theme.shades(Tone::Warn);
    let pad = if narrow { space::M } else { space::L };
    let is_automation = prompt.capability == PermissionCapability::Automation;

    let body = if is_automation {
        let heading = if prompt.tool_name == "send_telegram" {
            "The bot wants to send files to Telegram"
        } else {
            "The agent wants to change an automation"
        };
        let detail_text = prompt
            .detail
            .as_deref()
            .filter(|d| !d.is_empty())
            .unwrap_or(&prompt.canonical_target);
        col()
            .grow(1.0)
            .min_w(0.0)
            .gap(space::S)
            .child(
                text(heading)
                    .font(theme.text(size::UI, 500.0))
                    .color(theme.fg)
                    .wrap()
                    .w_full(),
            )
            .child(
                col()
                    .w_full()
                    .max_h(180.0)
                    .scroll(ScrollSpec::default())
                    .padding(space::S)
                    .radius(radius::M)
                    .fill(theme.raised)
                    .child(
                        text(detail_text.to_owned())
                            .font(theme.mono(size::SMALL))
                            .color(theme.muted)
                            .wrap()
                            .w_full()
                            .selectable(true)
                            .selection_color(theme.selection),
                    ),
            )
    } else {
        let cap = prompt.capability.label();
        col()
            .grow(1.0)
            .min_w(0.0)
            .gap(space::XS)
            .child(
                row()
                    .w_full()
                    .gap(space::XS)
                    .flex_wrap()
                    .center_y()
                    .child(
                        text(prompt.tool_name.clone())
                            .font(theme.mono(size::UI))
                            .color(theme.fg),
                    )
                    .child(
                        text(format!("wants {cap} access outside the workspace"))
                            .font(theme.text(size::UI, 500.0))
                            .color(theme.fg)
                            .wrap()
                            .min_w(0.0),
                    ),
            )
            .child(
                col()
                    .w_full()
                    .max_h(120.0)
                    .scroll(ScrollSpec::default())
                    .child(
                        text(prompt.canonical_target.clone())
                            .font(theme.mono(size::SMALL))
                            .color(theme.muted)
                            .wrap()
                            .w_full()
                            .selectable(true)
                            .selection_color(theme.selection),
                    ),
            )
    };

    let header = row()
        .w_full()
        .gap(space::S)
        .child(
            el().pt(2.0)
                .shrink_by(0.0)
                .child(icons::view(&icons::SHIELD_ALERT, 16.0, theme.warn)),
        )
        .child(body);

    let mut card = col()
        .key(format!("prompt-perm-{}", prompt.request_id))
        .w_full()
        .gap(space::S)
        .padding(pad)
        .radius(radius::L)
        .fill(shades.wash)
        .border(1.0, shades.wash_border)
        .child(header);

    if prompt.offline_error {
        card = card.child(
            text("Offline — could not send. Try again when connected.")
                .key(format!("prompt-p-offline-{}", prompt.request_id))
                .font(theme.text(size::SMALL, 450.0))
                .color(theme.danger)
                .wrap()
                .w_full(),
        );
    }

    let rid_deny = prompt.request_id.clone();
    let deny_btn = ghost_button(
        theme,
        format!("prompt-p-deny-{}", prompt.request_id),
        "Deny",
        move |s: &mut State| s.answer_permission(&rid_deny, PermissionDecision::Deny),
    );

    let mut actions = row()
        .key(format!("prompt-p-actions-{}", prompt.request_id))
        .w_full()
        .justify_end()
        .gap(space::S)
        .flex_wrap()
        .child(deny_btn);

    if is_automation {
        let rid_approve = prompt.request_id.clone();
        actions = actions.child(primary_button(
            theme,
            format!("prompt-p-allow-once-{}", prompt.request_id),
            "Approve once",
            move |s: &mut State| s.answer_permission(&rid_approve, PermissionDecision::AllowOnce),
        ));
    } else {
        let rid_dir = prompt.request_id.clone();
        let dir_btn = kit::button(
            theme,
            &format!("prompt-p-allow-dir-{}", prompt.request_id),
            "Allow directory",
            move |s: &mut State| s.answer_permission(&rid_dir, PermissionDecision::AllowDirectory),
        );
        let rid_once = prompt.request_id.clone();
        let once_btn = primary_button(
            theme,
            format!("prompt-p-allow-once-{}", prompt.request_id),
            "Allow once",
            move |s: &mut State| s.answer_permission(&rid_once, PermissionDecision::AllowOnce),
        );
        actions = actions.child(dir_btn).child(once_btn);
    }

    card.child(actions)
}

fn ghost_button(
    theme: &Theme,
    key: String,
    label: &'static str,
    on_press: impl Fn(&mut State) + 'static,
) -> El {
    kit::focusable(row(), theme)
        .key(key)
        .h(32.0)
        .px(space::L)
        .radius(radius::M)
        .center()
        .role("button")
        .label(label)
        .hover_fill(theme.raised)
        .on_press(on_press)
        .child(
            text(label)
                .font(theme.text(size::UI, 500.0))
                .color(theme.fg),
        )
}

fn primary_button(
    theme: &Theme,
    key: String,
    label: &'static str,
    on_press: impl Fn(&mut State) + 'static,
) -> El {
    kit::focusable(row(), theme)
        .key(key)
        .h(32.0)
        .px(space::L)
        .radius(radius::M)
        .center()
        .role("button")
        .label(label)
        .fill(theme.accent)
        .on_press(on_press)
        .child(
            text(label)
                .font(theme.text(size::UI, 600.0))
                .color(theme.accent_fg),
        )
}
