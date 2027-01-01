//! Permission prompt card, matching `PermissionPrompt` in `Prompts.tsx` plus `shell` & unknown capabilities.

use rune::{El, ScrollSpec, col, el, row, text};

use crate::model::wire::{PermissionCapability, PermissionDecision};
use crate::ui::kit::{self, Theme, Tone, icons, radius, size, space};
use crate::ui::state::{PendingPermission, State};

pub(super) fn card(
    session_id: &str,
    prompt: &PendingPermission,
    theme: &Theme,
    narrow: bool,
    stacked: bool,
    locked: bool,
) -> El {
    let detail_limit = |height: f32| {
        if narrow && stacked {
            height.min(60.0)
        } else {
            height
        }
    };
    let shades = theme.shades(Tone::Warn);
    let pad = if narrow { space::M } else { space::L };
    let allow_directory = matches!(
        prompt.capability,
        PermissionCapability::Read | PermissionCapability::Write
    );
    let approve_label = if allow_directory {
        "Allow once"
    } else {
        "Approve once"
    };

    let detail_str = prompt
        .detail
        .as_deref()
        .map(str::trim)
        .filter(|d| !d.is_empty());

    let body = match &prompt.capability {
        PermissionCapability::Automation => {
            let heading = if prompt.tool_name == "send_telegram" {
                "The bot wants to send files to Telegram"
            } else {
                "The agent wants to change an automation"
            };
            let content = detail_str.unwrap_or(&prompt.canonical_target);
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(space::S)
                .child(heading_text(theme, heading))
                .child(mono_scroll_box(theme, content, detail_limit(180.0)))
        }
        PermissionCapability::Shell => {
            let command = prompt
                .detail
                .as_deref()
                .filter(|command| !command.is_empty())
                .unwrap_or("Command was not sent.");
            let mut col_el = col()
                .grow(1.0)
                .min_w(0.0)
                .gap(space::S)
                .child(tool_heading(
                    theme,
                    &prompt.tool_name,
                    "wants to run a command",
                ))
                .child(mono_scroll_box(theme, command, detail_limit(180.0)));
            if !prompt.canonical_target.is_empty() {
                col_el = col_el.child(target_scroll(
                    theme,
                    &prompt.canonical_target,
                    detail_limit(120.0),
                ));
            }
            col_el
        }
        PermissionCapability::Read | PermissionCapability::Write => {
            let cap = prompt.capability.label();
            let mut col_el = col()
                .grow(1.0)
                .min_w(0.0)
                .gap(space::XS)
                .child(tool_heading(
                    theme,
                    &prompt.tool_name,
                    &format!("wants {cap} access outside the workspace"),
                ))
                .child(target_scroll(
                    theme,
                    &prompt.canonical_target,
                    detail_limit(120.0),
                ));
            if let Some(detail) = detail_str
                && detail != prompt.canonical_target
            {
                col_el = col_el.child(mono_scroll_box(theme, detail, detail_limit(140.0)));
            }
            col_el
        }
        PermissionCapability::Other(raw) => {
            let cap = if raw.is_empty() {
                "access"
            } else {
                raw.as_str()
            };
            let mut col_el = col()
                .grow(1.0)
                .min_w(0.0)
                .gap(space::XS)
                .child(tool_heading(
                    theme,
                    &prompt.tool_name,
                    &format!("wants {cap} access"),
                ));
            if let Some(detail) = detail_str {
                col_el = col_el.child(mono_scroll_box(theme, detail, detail_limit(160.0)));
            }
            if !prompt.canonical_target.is_empty()
                && detail_str != Some(prompt.canonical_target.as_str())
            {
                col_el = col_el.child(target_scroll(
                    theme,
                    &prompt.canonical_target,
                    detail_limit(120.0),
                ));
            }
            col_el
        }
    };

    let header = row()
        .w_full()
        .gap(space::S)
        .child(el().pt(2.0).shrink_by(0.0).child(icons::view(
            &icons::SHIELD_ALERT,
            16.0,
            theme.warn,
        )))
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

    let sid_deny = session_id.to_owned();
    let rid_deny = prompt.request_id.clone();
    let deny_btn = ghost_button(
        theme,
        format!("prompt-p-deny-{}", prompt.request_id),
        "Deny",
        move |s: &mut State| s.answer_permission(&sid_deny, &rid_deny, PermissionDecision::Deny),
    );

    let mut actions = row()
        .key(format!("prompt-p-actions-{}", prompt.request_id))
        .w_full()
        .justify_end()
        .gap(space::S)
        .flex_wrap()
        .child(deny_btn.disabled(locked));

    if allow_directory {
        let sid_dir = session_id.to_owned();
        let rid_dir = prompt.request_id.clone();
        actions = actions.child(
            kit::button(
                theme,
                &format!("prompt-p-allow-dir-{}", prompt.request_id),
                "Allow directory",
                move |s: &mut State| {
                    s.answer_permission(&sid_dir, &rid_dir, PermissionDecision::AllowDirectory)
                },
            )
            .disabled(locked),
        );
    }

    let sid_once = session_id.to_owned();
    let rid_once = prompt.request_id.clone();
    actions = actions.child(
        primary_button(
            theme,
            format!("prompt-p-allow-once-{}", prompt.request_id),
            approve_label,
            move |s: &mut State| {
                s.answer_permission(&sid_once, &rid_once, PermissionDecision::AllowOnce)
            },
        )
        .disabled(locked),
    );

    card.child(actions)
}

fn heading_text(theme: &Theme, heading: &str) -> El {
    text(heading.to_owned())
        .font(theme.text(size::UI, 500.0))
        .color(theme.fg)
        .wrap()
        .w_full()
}

fn tool_heading(theme: &Theme, tool_name: &str, rest: &str) -> El {
    row()
        .w_full()
        .gap(space::XS)
        .flex_wrap()
        .center_y()
        .child(
            text(tool_name.to_owned())
                .font(theme.mono(size::UI))
                .color(theme.fg),
        )
        .child(
            text(rest.to_owned())
                .font(theme.text(size::UI, 500.0))
                .color(theme.fg)
                .wrap()
                .min_w(0.0),
        )
}

fn mono_scroll_box(theme: &Theme, content: &str, max_h: f32) -> El {
    col()
        .w_full()
        .max_h(max_h)
        .scroll(ScrollSpec::default())
        .padding(space::S)
        .radius(radius::M)
        .fill(theme.raised)
        .child(
            text(content.to_owned())
                .font(theme.mono(size::SMALL))
                .color(theme.muted)
                .wrap()
                .w_full()
                .selectable(true)
                .selection_color(theme.selection),
        )
}

fn target_scroll(theme: &Theme, target: &str, max_h: f32) -> El {
    col()
        .w_full()
        .max_h(max_h)
        .scroll(ScrollSpec::default())
        .child(target_text(theme, target))
}

fn target_text(theme: &Theme, target: &str) -> El {
    text(target.to_owned())
        .font(theme.mono(size::SMALL))
        .color(theme.muted)
        .wrap()
        .w_full()
        .selectable(true)
        .selection_color(theme.selection)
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
